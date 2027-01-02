//! End to end: the real binary as a process against a real MariaDB (TEST_DATABASE_URL, a server without database).
#![cfg(feature = "e2e")]

use reqwest::{Client, Method, StatusCode};
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, Connection, MySqlConnection};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

const BIN: &str = env!("CARGO_BIN_EXE_bestix");
const PASSWORD: &str = "correct horse battery";
const RIGHTS: [&str; 8] = [
    "customers.manage",
    "design.manage",
    "events.manage",
    "events.view",
    "orders.view",
    "payments.manage",
    "settings.manage",
    "users.manage",
];
const DATA_KEY: &str = "1111111111111111111111111111111111111111111111111111111111111111";

struct Service {
    child: Child,
    base: String,
    db_url: String,
}

impl Drop for Service {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn server_url() -> String {
    std::env::var("TEST_DATABASE_URL").expect("TEST_DATABASE_URL")
}

async fn start() -> Service {
    start_on(&server_url()).await
}

/// Starts the service with its database reached through `server` (the real one or a proxy to it).
async fn start_on(server: &str) -> Service {
    start_with(server, &[]).await
}

async fn start_with(server: &str, env: &[(&str, String)]) -> Service {
    static N: AtomicU32 = AtomicU32::new(0);
    let db = format!(
        "e2e_{}_{}",
        std::process::id(),
        N.fetch_add(1, Ordering::SeqCst)
    );
    let mut c = MySqlConnection::connect(&server_url())
        .await
        .expect("database server");
    for sql in [
        format!("DROP DATABASE IF EXISTS {db}"),
        format!("CREATE DATABASE {db}"),
    ] {
        sqlx::raw_sql(AssertSqlSafe(sql))
            .execute(&mut c)
            .await
            .unwrap();
    }
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let base = format!("http://127.0.0.1:{port}");
    let db_url = format!("{server}/{db}");
    let child = Command::new(BIN)
        .env("DATABASE_URL", &db_url)
        .env("BESTIX_LISTEN", format!("127.0.0.1:{port}"))
        .env("BESTIX_PUBLIC_URL", &base)
        .env("BESTIX_DATA_KEY", DATA_KEY)
        .envs(env.iter().map(|(name, value)| (*name, value)))
        .stdout(Stdio::null())
        .spawn()
        .expect("start bestix");
    let s = Service {
        child,
        base,
        db_url,
    };
    for _ in 0..150 {
        if reqwest::get(format!("{}/ready", s.base))
            .await
            .is_ok_and(|r| r.status() == 200)
        {
            return s;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("service did not become ready");
}

/// Another replica of `first` on the same database.
async fn replica(first: &Service, key: &str) -> Option<Service> {
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let child = Command::new(BIN)
        .env("DATABASE_URL", &first.db_url)
        .env("BESTIX_LISTEN", format!("127.0.0.1:{port}"))
        .env("BESTIX_PUBLIC_URL", &first.base)
        .env("BESTIX_DATA_KEY", key)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("start replica");
    let mut s = Service {
        child,
        base: format!("http://127.0.0.1:{port}"),
        db_url: first.db_url.clone(),
    };
    for _ in 0..150 {
        if reqwest::get(format!("{}/ready", s.base))
            .await
            .is_ok_and(|r| r.status() == 200)
        {
            return Some(s);
        }
        if s.child.try_wait().unwrap().is_some() {
            return None;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    None
}

impl Service {
    /// Runs a command line subcommand against the same database.
    fn cli(&self, args: &[&str]) -> (bool, String) {
        let out = Command::new(BIN)
            .args(args)
            .env("DATABASE_URL", &self.db_url)
            .env("BESTIX_LISTEN", self.base.trim_start_matches("http://"))
            .env("BESTIX_PUBLIC_URL", &self.base)
            .env("BESTIX_DATA_KEY", DATA_KEY)
            .output()
            .unwrap();
        (
            out.status.success(),
            format!(
                "{}{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            ),
        )
    }

    fn create_admin(&self, email: &str) -> String {
        let (ok, out) = self.cli(&[
            "user",
            "create",
            "--email",
            email,
            "--name",
            "Alex Admin",
            "--admin",
        ]);
        assert!(ok, "{out}");
        token_in(&out)
    }

    /// First admin with a password, already signed in.
    async fn admin(&self) -> Session {
        let token = self.create_admin("admin@example.test");
        self.set_password(&token, PASSWORD).await;
        self.login("admin@example.test", PASSWORD)
            .await
            .expect("login")
    }

    async fn set_password(&self, token: &str, password: &str) {
        let r = Client::new()
            .post(format!("{}/api/password-link/use", self.base))
            .json(&json!({"token": token, "password": password}))
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 200);
    }

    async fn login(&self, email: &str, password: &str) -> Result<Session, StatusCode> {
        let r = Client::new()
            .post(format!("{}/api/login", self.base))
            .json(&json!({"email": email, "password": password}))
            .send()
            .await
            .unwrap();
        if r.status() != 200 {
            return Err(r.status());
        }
        let cookie = r.headers()["set-cookie"].to_str().unwrap().to_string();
        assert!(
            cookie.contains("HttpOnly") && cookie.contains("SameSite=Strict"),
            "{cookie}"
        );
        let cookie = cookie.split(';').next().unwrap().to_string();
        let me: Value = r.json().await.unwrap();
        let csrf = me["csrf"].as_str().unwrap().to_string();
        Ok(Session {
            base: self.base.clone(),
            cookie,
            csrf,
            me,
        })
    }

    async fn mcp(&self, token: &str, method: &str, params: Value) -> (StatusCode, Value) {
        let r = Client::new()
            .post(format!("{}/mcp", self.base))
            .bearer_auth(token)
            .json(&json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}))
            .send()
            .await
            .unwrap();
        (r.status(), r.json().await.unwrap_or(Value::Null))
    }

    async fn tool(&self, token: &str, name: &str, arguments: Value) -> (bool, String) {
        let (status, v) = self
            .mcp(
                token,
                "tools/call",
                json!({"name": name, "arguments": arguments}),
            )
            .await;
        assert_eq!(status, 200, "{v}");
        let ok = !v["result"]["isError"].as_bool().unwrap_or(false) && v.get("error").is_none();
        (
            ok,
            v["result"]["content"][0]["text"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
        )
    }
}

struct Session {
    base: String,
    cookie: String,
    csrf: String,
    me: Value,
}

impl Session {
    async fn call(&self, method: Method, path: &str, body: Value) -> (StatusCode, Value) {
        let mut r = Client::new()
            .request(method.clone(), format!("{}{path}", self.base))
            .header("cookie", &self.cookie)
            .header("x-csrf-token", &self.csrf);
        if method != Method::GET {
            r = r.json(&body);
        }
        let r = r.send().await.unwrap();
        (r.status(), r.json().await.unwrap_or(Value::Null))
    }

    async fn get(&self, path: &str) -> (StatusCode, Value) {
        self.call(Method::GET, path, Value::Null).await
    }

    /// Saves the first organizer's shop the way the settings page does.
    async fn save_shop(&self, shop: Value) -> (StatusCode, Value) {
        let body = json!({"organizers": [{"id": 1, "shop": shop}]});
        self.call(Method::PUT, "/api/settings", body).await
    }
}

fn token_in(text: &str) -> String {
    let after = text
        .split("/#/set-password/")
        .nth(1)
        .unwrap_or_else(|| panic!("no link in {text}"));
    after.split_whitespace().next().unwrap().to_string()
}

#[tokio::test]
async fn starts_empty_and_healthy_and_serves_the_ui() {
    let s = start().await;
    let c = Client::new();
    assert_eq!(
        c.get(format!("{}/health", s.base))
            .send()
            .await
            .unwrap()
            .status(),
        200
    );
    let meta: Value = c
        .get(format!("{}/api/meta", s.base))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(meta["app_name"], "Bestix");
    let page = c.get(&s.base).send().await.unwrap();
    assert_eq!(page.status(), 200);
    assert!(page.headers().contains_key("content-security-policy"));
    assert!(page.text().await.unwrap().contains("id=\"app\""));
    // Nothing is readable without signing in.
    for path in [
        "/api/me",
        "/api/status",
        "/api/users",
        "/api/groups",
        "/api/settings",
        "/api/tokens",
    ] {
        assert_eq!(
            c.get(format!("{}{path}", s.base))
                .send()
                .await
                .unwrap()
                .status(),
            401,
            "{path}"
        );
    }
    assert_eq!(s.mcp("bx_unknown", "tools/list", json!({})).await.0, 401);
    let (ok, out) = s.cli(&["healthcheck"]);
    assert!(ok, "{out}");
}

#[tokio::test]
async fn first_admin_signs_in_sees_a_healthy_service_and_signs_out() {
    let s = start().await;
    let token = s.create_admin("admin@example.test");
    s.set_password(&token, PASSWORD).await;
    // The link works once.
    let again = Client::new()
        .post(format!("{}/api/password-link/use", s.base))
        .json(&json!({"token": token, "password": "another password 1"}))
        .send()
        .await
        .unwrap();
    assert_eq!(again.status(), 400);
    assert_eq!(
        s.login("admin@example.test", "wrong password").await.err(),
        Some(StatusCode::UNAUTHORIZED)
    );
    let a = s.login("ADMIN@example.test", PASSWORD).await.unwrap();
    assert_eq!(a.me["rights"], json!(RIGHTS));
    assert_eq!(a.me["organizers"][0]["name"], "Mein Veranstalter");
    let (code, status) = a.get("/api/status").await;
    assert_eq!(code, 200);
    assert!(status.get("database").is_none(), "{status}");
    assert!(status["version"].as_str().unwrap().starts_with("0.1"));

    // A change without the CSRF header is rejected.
    let forged = Client::new()
        .put(format!("{}/api/settings", s.base))
        .header("cookie", &a.cookie)
        .json(&json!({"app_name": "Forged"}))
        .send()
        .await
        .unwrap();
    assert_eq!(forged.status(), 403);

    assert_eq!(a.call(Method::POST, "/api/logout", json!({})).await.0, 200);
    assert_eq!(a.get("/api/me").await.0, 401);
}

#[tokio::test]
async fn guessing_passwords_is_slowed_down() {
    let s = start().await;
    s.set_password(&s.create_admin("admin@example.test"), PASSWORD)
        .await;
    for _ in 0..10 {
        assert_eq!(
            s.login("admin@example.test", "nope nope nope").await.err(),
            Some(StatusCode::UNAUTHORIZED)
        );
    }
    // Spaces around the address still mean the same account, so they share the brake.
    for email in ["admin@example.test", " admin@example.test "] {
        assert_eq!(
            s.login(email, PASSWORD).await.err(),
            Some(StatusCode::TOO_MANY_REQUESTS),
            "{email:?}"
        );
    }
}

#[tokio::test]
async fn the_app_name_is_set_in_one_place() {
    let s = start().await;
    let a = s.admin().await;
    let (code, _) = a
        .call(
            Method::PUT,
            "/api/settings",
            json!({"app_name": "  Box Office "}),
        )
        .await;
    assert_eq!(code, 200);
    assert_eq!(a.get("/api/settings").await.1["app_name"], "Box Office");
    let meta: Value = reqwest::get(format!("{}/api/meta", s.base))
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(meta["app_name"], "Box Office");
    let (_, t) = a
        .call(
            Method::POST,
            "/api/tokens",
            json!({"name": "assistant", "password": PASSWORD}),
        )
        .await;
    let (_, init) = s
        .mcp(t["token"].as_str().unwrap(), "initialize", json!({}))
        .await;
    assert_eq!(init["result"]["serverInfo"]["title"], "Box Office");
    assert_eq!(
        a.call(Method::PUT, "/api/settings", json!({"app_name": " "}))
            .await
            .0,
        400
    );
}

#[tokio::test]
async fn a_name_that_is_too_long_is_refused_with_the_limit_that_applies() {
    let s = start().await;
    let a = s.admin().await;
    let long = |n: usize| "x".repeat(n + 1);
    for (method, path, body, limit) in [
        (
            Method::POST,
            "/api/tokens",
            json!({"name": long(64), "password": PASSWORD}),
            64,
        ),
        (
            Method::POST,
            "/api/groups",
            json!({"name": long(64), "rights": []}),
            64,
        ),
        (
            Method::POST,
            "/api/users",
            json!({"email": "kim@example.test", "name": long(100), "group_ids": []}),
            100,
        ),
        (
            Method::PUT,
            "/api/settings",
            json!({"organizers": [{"id": 1, "name": long(100)}]}),
            100,
        ),
        (
            Method::PUT,
            "/api/settings",
            json!({"app_name": long(60)}),
            60,
        ),
    ] {
        let (code, v) = a.call(method, path, body).await;
        assert_eq!(code, 400, "{path}: {v}");
        assert_eq!(
            v["error"],
            format!("Bitte geben Sie einen Namen an (höchstens {limit} Zeichen)."),
            "{path}"
        );
    }
    let (ok, out) = s.cli(&["organizer", "create", "--name", &long(100)]);
    assert!(!ok && out.contains("höchstens 100 Zeichen"), "{out}");
}

#[tokio::test]
async fn settings_are_saved_completely_or_not_at_all() {
    let s = start().await;
    let a = s.admin().await;
    let (ok, out) = s.cli(&["organizer", "create", "--name", "Zweiter"]);
    assert!(ok, "{out}");
    let mut wrong = organizer_data();
    wrong["iban"] = json!("DE02 1203 0000 0000 2020 52");
    let body = json!({"app_name": "Kasse", "organizers": [
        {"id": 1, "name": "Erster", "shop": organizer_data()},
        {"id": 2, "name": "Neu", "shop": wrong},
    ]});
    let (code, v) = a.call(Method::PUT, "/api/settings", body.clone()).await;
    assert_eq!(code, 400, "{v}");
    assert_eq!(
        (&v["field"], &v["organizer"]),
        (&json!("iban"), &json!(2)),
        "{v}"
    );
    assert_eq!(a.get("/api/settings").await.1["app_name"], "Bestix");
    assert_eq!(
        a.get("/api/me").await.1["organizers"][0]["name"],
        "Mein Veranstalter"
    );
    assert_eq!(a.get("/api/organizers/1/shop").await.1["iban"], "");

    // A rule of the database (names are unique) undoes what was written before it as well.
    let (code, v) = a
        .call(
            Method::PUT,
            "/api/settings",
            json!({"app_name": "Kasse", "organizers": [{"id": 2, "name": "Mein Veranstalter"}]}),
        )
        .await;
    assert_eq!(code, 400, "{v}");
    assert_eq!(
        (&v["field"], &v["organizer"]),
        (&json!("name"), &json!(2)),
        "{v}"
    );
    assert_eq!(a.get("/api/settings").await.1["app_name"], "Bestix");
    let (_, v) = a
        .call(Method::PUT, "/api/settings", json!({"app_name": " "}))
        .await;
    assert_eq!(v["field"], "app_name", "{v}");

    let mut good = body;
    good["organizers"][1]["shop"] = organizer_data();
    // Two shops cannot state the same own domain.
    good["organizers"][0]["shop"]["shop_domain"] = json!("shop.example.test");
    good["organizers"][1]["shop"]["shop_domain"] = json!("shop.example.test");
    let (code, v) = a.call(Method::PUT, "/api/settings", good.clone()).await;
    assert_eq!(code, 400, "{v}");
    assert_eq!(
        (&v["field"], &v["organizer"]),
        (&json!("shop_domain"), &json!(2)),
        "{v}"
    );
    good["organizers"][1]["shop"]["shop_domain"] = json!("");
    let (code, v) = a.call(Method::PUT, "/api/settings", good).await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(a.get("/api/settings").await.1["app_name"], "Kasse");
    assert_eq!(
        a.get("/api/organizers/2/shop").await.1["iban"],
        "DE02120300000000202051"
    );
}

#[tokio::test]
async fn people_and_groups_have_a_full_lifecycle_with_rights() {
    let s = start().await;
    let a = s.admin().await;
    let (code, group) = a
        .call(
            Method::POST,
            "/api/groups",
            json!({"name": "Kasse", "rights": []}),
        )
        .await;
    assert_eq!(code, 201, "{group}");
    let gid = group["id"].as_u64().unwrap();
    let (code, person) = a
        .call(
            Method::POST,
            "/api/users",
            json!({"email": "kim@example.test", "name": "Kim", "group_ids": [gid]}),
        )
        .await;
    assert_eq!(code, 201, "{person}");
    let id = person["id"].as_u64().unwrap();
    s.set_password(&token_in(person["link"].as_str().unwrap()), PASSWORD)
        .await;

    let kim = s.login("kim@example.test", PASSWORD).await.unwrap();
    assert_eq!(kim.get("/api/status").await.0, 200);
    assert_eq!(kim.get("/api/users").await.0, 403);
    assert_eq!(
        kim.call(Method::PUT, "/api/settings", json!({"app_name": "Kim"}))
            .await
            .0,
        403
    );

    // Someone who manages people but not settings cannot hand out more than they have.
    let (code, _) = a
        .call(
            Method::PUT,
            &format!("/api/groups/{gid}"),
            json!({"name": "Kasse", "rights": ["users.manage"]}),
        )
        .await;
    assert_eq!(code, 200);
    let admin_id = a.me["id"].as_u64().unwrap();
    let admin_group = a.me["group_ids"][0].as_u64().unwrap();
    let kim = s.login("kim@example.test", PASSWORD).await.unwrap();
    let grant = kim
        .call(
            Method::POST,
            "/api/users",
            json!({"email": "x@example.test", "name": "X", "group_ids": [admin_group]}),
        )
        .await;
    assert_eq!(grant.0, 403, "{}", grant.1);
    assert_eq!(
        kim.call(
            Method::POST,
            &format!("/api/users/{admin_id}/password-link"),
            json!({})
        )
        .await
        .0,
        403
    );
    assert_eq!(
        kim.call(Method::DELETE, &format!("/api/users/{admin_id}"), json!({}))
            .await
            .0,
        403
    );
    let widen = kim
        .call(
            Method::POST,
            "/api/groups",
            json!({"name": "More", "rights": ["settings.manage"]}),
        )
        .await;
    assert_eq!(widen.0, 403);

    // Nobody locks themselves out, and the last person with all rights stays.
    assert_eq!(
        a.call(Method::DELETE, &format!("/api/users/{admin_id}"), json!({}))
            .await
            .0,
        400
    );
    assert_eq!(
        a.call(
            Method::PUT,
            &format!("/api/users/{admin_id}"),
            json!({"name": "A", "email": "admin@example.test", "group_ids": [], "disabled": false})
        )
        .await
        .0,
        400
    );
    assert_eq!(
        a.call(
            Method::DELETE,
            &format!("/api/groups/{admin_group}"),
            json!({})
        )
        .await
        .0,
        400
    );

    // Disabling ends the session; deleting removes the person.
    let (code, v) = a
        .call(Method::PUT, &format!("/api/users/{id}"), json!({"name": "Kim K.", "email": "kim@example.test", "group_ids": [gid], "disabled": true}))
        .await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(kim.get("/api/me").await.0, 401);
    // A blocked person gets no link that would not work anyway.
    let link = a
        .call(
            Method::POST,
            &format!("/api/users/{id}/password-link"),
            json!({}),
        )
        .await;
    assert_eq!(link.0, 400, "{}", link.1);
    assert_eq!(
        s.login("kim@example.test", PASSWORD).await.err(),
        Some(StatusCode::UNAUTHORIZED)
    );
    assert_eq!(
        a.call(Method::DELETE, &format!("/api/users/{id}"), json!({}))
            .await
            .0,
        200
    );
    assert_eq!(a.get("/api/users").await.1.as_array().unwrap().len(), 1);
    assert_eq!(
        a.call(Method::DELETE, &format!("/api/groups/{gid}"), json!({}))
            .await
            .0,
        200
    );
    // The starting group and the five roles of the first organizer remain.
    assert_eq!(a.get("/api/groups").await.1.as_array().unwrap().len(), 6);
}

#[tokio::test]
async fn own_account_name_and_password() {
    let s = start().await;
    let a = s.admin().await;
    let other = s.login("admin@example.test", PASSWORD).await.unwrap();
    assert_eq!(
        a.call(Method::PUT, "/api/account/name", json!({"name": "Robin"}))
            .await
            .0,
        200
    );
    assert_eq!(a.get("/api/me").await.1["name"], "Robin");
    let wrong = json!({"current": "no", "password": "a new long password"});
    assert_eq!(
        a.call(Method::PUT, "/api/account/password", wrong).await.0,
        400
    );
    let short = json!({"current": PASSWORD, "password": "short"});
    assert_eq!(
        a.call(Method::PUT, "/api/account/password", short).await.0,
        400
    );
    let ok = json!({"current": PASSWORD, "password": "a new long password"});
    assert_eq!(
        a.call(Method::PUT, "/api/account/password", ok).await.0,
        200
    );
    // This session stays, every other one ends.
    assert_eq!(a.get("/api/me").await.0, 200);
    assert_eq!(other.get("/api/me").await.0, 401);
    assert!(
        s.login("admin@example.test", "a new long password")
            .await
            .is_ok()
    );
}

#[tokio::test]
async fn an_assistant_works_through_mcp_with_the_rights_of_its_owner() {
    let s = start().await;
    let a = s.admin().await;
    let (code, t) = a
        .call(
            Method::POST,
            "/api/tokens",
            json!({"name": "laptop", "password": PASSWORD}),
        )
        .await;
    assert_eq!(code, 201, "{t}");
    let token = t["token"].as_str().unwrap().to_string();
    assert!(token.starts_with("bx_"));

    let (_, init) = s
        .mcp(
            &token,
            "initialize",
            json!({"protocolVersion": "2025-06-18"}),
        )
        .await;
    assert_eq!(init["result"]["serverInfo"]["name"], "bestix");
    let (_, list) = s.mcp(&token, "tools/list", json!({})).await;
    let names: Vec<&str> = list["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    for n in [
        "service_status",
        "account_read",
        "account_rename",
        "settings_read",
        "settings_save",
        "users_list",
        "user_create",
        "user_update",
        "user_delete",
        "user_password_link",
        "groups_list",
        "group_save",
        "group_delete",
        "tokens_list",
        "token_revoke",
    ] {
        assert!(names.contains(&n), "{n} missing in {names:?}");
    }
    let (ok, out) = s.tool(&token, "service_status", json!({})).await;
    assert!(ok, "{out}");
    assert!(!out.to_string().contains("database"), "{out}");
    // Interface and assistant offer the same rights to choose from.
    let (ok, out) = s.tool(&token, "groups_list", json!({})).await;
    assert!(ok, "{out}");
    let listed = serde_json::from_str::<Value>(&out).unwrap()["rights"].clone();
    assert_eq!(listed, a.get("/api/rights").await.1);
    let offered: Vec<(&str, bool)> = listed
        .as_array()
        .unwrap()
        .iter()
        .map(|r| {
            assert!(!r["label"].as_str().unwrap().is_empty());
            (r["id"].as_str().unwrap(), r["organizer"].as_bool().unwrap())
        })
        .collect();
    assert_eq!(
        offered,
        [
            ("users.manage", false),
            ("settings.manage", false),
            ("events.view", true),
            ("events.manage", true),
            ("orders.view", true),
            ("payments.manage", true),
            ("customers.manage", true),
            ("design.manage", true),
        ]
    );
    let (ok, out) = s
        .tool(
            &token,
            "group_save",
            json!({"name": "Einlass", "rights": []}),
        )
        .await;
    assert!(ok, "{out}");
    let gid = serde_json::from_str::<Value>(&out).unwrap()["id"]
        .as_u64()
        .unwrap();
    let (ok, out) = s
        .tool(
            &token,
            "user_create",
            json!({"email": "sam@example.test", "name": "Sam", "group_ids": [gid]}),
        )
        .await;
    assert!(ok, "{out}");
    let sam = serde_json::from_str::<Value>(&out).unwrap();
    let sam_id = sam["id"].as_u64().unwrap();
    s.set_password(&token_in(sam["link"].as_str().unwrap()), PASSWORD)
        .await;

    // Sam has no rights: the management tools are neither listed nor callable.
    let sam_session = s.login("sam@example.test", PASSWORD).await.unwrap();
    let (_, st) = sam_session
        .call(
            Method::POST,
            "/api/tokens",
            json!({"name": "phone", "password": PASSWORD}),
        )
        .await;
    let sam_token = st["token"].as_str().unwrap().to_string();
    let (_, list) = s.mcp(&sam_token, "tools/list", json!({})).await;
    assert!(!list.to_string().contains("user_create"));
    assert!(!s.tool(&sam_token, "users_list", json!({})).await.0);

    let (ok, _) = s
        .tool(&token, "settings_save", json!({"app_name": "Kasse"}))
        .await;
    assert!(ok);
    assert!(
        !s.tool(&token, "user_delete", json!({"id": sam_id})).await.0,
        "needs confirm"
    );
    assert!(
        s.tool(
            &token,
            "user_delete",
            json!({"id": sam_id, "confirm": true})
        )
        .await
        .0
    );
    assert_eq!(s.mcp(&sam_token, "tools/list", json!({})).await.0, 401);

    let id = t["id"].as_u64().unwrap();
    assert!(a.get("/api/tokens").await.1.to_string().contains("laptop"));
    assert!(!a.get("/api/tokens").await.1.to_string().contains(&token));
    assert_eq!(
        a.call(Method::DELETE, &format!("/api/tokens/{id}"), json!({}))
            .await
            .0,
        200
    );
    assert_eq!(s.mcp(&token, "tools/list", json!({})).await.0, 401);
}

#[tokio::test]
async fn a_new_password_link_ends_assistant_access_and_a_new_one_needs_the_password() {
    let s = start().await;
    let a = s.admin().await;
    let path = "/api/tokens";
    for refused in [
        json!({"name": "laptop"}),
        json!({"name": "laptop", "password": "not my password"}),
    ] {
        let (code, v) = a.call(Method::POST, path, refused).await;
        assert!(code.is_client_error(), "{code} {v}");
    }
    assert_eq!(a.get(path).await.1, json!([]));
    let (code, t) = a
        .call(
            Method::POST,
            path,
            json!({"name": "laptop", "password": PASSWORD}),
        )
        .await;
    assert_eq!(code, 201, "{t}");
    let token = t["token"].as_str().unwrap();
    assert_eq!(s.mcp(token, "tools/list", json!({})).await.0, 200);

    // Another person's access is not touched.
    let sam = invited(&s, &a, "sam@example.test", &[]).await;
    let (_, t) = sam
        .call(
            Method::POST,
            path,
            json!({"name": "phone", "password": PASSWORD}),
        )
        .await;
    let sam_token = t["token"].as_str().unwrap();

    let id = a.me["id"].as_u64().unwrap();
    let link = format!("/api/users/{id}/password-link");
    let (_, link) = a.call(Method::POST, &link, json!({})).await;
    // The link alone changes nothing, only its use does.
    assert_eq!(s.mcp(token, "tools/list", json!({})).await.0, 200);
    s.set_password(&token_in(link["link"].as_str().unwrap()), PASSWORD)
        .await;
    assert_eq!(s.mcp(token, "tools/list", json!({})).await.0, 401);
    assert_eq!(s.mcp(sam_token, "tools/list", json!({})).await.0, 200);
    let a = s.login("admin@example.test", PASSWORD).await.unwrap();
    assert_eq!(a.get(path).await.1, json!([]));
}

#[tokio::test]
async fn an_assistant_never_gets_success_for_a_value_of_the_wrong_kind() {
    let s = start().await;
    let a = s.admin().await;
    let (_, t) = a
        .call(
            Method::POST,
            "/api/tokens",
            json!({"name": "laptop", "password": PASSWORD}),
        )
        .await;
    let token = t["token"].as_str().unwrap().to_string();
    let (_, sam) = a
        .call(
            Method::POST,
            "/api/users",
            json!({"email": "sam@example.test", "name": "Sam"}),
        )
        .await;
    let sam = sam["id"].as_u64().unwrap();
    let groups = a.get("/api/groups").await.1;
    let users = a.get("/api/users").await.1;

    for (tool, arguments) in [
        // A group number sent as text must not create a second group.
        (
            "group_save",
            json!({"id": "1", "name": "Neu", "rights": []}),
        ),
        ("user_update", json!({"id": sam, "disabled": "true"})),
        ("user_update", json!({"id": sam, "name": 5})),
        ("user_update", json!({"id": sam, "email": false})),
    ] {
        let (ok, out) = s.tool(&token, tool, arguments.clone()).await;
        assert!(!ok, "{tool} {arguments} reported success: {out}");
    }
    assert_eq!(a.get("/api/groups").await.1, groups);
    assert_eq!(a.get("/api/users").await.1, users);

    // `null` still means "leave it as it is".
    let (ok, out) = s
        .tool(
            &token,
            "user_update",
            json!({"id": sam, "name": null, "disabled": true}),
        )
        .await;
    assert!(ok, "{out}");
}

// Several threads: the blocking command line calls must not stall the proxy.
#[tokio::test(flavor = "multi_thread")]
async fn a_lost_database_is_named_instead_of_reporting_health() {
    // A proxy in front of the database that can be cut.
    let server = server_url();
    let (prefix, target) = server.rsplit_once('@').unwrap();
    let (prefix, target) = (prefix.to_owned(), target.to_owned());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let proxy = tokio::spawn(async move {
        let mut open = tokio::task::JoinSet::new();
        loop {
            let (mut inbound, _) = listener.accept().await.unwrap();
            let target = target.clone();
            open.spawn(async move {
                let mut outbound = tokio::net::TcpStream::connect(target).await.unwrap();
                let _ = tokio::io::copy_bidirectional(&mut inbound, &mut outbound).await;
            });
        }
    });
    let s = start_on(&format!("{prefix}@127.0.0.1:{port}")).await;
    let admin = s.admin().await;
    assert_eq!(admin.get("/api/status").await.0, StatusCode::OK);
    let ready = format!("{}/ready", s.base);
    assert_eq!(
        Client::new().get(&ready).send().await.unwrap().status(),
        200
    );

    proxy.abort();
    let started = std::time::Instant::now();
    let (status, body) = admin.get("/api/status").await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");
    assert!(
        body["error"].as_str().unwrap().contains("Datenbank"),
        "{body}"
    );
    assert!(started.elapsed() < Duration::from_secs(10));
    // The probe of the operator says the same.
    let probe = Client::new().get(&ready).send().await.unwrap();
    assert_eq!(probe.status(), 503);
    assert_eq!(probe.text().await.unwrap(), "database unavailable");
}

#[tokio::test]
async fn an_unknown_address_gets_a_way_out_on_the_command_line() {
    let s = start().await;
    let (ok, out) = s.cli(&["user", "link", "--email", "nobody@example.test"]);
    assert!(!ok);
    assert!(out.contains("admin.sh create"), "{out}");
}

/// Runs setup.sh with a stand-in for Docker that only knows `compose version`.
fn setup_sh(dir: &std::path::Path, email: &str, more: &[&str]) -> (bool, String) {
    use std::os::unix::fs::PermissionsExt;
    let docker = dir.join("docker");
    std::fs::write(&docker, "#!/bin/sh\n[ \"$2\" = version ]\n").unwrap();
    std::fs::set_permissions(&docker, std::fs::Permissions::from_mode(0o755)).unwrap();
    let path = format!("{}:{}", dir.display(), std::env::var("PATH").unwrap());
    let out = Command::new("bash")
        .arg(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/deploy/compose/setup.sh"
        ))
        .args(["--yes", "--public-url", "https://tickets.example.test"])
        .args(["--admin-email", email, "--admin-name", "Alex Admin"])
        .args(more)
        .env("PATH", path)
        .env("BESTIX_ENV_FILE", dir.join("env"))
        .output()
        .unwrap();
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn setup_never_ends_without_a_way_to_an_account() {
    let dir = std::env::temp_dir().join(format!("bestix-setup-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();

    // A mistyped address stops before anything is written.
    let (ok, out) = setup_sh(&dir, "alex.example.test", &[]);
    assert!(!ok);
    assert!(out.contains("E-Mail-Adresse"), "{out}");
    assert!(!dir.join("env").exists(), "{out}");

    // A later failure, and the next call, both name the command that creates the account.
    let (ok, out) = setup_sh(&dir, "alex@example.test", &[]);
    assert!(!ok);
    assert!(out.contains("admin.sh create"), "{out}");
    let (ok, out) = setup_sh(&dir, "alex@example.test", &[]);
    assert!(!ok);
    assert!(out.contains("admin.sh create"), "{out}");
    // The hint never repeats a version that may be the very cause.
    std::fs::remove_file(dir.join("env")).unwrap();
    let (ok, out) = setup_sh(&dir, "alex@example.test", &["--tag", "0000000"]);
    assert!(!ok);
    assert!(!out.contains("update.sh --tag 0000000"), "{out}");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Runs restore.sh from a copy of the scripts with a stand-in for Docker that records what it is asked to do.
/// `dump` is the exit status of the database dump.
fn restore_sh(dir: &std::path::Path, dump: u8, flags: &[&str]) -> (bool, String) {
    use std::os::unix::fs::PermissionsExt;
    let scripts = dir.join("deploy/compose");
    std::fs::create_dir_all(&scripts).unwrap();
    for name in ["lib.sh", "backup.sh", "restore.sh"] {
        let from = format!("{}/deploy/compose/{name}", env!("CARGO_MANIFEST_DIR"));
        std::fs::copy(from, scripts.join(name)).unwrap();
        std::fs::set_permissions(scripts.join(name), std::fs::Permissions::from_mode(0o755))
            .unwrap();
    }
    let log = dir.join("docker.log");
    let _ = std::fs::remove_file(&log);
    let docker = dir.join("docker");
    let fake = format!(
        "#!/bin/sh\necho \"$@\" >> '{}'\ncase \"$*\" in *mariadb-dump*) echo '-- dump'; exit {dump};; esac\n",
        log.display()
    );
    std::fs::write(&docker, fake).unwrap();
    std::fs::set_permissions(&docker, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::write(dir.join("env"), "").unwrap();
    // An empty gzip file is enough: nothing reads it for real.
    let mut gzip = Command::new("gzip");
    let empty = gzip.stdin(Stdio::null()).arg("-c").output().unwrap().stdout;
    std::fs::write(dir.join("old.sql.gz"), empty).unwrap();
    let out = Command::new("bash")
        .arg(scripts.join("restore.sh"))
        .arg(dir.join("old.sql.gz"))
        .args(flags)
        .env(
            "PATH",
            format!("{}:{}", dir.display(), std::env::var("PATH").unwrap()),
        )
        .env("BESTIX_ENV_FILE", dir.join("env"))
        .output()
        .unwrap();
    (
        out.status.success(),
        std::fs::read_to_string(log).unwrap_or_default(),
    )
}

#[test]
fn restoring_keeps_a_copy_of_what_it_replaces() {
    let dir = std::env::temp_dir().join(format!("bestix-restore-{}", std::process::id()));
    let backups = || std::fs::read_dir(dir.join("backups")).map_or(0, |d| d.count());

    let (ok, log) = restore_sh(&dir, 0, &["--yes"]);
    assert!(ok, "{log}");
    let dump = log.find("mariadb-dump").expect("no backup before restore");
    assert!(dump < log.find("DROP DATABASE").unwrap(), "{log}");
    assert_eq!(backups(), 1);

    // Without a copy nothing is replaced ...
    let (ok, log) = restore_sh(&dir, 1, &["--yes"]);
    assert!(!ok);
    assert!(!log.contains("DROP DATABASE"), "{log}");

    // ... unless the operator says so, because a broken database may be the reason to restore.
    let (ok, log) = restore_sh(&dir, 1, &["--yes", "--no-backup"]);
    assert!(ok, "{log}");
    assert!(!log.contains("mariadb-dump"), "{log}");
    assert!(log.contains("DROP DATABASE"), "{log}");
    std::fs::remove_dir_all(&dir).unwrap();
}

fn fachtag(organizer: u64) -> Value {
    json!({
        "organizer_id": organizer, "name": "Fachtag Herbst", "starts_at": "2099-09-18T09:00",
        "location": "Stadthalle Beispielstadt",
        "ticket_types": [{"name": "Teilnahmekarte", "price_cents": 12900, "capacity": 100}],
    })
}

#[tokio::test]
async fn an_event_is_created_published_and_listed_in_web_and_assistant() {
    let s = start().await;
    let a = s.admin().await;
    assert_eq!(a.get("/api/events?organizer=1").await.1, json!([]));
    let (code, made) = a.call(Method::POST, "/api/events", fachtag(1)).await;
    assert_eq!(code, 201, "{made}");
    let id = made["id"].as_u64().unwrap();
    let path = format!("/api/events/{id}");
    assert_eq!(a.get(&path).await.1["status"], "draft");

    // A draft can be changed.
    let mut change = fachtag(1);
    change["location"] = json!("Forum am Park");
    change["ticket_types"][0]["capacity"] = Value::Null;
    assert_eq!(a.call(Method::PUT, &path, change.clone()).await.0, 200);
    let read = a.get(&path).await.1;
    assert_eq!(read["location"], "Forum am Park");
    assert_eq!(read["ticket_types"][0]["capacity"], Value::Null);
    assert_eq!(read["starts_at"], "2099-09-18T09:00");

    // Missing and wrong input is explained.
    for (field, value) in [
        ("name", json!("  ")),
        ("location", json!("")),
        ("starts_at", json!("2099-02-30T09:00")),
        ("starts_at", json!("soon")),
        ("ticket_types", json!([])),
        ("ticket_types", json!([{"name": "", "price_cents": 1}])),
        (
            "ticket_types",
            json!([{"name": "A", "price_cents": 100000000}]),
        ),
    ] {
        let mut bad = fachtag(1);
        bad[field] = value;
        let (code, body) = a.call(Method::POST, "/api/events", bad).await;
        assert_eq!(code, 400, "{field}: {body}");
    }
    // Two ticket types of one event never share a name: buyers could not tell them apart.
    let mut twice = fachtag(1);
    twice["ticket_types"] = json!([
        {"name": "Teilnahmekarte", "price_cents": 12900},
        {"name": " teilnahmekarte ", "price_cents": 6900},
    ]);
    for (method, url) in [(Method::POST, "/api/events"), (Method::PUT, path.as_str())] {
        let (code, body) = a.call(method, url, twice.clone()).await;
        assert_eq!(code, 400, "{body}");
        // Says which two and what they are called, and at which field.
        let message = body["error"].as_str().unwrap();
        assert!(message.contains("Kartenarten 1 und 2"), "{body}");
        assert!(message.contains("„teilnahmekarte“"), "{body}");
        assert_eq!(body["field"], "ticket_types.1.name", "{body}");
    }
    assert_eq!(
        a.get(&path).await.1["ticket_types"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let mut past = fachtag(1);
    past["starts_at"] = json!("2001-01-01T09:00");
    let old = a.call(Method::POST, "/api/events", past).await.1["id"].clone();
    let publish_old = format!("/api/events/{old}/publish");
    assert_eq!(a.call(Method::POST, &publish_old, json!({})).await.0, 400);

    let publish = format!("{path}/publish");
    assert_eq!(a.call(Method::POST, &publish, json!({})).await.0, 200);
    assert_eq!(a.call(Method::POST, &publish, json!({})).await.0, 400);
    assert_eq!(a.call(Method::PUT, &path, change).await.0, 400);
    let list = a.get("/api/events?organizer=1").await.1;
    let row = list
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["id"] == id)
        .unwrap();
    assert_eq!(row["status"], "published");
    assert_eq!(row["name"], "Fachtag Herbst");
    assert_eq!(row["capacity"], Value::Null);
    assert_eq!(row["sold"], 0);

    // The assistant does the same, and publishes only with the person's agreement.
    let token = a
        .call(
            Method::POST,
            "/api/tokens",
            json!({"name": "a", "password": PASSWORD}),
        )
        .await
        .1["token"]
        .as_str()
        .unwrap()
        .to_string();
    let (ok, out) = s.tool(&token, "event_save", twice).await;
    assert!(!ok && out.contains("Kartenarten 1 und 2"), "{out}");
    let (ok, out) = s.tool(&token, "event_save", fachtag(1)).await;
    assert!(ok, "{out}");
    let id = serde_json::from_str::<Value>(&out).unwrap()["id"]
        .as_u64()
        .unwrap();
    let (ok, out) = s
        .tool(&token, "event_publish", json!({"id": id, "confirm": false}))
        .await;
    assert!(!ok, "{out}");
    let (ok, out) = s
        .tool(&token, "event_publish", json!({"id": id, "confirm": true}))
        .await;
    assert!(ok, "{out}");
    let (ok, out) = s
        .tool(&token, "events_list", json!({"organizer_id": 1}))
        .await;
    assert!(ok && out.contains("published"), "{out}");
    let (ok, out) = s.tool(&token, "event_read", json!({"id": id})).await;
    assert!(ok && out.contains("Teilnahmekarte"), "{out}");
    let (ok, out) = s
        .tool(
            &token,
            "organizer_rename",
            json!({"id": 1, "name": "Akademie Beispielstadt"}),
        )
        .await;
    assert!(ok, "{out}");
    let (ok, out) = s.tool(&token, "organizers_list", json!({})).await;
    assert!(ok && out.contains("Akademie"), "{out}");
}

/// Invites a person into the given groups and signs them in.
#[tokio::test]
async fn coming_events_are_listed_first_and_past_ones_are_marked_in_web_and_assistant() {
    let s = start().await;
    let a = s.admin().await;
    let mut db = MySqlConnection::connect(&s.db_url).await.unwrap();
    // Name, start, end. Past events are moved there afterwards: they cannot be published with a past date.
    for (name, starts_at, ends_at) in [
        ("Older", "2001-01-01T09:00", ""),
        ("Later", "2099-09-18T09:00", ""),
        ("Recent", "2002-01-01T09:00", "2002-01-01T17:00"),
        ("Running", "2003-01-01T09:00", "2099-01-01T09:00"),
        ("Sooner", "2098-01-01T09:00", ""),
    ] {
        let mut event = fachtag(1);
        event["name"] = json!(name);
        event["starts_at"] = json!(starts_at);
        event["ends_at"] = json!(ends_at);
        let (code, body) = a.call(Method::POST, "/api/events", event).await;
        assert_eq!(code, 201, "{body}");
    }
    // Started today and without an end: not over before the day is.
    sqlx::query("UPDATE events SET starts_at = DATE(UTC_TIMESTAMP() + INTERVAL 1 HOUR) WHERE name = 'Sooner'")
        .execute(&mut db)
        .await
        .unwrap();

    let check = |list: &Value| {
        let rows: Vec<(&str, bool)> = list
            .as_array()
            .unwrap()
            .iter()
            .map(|e| (e["name"].as_str().unwrap(), e["past"].as_bool().unwrap()))
            .collect();
        assert_eq!(
            rows,
            [
                ("Running", false),
                ("Sooner", false),
                ("Later", false),
                ("Recent", true),
                ("Older", true),
            ]
        );
    };
    check(&a.get("/api/events?organizer=1").await.1);
    let token = a
        .call(
            Method::POST,
            "/api/tokens",
            json!({"name": "a", "password": PASSWORD}),
        )
        .await
        .1["token"]
        .as_str()
        .unwrap()
        .to_string();
    let (ok, out) = s
        .tool(&token, "events_list", json!({"organizer_id": 1}))
        .await;
    assert!(ok, "{out}");
    let list: Value = serde_json::from_str(&out).unwrap();
    check(&list);

    // One event says the same as the list, in web and assistant.
    for row in list.as_array().unwrap() {
        let id = row["id"].as_u64().unwrap();
        let one = a.get(&format!("/api/events/{id}")).await.1;
        assert_eq!(one["past"], row["past"], "{one}");
        let (ok, out) = s.tool(&token, "event_read", json!({"id": id})).await;
        assert!(ok, "{out}");
        let one: Value = serde_json::from_str(&out).unwrap();
        assert_eq!(one["past"], row["past"], "{one}");
    }
}

#[tokio::test]
async fn each_event_has_its_own_paper_and_punch_everywhere() {
    let s = start().await;
    let a = s.admin().await;
    let make = |body: Value| a.call(Method::POST, "/api/events", body);
    let first = make(fachtag(1)).await.1["id"].as_u64().unwrap();
    let second = make(fachtag(1)).await.1["id"].as_u64().unwrap();
    let one = a.get(&format!("/api/events/{first}")).await.1;
    let two = a.get(&format!("/api/events/{second}")).await.1;
    assert_ne!(one["paper"], two["paper"], "{one} {two}");
    assert_ne!(one["punch"], two["punch"], "{one} {two}");

    // Chosen values are kept, also by a change that leaves them out.
    let mut chosen = fachtag(1);
    chosen["paper"] = json!("blue");
    chosen["punch"] = json!("bolt");
    let path = format!("/api/events/{second}");
    assert_eq!(a.call(Method::PUT, &path, chosen.clone()).await.0, 200);
    assert_eq!(a.call(Method::PUT, &path, fachtag(1)).await.0, 200);
    let read = a.get(&path).await.1;
    assert_eq!(
        (&read["paper"], &read["punch"]),
        (&json!("blue"), &json!("bolt")),
        "{read}"
    );
    for field in ["paper", "punch"] {
        let mut bad = fachtag(1);
        bad[field] = json!("purple");
        let (code, body) = a.call(Method::PUT, &path, bad).await;
        assert_eq!(code, 400, "{field}: {body}");
    }

    // The assistant chooses them too.
    let token = a
        .call(
            Method::POST,
            "/api/tokens",
            json!({"name": "a", "password": PASSWORD}),
        )
        .await
        .1["token"]
        .as_str()
        .unwrap()
        .to_string();
    let mut by_assistant = fachtag(1);
    by_assistant["paper"] = json!("rose");
    by_assistant["punch"] = json!("heart");
    let (ok, out) = s.tool(&token, "event_save", by_assistant).await;
    assert!(ok, "{out}");
    let id = serde_json::from_str::<Value>(&out).unwrap()["id"]
        .as_u64()
        .unwrap();
    let (ok, out) = s.tool(&token, "event_read", json!({"id": id})).await;
    assert!(ok && out.contains("rose") && out.contains("heart"), "{out}");

    // Buyers see the same paper on the start page, the event page and their order.
    a.save_shop(organizer_data()).await;
    assert_eq!(
        a.call(Method::POST, &format!("{path}/publish"), json!({}))
            .await
            .0,
        200
    );
    let list = a.get("/api/events?organizer=1").await.1;
    let row = list.as_array().unwrap().iter().find(|e| e["id"] == second);
    assert_eq!(row.unwrap()["paper"], "blue", "{list}");
    let (_, front) = shop_get(&s, "/api/shop?organizer=1").await;
    assert_eq!(front["events"][0]["paper"], "blue", "{front}");
    let (_, page) = shop_get(&s, &format!("/api/shop/events/{second}")).await;
    assert_eq!(page["punch"], "bolt", "{page}");
    let ticket = page["ticket_types"][0]["id"].as_u64().unwrap();
    let (status, placed) = order(&s, buyer(second, ticket, 1)).await;
    assert_eq!(status, 201, "{placed}");
    let token = placed["token"].as_str().unwrap();
    let (_, seen) = shop_get(&s, &format!("/api/shop/orders/{token}")).await;
    assert_eq!(seen["event"]["paper"], "blue", "{seen}");
    assert_eq!(seen["event"]["punch"], "bolt", "{seen}");
}

async fn invited(s: &Service, a: &Session, email: &str, group_ids: &[u64]) -> Session {
    let (code, made) = a
        .call(
            Method::POST,
            "/api/users",
            json!({"email": email, "name": "Kim", "group_ids": group_ids}),
        )
        .await;
    assert_eq!(code, 201, "{made}");
    s.set_password(&token_in(made["link"].as_str().unwrap()), PASSWORD)
        .await;
    s.login(email, PASSWORD).await.unwrap()
}

async fn group_id(a: &Session, organizer: u64, name: &str) -> u64 {
    a.get("/api/groups")
        .await
        .1
        .as_array()
        .unwrap()
        .iter()
        .find(|g| g["organizer_id"] == organizer && g["name"] == name)
        .unwrap_or_else(|| panic!("no role {name}"))["id"]
        .as_u64()
        .unwrap()
}

#[tokio::test]
async fn roles_hold_only_within_their_organizer() {
    let s = start().await;
    let a = s.admin().await;
    let (ok, out) = s.cli(&["organizer", "create", "--name", "Zweiter Veranstalter"]);
    assert!(ok, "{out}");
    let first = a.call(Method::POST, "/api/events", fachtag(1)).await.1["id"].clone();
    let second = a.call(Method::POST, "/api/events", fachtag(2)).await.1["id"].clone();

    let owner = invited(
        &s,
        &a,
        "two@example.test",
        &[group_id(&a, 2, "Inhaber").await],
    )
    .await;
    assert_eq!(owner.me["rights"], json!([]));
    assert_eq!(owner.me["organizers"].as_array().unwrap().len(), 1);
    assert_eq!(owner.me["organizers"][0]["id"], 2);
    assert_eq!(owner.get(&format!("/api/events/{second}")).await.0, 200);
    for (method, path) in [
        (Method::GET, format!("/api/events/{first}")),
        (Method::PUT, format!("/api/events/{first}")),
        (Method::POST, format!("/api/events/{first}/publish")),
    ] {
        assert_eq!(owner.call(method, &path, fachtag(1)).await.0, 404, "{path}");
    }
    assert_eq!(owner.get("/api/events?organizer=1").await.0, 403);
    assert_eq!(
        owner.call(Method::POST, "/api/events", fachtag(1)).await.0,
        403
    );
    // A draft cannot be moved to another organizer through a change.
    let moved = owner
        .call(Method::PUT, &format!("/api/events/{second}"), fachtag(1))
        .await;
    assert_eq!(moved.0, 200);
    assert_eq!(
        a.get("/api/events?organizer=1")
            .await
            .1
            .as_array()
            .unwrap()
            .len(),
        1
    );

    let reader = invited(
        &s,
        &a,
        "read@example.test",
        &[group_id(&a, 1, "Nur Lesen").await],
    )
    .await;
    assert_eq!(reader.get("/api/events?organizer=1").await.0, 200);
    assert_eq!(
        reader.call(Method::POST, "/api/events", fachtag(1)).await.0,
        403
    );
    let publish = format!("/api/events/{first}/publish");
    assert_eq!(reader.call(Method::POST, &publish, json!({})).await.0, 403);
    assert_eq!(
        reader
            .call(
                Method::PUT,
                "/api/settings",
                json!({"organizers": [{"id": 1, "name": "X"}]})
            )
            .await
            .0,
        403
    );

    // The shop's settings belong to the settings of the system.
    for (method, path) in [
        (Method::GET, "/api/organizers/1/shop"),
        (Method::POST, "/api/organizers/1/shop/check"),
    ] {
        assert_eq!(reader.call(method, path, json!({})).await.0, 403, "{path}");
    }

    // A role for one organizer never carries rights over the whole system.
    let (code, body) = a
        .call(
            Method::POST,
            "/api/groups",
            json!({"name": "Sneaky", "rights": ["users.manage"], "organizer_id": 2}),
        )
        .await;
    assert_eq!(code, 400, "{body}");

    // Who manages people but has no event rights can neither hand out a role nor take over its holder.
    let (_, made) = a
        .call(
            Method::POST,
            "/api/groups",
            json!({"name": "Personal", "rights": ["users.manage"]}),
        )
        .await;
    let staff = invited(
        &s,
        &a,
        "staff@example.test",
        &[made["id"].as_u64().unwrap()],
    )
    .await;
    let grab = json!({"email": "new@example.test", "name": "New", "group_ids": [group_id(&a, 2, "Inhaber").await]});
    assert_eq!(staff.call(Method::POST, "/api/users", grab).await.0, 403);
    let link = format!("/api/users/{}/password-link", owner.me["id"]);
    assert_eq!(staff.call(Method::POST, &link, json!({})).await.0, 403);
}

#[tokio::test]
async fn three_replicas_share_sessions_and_the_login_brake() {
    let s = start().await;
    let a = s.admin().await;
    let two = replica(&s, DATA_KEY).await.expect("second replica");
    let three = replica(&s, DATA_KEY).await.expect("third replica");
    let there = Session {
        base: three.base.clone(),
        cookie: a.cookie.clone(),
        csrf: a.csrf.clone(),
        me: Value::Null,
    };
    assert_eq!(
        there.call(Method::POST, "/api/events", fachtag(1)).await.0,
        201
    );
    assert_eq!(
        a.get("/api/events?organizer=1")
            .await
            .1
            .as_array()
            .unwrap()
            .len(),
        1
    );
    for n in 0..10 {
        let at = [&s, &two, &three][n % 3];
        assert_eq!(
            at.login("admin@example.test", "nope nope nope").await.err(),
            Some(StatusCode::UNAUTHORIZED)
        );
    }
    for at in [&s, &two, &three] {
        assert_eq!(
            at.login("admin@example.test", PASSWORD).await.err(),
            Some(StatusCode::TOO_MANY_REQUESTS)
        );
    }
}

#[tokio::test]
async fn a_wrong_data_key_stops_the_start() {
    let s = start().await;
    assert!(replica(&s, DATA_KEY).await.is_some());
    assert!(replica(&s, &"2".repeat(64)).await.is_none());
    assert!(replica(&s, "short").await.is_none());
}

/// A passkey in software: what a phone or security key does, so the server side can be tested byte by byte.
struct Authenticator {
    key: p256::ecdsa::SigningKey,
    id: Vec<u8>,
    counter: u32,
}

fn b64(bytes: &[u8]) -> String {
    base64::Engine::encode(&base64::engine::general_purpose::URL_SAFE_NO_PAD, bytes)
}

fn client_data(kind: &str, challenge: &str, origin: &str) -> Vec<u8> {
    json!({"type": kind, "challenge": challenge, "origin": origin, "crossOrigin": false})
        .to_string()
        .into_bytes()
}

/// User present and verified.
const VERIFIED: u8 = 0x05;

impl Authenticator {
    fn new(seed: u8) -> Self {
        Self {
            key: p256::ecdsa::SigningKey::from_slice(&[seed; 32]).unwrap(),
            id: vec![seed; 16],
            counter: 0,
        }
    }

    fn data(&self, rp_id: &str, flags: u8) -> Vec<u8> {
        let mut data = sha2::Digest::finalize(sha2::Digest::chain_update(
            <sha2::Sha256 as sha2::Digest>::new(),
            rp_id,
        ))
        .to_vec();
        data.push(flags);
        data.extend(self.counter.to_be_bytes());
        data
    }

    fn register(&self, challenge: &Value, origin: &str) -> Value {
        use p256::pkcs8::EncodePublicKey;
        let mut data = self.data(challenge["rp_id"].as_str().unwrap(), VERIFIED | 0x40);
        data.extend([0; 16]);
        data.extend((self.id.len() as u16).to_be_bytes());
        data.extend(&self.id);
        let public = self.key.verifying_key().to_public_key_der().unwrap();
        json!({
            "name": "Laptop", "public_key": b64(public.as_bytes()),
            "authenticator_data": b64(&data),
            "client_data_json": b64(&client_data("webauthn.create", challenge["challenge"].as_str().unwrap(), origin)),
        })
    }

    fn assert(&mut self, challenge: &Value, origin: &str, flags: u8) -> Value {
        use p256::ecdsa::signature::Signer;
        self.counter += 1;
        let data = self.data(challenge["rp_id"].as_str().unwrap(), flags);
        let client = client_data(
            "webauthn.get",
            challenge["challenge"].as_str().unwrap(),
            origin,
        );
        let mut signed = data.clone();
        signed.extend(sha2::Digest::finalize(sha2::Digest::chain_update(
            <sha2::Sha256 as sha2::Digest>::new(),
            &client,
        )));
        let signature: p256::ecdsa::Signature = self.key.sign(&signed);
        json!({
            "credential_id": b64(&self.id), "authenticator_data": b64(&data),
            "client_data_json": b64(&client), "signature": b64(signature.to_der().as_bytes()),
        })
    }
}

async fn post(base: &str, path: &str, body: &Value) -> reqwest::Response {
    Client::new()
        .post(format!("{base}{path}"))
        .json(body)
        .send()
        .await
        .unwrap()
}

async fn passkey_challenge(base: &str) -> Value {
    let r = post(base, "/api/login/passkey/challenge", &json!({})).await;
    assert_eq!(r.status(), 200);
    r.json().await.unwrap()
}

async fn register_challenge(a: &Session) -> Value {
    let (code, c) = a
        .call(
            Method::POST,
            "/api/account/passkeys/challenge",
            json!({"password": PASSWORD}),
        )
        .await;
    assert_eq!(code, 200, "{c}");
    c
}

#[tokio::test]
async fn a_passkey_signs_in_on_any_replica_and_only_with_everything_right() {
    let s = start().await;
    let a = s.admin().await;
    let other = replica(&s, DATA_KEY).await.expect("second replica");
    let mut key = Authenticator::new(7);
    let list = "/api/account/passkeys";

    // Adding one needs the own password.
    let (code, refused) = a
        .call(
            Method::POST,
            "/api/account/passkeys/challenge",
            json!({"password": "not my password"}),
        )
        .await;
    assert_eq!(code, 400, "{refused}");
    let c = register_challenge(&a).await;
    let elsewhere = key.register(&c, "https://evil.example.test");
    assert_eq!(a.call(Method::POST, list, elsewhere).await.0, 400);
    let c = register_challenge(&a).await;
    let right = key.register(&c, &s.base);
    assert_eq!(a.call(Method::POST, list, right.clone()).await.0, 201);
    // The challenge is used up.
    assert_eq!(a.call(Method::POST, list, right).await.0, 400);
    let listed = a.get(list).await.1;
    assert_eq!(listed.as_array().unwrap().len(), 1);
    assert_eq!(listed[0]["name"], "Laptop");
    assert_eq!(listed[0]["last_used_at"], Value::Null);

    // The challenge of one replica is answered to another one.
    let c = passkey_challenge(&s.base).await;
    let answer = key.assert(&c, &s.base, VERIFIED);
    let r = post(&other.base, "/api/login/passkey", &answer).await;
    assert_eq!(r.status(), 200);
    let cookie = r.headers()["set-cookie"].to_str().unwrap().to_string();
    assert!(cookie.contains("HttpOnly") && cookie.contains("SameSite=Strict"));
    assert_eq!(
        r.json::<Value>().await.unwrap()["email"],
        "admin@example.test"
    );
    assert!(a.get(list).await.1[0]["last_used_at"].is_string());

    // Replayed, wrong origin, without verification, another key, a counter that goes back: all refused.
    let login = "/api/login/passkey";
    assert_eq!(post(&s.base, login, &answer).await.status(), 401);
    let c = passkey_challenge(&s.base).await;
    let phished = key.assert(&c, "https://evil.example.test", VERIFIED);
    assert_eq!(post(&s.base, login, &phished).await.status(), 401);
    let c = passkey_challenge(&s.base).await;
    let touched_only = key.assert(&c, &s.base, 0x01);
    assert_eq!(post(&s.base, login, &touched_only).await.status(), 401);
    let c = passkey_challenge(&s.base).await;
    let mut forger = Authenticator::new(9);
    forger.id = key.id.clone();
    forger.counter = 100;
    assert_eq!(
        post(&s.base, login, &forger.assert(&c, &s.base, VERIFIED))
            .await
            .status(),
        401
    );
    let c = passkey_challenge(&s.base).await;
    key.counter = 0;
    assert_eq!(
        post(&s.base, login, &key.assert(&c, &s.base, VERIFIED))
            .await
            .status(),
        401
    );
    key.counter = 50;

    // A new password through a link removes the passkeys: whoever recovers the account starts clean.
    let id = a.get("/api/me").await.1["id"].as_u64().unwrap();
    let (_, link) = a
        .call(
            Method::POST,
            &format!("/api/users/{id}/password-link"),
            json!({}),
        )
        .await;
    s.set_password(&token_in(link["link"].as_str().unwrap()), PASSWORD)
        .await;
    let c = passkey_challenge(&s.base).await;
    assert_eq!(
        post(&s.base, login, &key.assert(&c, &s.base, VERIFIED))
            .await
            .status(),
        401
    );

    // Removing one.
    let a = s
        .login("admin@example.test", PASSWORD)
        .await
        .expect("login");
    let c = register_challenge(&a).await;
    assert_eq!(
        a.call(Method::POST, list, key.register(&c, &s.base))
            .await
            .0,
        201
    );
    let pid = a.get(list).await.1[0]["id"].as_u64().unwrap();
    assert_eq!(
        a.call(Method::DELETE, &format!("{list}/{pid}"), json!({}))
            .await
            .0,
        200
    );
    assert_eq!(a.get(list).await.1, json!([]));
    let c = passkey_challenge(&s.base).await;
    assert_eq!(
        post(&s.base, login, &key.assert(&c, &s.base, VERIFIED))
            .await
            .status(),
        401
    );
}

// ---- Shop ---------------------------------------------------------------------------------------------------

/// A public request, as a buyer's browser sends it: no session. `host` stands for the shop's own domain.
async fn public(
    s: &Service,
    method: Method,
    path: &str,
    host: Option<&str>,
    body: Value,
) -> (StatusCode, Value) {
    let mut r = Client::new().request(method.clone(), format!("{}{path}", s.base));
    if let Some(host) = host {
        r = r.header("host", host);
    }
    if method != Method::GET {
        r = r.json(&body);
    }
    let r = r.send().await.unwrap();
    (r.status(), r.json().await.unwrap_or(Value::Null))
}

async fn shop_get(s: &Service, path: &str) -> (StatusCode, Value) {
    public(s, Method::GET, path, None, Value::Null).await
}

/// Solves a fresh task of the bot protection the way the shop page does.
async fn solved(s: &Service) -> (String, u64) {
    let (status, task) = shop_get(s, "/api/shop/challenge").await;
    assert_eq!(status, 200, "{task}");
    let challenge = task["challenge"].as_str().unwrap().to_string();
    let bits = task["bits"].as_u64().unwrap() as u32;
    let nonce = (0u64..)
        .find(|n| verification::leading_zero_bits(&challenge, *n) >= bits)
        .unwrap();
    (challenge, nonce)
}

fn buyer(event: u64, ticket: u64, quantity: u32) -> Value {
    json!({
        "event_id": event,
        "items": [{"ticket_type_id": ticket, "quantity": quantity}],
        "name": "Robin Beispiel",
        "email": "robin@example.test",
    })
}

async fn order(s: &Service, mut body: Value) -> (StatusCode, Value) {
    let (challenge, nonce) = solved(s).await;
    body["challenge"] = json!(challenge);
    body["nonce"] = json!(nonce);
    public(s, Method::POST, "/api/shop/orders", None, body).await
}

fn organizer_data() -> Value {
    json!({
        "shop_domain": "",
        "imprint_url": "https://www.example.test/imprint",
        "privacy_url": "https://www.example.test/privacy",
        "address": "Beispielweg 1", "postal_code": "54321", "city": "Musterdorf",
        "tax_number": "DE123456789", "iban": "DE02120300000000202051", "bic": "BYLADEM1001",
        "contact_name": "Alex Beispiel", "contact_phone": "+49 30 1234567",
        "contact_email": "tickets@example.test",
    })
}

/// A published event of organizer 1: (event id, ticket type id).
async fn on_sale(a: &Session, name: &str, price_cents: u64, capacity: u32, max: u32) -> (u64, u64) {
    let (status, v) = a
        .call(
            Method::POST,
            "/api/events",
            json!({
                "organizer_id": 1, "name": name, "starts_at": "2027-09-18T09:00",
                "location": "Stadthalle Beispielstadt", "max_per_order": max,
                "ticket_types": [{"name": "Teilnahmekarte", "price_cents": price_cents, "capacity": capacity}],
            }),
        )
        .await;
    assert_eq!(status, 201, "{v}");
    let id = v["id"].as_u64().unwrap();
    let (status, v) = a
        .call(
            Method::POST,
            &format!("/api/events/{id}/publish"),
            json!({}),
        )
        .await;
    assert_eq!(status, 200, "{v}");
    let (_, event) = a.get(&format!("/api/events/{id}")).await;
    assert_eq!(event["max_per_order"], max);
    (id, event["ticket_types"][0]["id"].as_u64().unwrap())
}

#[tokio::test]
async fn a_guest_orders_tickets_and_sees_how_to_pay() {
    let s = start().await;
    let a = s.admin().await;
    let (status, v) = shop_get(&s, "/api/shop?organizer=1").await;
    assert_eq!(status, 200, "{v}");
    assert_eq!(v["events"], json!([]));

    let (event, ticket) = on_sale(&a, "Fachtag Herbst 2027", 12900, 5, 4).await;
    // Without the seller's data no paid order is taken, and the place stays free.
    let (status, v) = order(&s, buyer(event, ticket, 1)).await;
    assert_eq!(status, 400, "{v}");
    assert!(v["error"].as_str().unwrap().contains("Rechnung"), "{v}");
    let (status, v) = a.save_shop(organizer_data()).await;
    assert_eq!(status, 200, "{v}");

    let (_, v) = shop_get(&s, "/api/shop?organizer=1").await;
    assert_eq!(v["organizer"]["name"], "Mein Veranstalter");
    assert_eq!(
        v["organizer"]["imprint_url"],
        "https://www.example.test/imprint"
    );
    assert_eq!(v["events"][0]["name"], "Fachtag Herbst 2027");
    assert_eq!(v["events"][0]["from_cents"], 12900);
    assert_eq!(v["events"][0]["sold_out"], false);
    let (status, v) = shop_get(&s, &format!("/api/shop/events/{event}")).await;
    assert_eq!(status, 200, "{v}");
    assert_eq!(v["max_per_order"], 4);
    assert_eq!(v["ticket_types"][0]["remaining"], 5);

    // Two tickets for a company: over 250 € the invoice needs the address.
    let mut body = buyer(event, ticket, 2);
    body["company"] = json!("Praxis Beispiel");
    body["newsletter"] = json!(true);
    let (status, v) = order(&s, body.clone()).await;
    assert_eq!(status, 400, "{v}");
    assert!(v["error"].as_str().unwrap().contains("Anschrift"), "{v}");
    body["street"] = json!("Musterstraße 4");
    body["postal_code"] = json!("12345");
    body["city"] = json!("Beispielstadt");
    let (status, v) = order(&s, body).await;
    assert_eq!(status, 201, "{v}");
    let token = v["token"].as_str().unwrap().to_string();

    let (status, v) = shop_get(&s, &format!("/api/shop/orders/{token}")).await;
    assert_eq!(status, 200, "{v}");
    assert_eq!(v["status"], "reserved");
    assert_eq!(v["total_cents"], 25800);
    assert_eq!(v["email"], "robin@example.test");
    assert_eq!(v["event"]["name"], "Fachtag Herbst 2027");
    assert_eq!(v["items"][0]["quantity"], 2);
    assert_eq!(v["payment"]["recipient"], "Mein Veranstalter");
    assert_eq!(v["payment"]["iban"], "DE02120300000000202051");
    assert!(
        v["payment"]["reference"]
            .as_str()
            .unwrap()
            .starts_with("RE-")
    );
    assert!(v["payment"]["qr_svg"].as_str().unwrap().contains("<svg"));
    assert!(v["reserved_until"].as_str().unwrap().ends_with('Z'));
    let pdf = Client::new()
        .get(format!("{}/api/shop/orders/{token}/invoice", s.base))
        .send()
        .await
        .unwrap();
    assert_eq!(pdf.status(), 200);
    assert_eq!(pdf.headers()["content-type"], "application/pdf");
    assert!(pdf.bytes().await.unwrap().starts_with(b"%PDF"));
    assert_eq!(shop_get(&s, "/api/shop/orders/unknown").await.0, 404);
    let (_, list) = a.get("/api/events?organizer=1").await;
    assert_eq!(list[0]["sold"], 2);

    let mut c = MySqlConnection::connect(&s.db_url).await.unwrap();
    let consent: bool = sqlx::query_scalar("SELECT newsletter FROM orders")
        .fetch_one(&mut c)
        .await
        .unwrap();
    assert!(consent);
}

#[tokio::test]
async fn the_shop_refuses_bots_and_wrong_orders() {
    let s = start().await;
    let a = s.admin().await;
    a.save_shop(organizer_data()).await;
    let (event, ticket) = on_sale(&a, "Austauschabend", 3500, 3, 2).await;

    // No solution, a wrong one, and one that was already used.
    let (status, _) = public(&s, Method::POST, "/api/shop/orders", None, {
        let mut b = buyer(event, ticket, 1);
        b["challenge"] = json!("made.up");
        b["nonce"] = json!(1);
        b
    })
    .await;
    assert_eq!(status, 400);
    let (challenge, nonce) = solved(&s).await;
    let mut body = buyer(event, ticket, 1);
    body["challenge"] = json!(challenge);
    body["nonce"] = json!(nonce);
    let send = |body: Value| public(&s, Method::POST, "/api/shop/orders", None, body);
    // A mistake in the form does not use up the solved task.
    let mut wrong = body.clone();
    wrong["email"] = json!("no-address");
    let (status, v) = send(wrong).await;
    assert_eq!(status, 400);
    assert!(v["error"].as_str().unwrap().contains("E-Mail"), "{v}");
    assert_eq!(send(body.clone()).await.0, 201);
    let (status, v) = send(body).await;
    assert_eq!(status, 400, "{v}");
    assert!(
        v["error"].as_str().unwrap().contains("Sicherheitsprüfung"),
        "{v}"
    );

    // More than allowed at once, more than are left, then sold out.
    let (status, v) = order(&s, buyer(event, ticket, 3)).await;
    assert_eq!(status, 400, "{v}");
    assert_eq!(order(&s, buyer(event, ticket, 2)).await.0, 201);
    let (status, v) = order(&s, buyer(event, ticket, 1)).await;
    assert_eq!(status, 400);
    assert!(v["error"].as_str().unwrap().contains("ausverkauft"), "{v}");
    let (_, v) = shop_get(&s, "/api/shop?organizer=1").await;
    assert_eq!(v["events"][0]["sold_out"], true);

    // A draft is not for sale.
    let (_, v) = a
        .call(
            Method::POST,
            "/api/events",
            json!({"organizer_id": 1, "name": "Entwurf", "starts_at": "2027-10-01T10:00", "location": "Ort",
                   "ticket_types": [{"name": "Karte", "price_cents": 0}]}),
        )
        .await;
    let draft = v["id"].as_u64().unwrap();
    assert_eq!(
        shop_get(&s, &format!("/api/shop/events/{draft}")).await.0,
        404
    );
}

#[tokio::test]
async fn one_address_cannot_reserve_without_end() {
    let s = start().await;
    let a = s.admin().await;
    let (event, ticket) = on_sale(&a, "Kostenfrei", 0, 100, 10).await;
    for _ in 0..10 {
        assert_eq!(order(&s, buyer(event, ticket, 1)).await.0, 201);
    }
    assert_eq!(order(&s, buyer(event, ticket, 1)).await.0, 429);
}

#[tokio::test(flavor = "multi_thread")]
async fn one_address_cannot_pass_the_limit_with_orders_at_the_same_time() {
    let s = std::sync::Arc::new(start().await);
    let a = s.admin().await;
    let (event, ticket) = on_sale(&a, "Kostenfrei", 0, 100, 10).await;
    let mut solving = tokio::task::JoinSet::new();
    for _ in 0..30 {
        let s = s.clone();
        solving.spawn(async move { solved(&s).await });
    }
    let mut sending = tokio::task::JoinSet::new();
    for (challenge, nonce) in solving.join_all().await {
        let s = s.clone();
        let mut body = buyer(event, ticket, 1);
        body["challenge"] = json!(challenge);
        body["nonce"] = json!(nonce);
        sending
            .spawn(async move { public(&s, Method::POST, "/api/shop/orders", None, body).await });
    }
    let answers = sending.join_all().await;
    let taken = answers.iter().filter(|(code, _)| *code == 201).count();
    assert!(taken <= 10, "{taken} orders at once");
    assert!(
        answers.iter().all(|(c, _)| *c == 201 || *c == 429),
        "{answers:?}"
    );
    // A refused order does not count: the rest of the ten is still there, and not one more.
    for _ in taken..10 {
        assert_eq!(order(&s, buyer(event, ticket, 1)).await.0, 201);
    }
    assert_eq!(order(&s, buyer(event, ticket, 1)).await.0, 429);
}

#[tokio::test]
async fn an_invoice_opens_whatever_characters_the_names_have() {
    let s = start().await;
    let a = s.admin().await;
    assert_eq!(a.save_shop(organizer_data()).await.0, 200);
    let (event, ticket) = on_sale(&a, "Sommerfest 🎉", 12900, 5, 4).await;
    for name in ["Robin Beispiel", "王小明", "Robin\nBeispiel"] {
        let mut body = buyer(event, ticket, 1);
        body["name"] = json!(name);
        let (status, v) = order(&s, body).await;
        assert_eq!(status, 201, "{v}");
        let token = v["token"].as_str().unwrap();
        let r = reqwest::get(format!("{}/api/shop/orders/{token}/invoice", s.base))
            .await
            .unwrap();
        assert_eq!(r.status(), 200, "{name:?}");
        assert!(r.bytes().await.unwrap().starts_with(b"%PDF-"));
    }
}

#[tokio::test]
async fn an_organizers_own_domain_shows_its_shop_and_its_state() {
    let s = start().await;
    let a = s.admin().await;
    let port = s.base.rsplit(':').next().unwrap().to_string();
    let (event, _) = on_sale(&a, "Fachtag", 0, 10, 10).await;
    let host = format!("shop.localhost:{port}");

    assert_eq!(
        public(&s, Method::GET, "/api/shop", Some(&host), Value::Null)
            .await
            .0,
        404
    );
    let mut data = organizer_data();
    data["shop_domain"] = json!("https://Shop.localhost/");
    let (status, v) = a.save_shop(data.clone()).await;
    assert_eq!(status, 200, "{v}");
    let (_, v) = a.get("/api/organizers/1/shop").await;
    assert_eq!(v["shop_domain"], "shop.localhost");
    assert_eq!(v["shop_url"], format!("http://shop.localhost:{port}/"));
    let (status, v) = public(&s, Method::GET, "/api/shop", Some(&host), Value::Null).await;
    assert_eq!(status, 200, "{v}");
    assert_eq!(v["events"][0]["id"], event);
    assert_eq!(v["own_domain"], true);

    // Name and certificate of the domain, as the service itself can see them.
    let (status, v) = a
        .call(Method::POST, "/api/organizers/1/shop/check", json!({}))
        .await;
    assert_eq!(status, 200, "{v}");
    assert_eq!(v["dns"]["ok"], true, "{v}");
    assert_eq!(v["reachable"]["ok"], true, "{v}");
    data["shop_domain"] = json!("nothing.invalid");
    a.save_shop(data.clone()).await;
    let (_, v) = a
        .call(Method::POST, "/api/organizers/1/shop/check", json!({}))
        .await;
    assert_eq!(v["dns"]["ok"], false, "{v}");
    assert_eq!(v["reachable"]["ok"], false, "{v}");
    data["shop_domain"] = json!("not a domain");
    assert_eq!(a.save_shop(data.clone()).await.0, 400);

    // The other organizer keeps its events to itself and cannot take the same domain.
    let (ok, out) = s.cli(&["organizer", "create", "--name", "Andere"]);
    assert!(ok, "{out}");
    data["shop_domain"] = json!("other.example.test");
    let second = json!({"organizers": [{"id": 2, "shop": data.clone()}]});
    assert_eq!(a.call(Method::PUT, "/api/settings", second).await.0, 200);
    let other = Some("other.example.test");
    let (_, v) = public(&s, Method::GET, "/api/shop", other, Value::Null).await;
    assert_eq!(v["events"], json!([]));
    let path = format!("/api/shop/events/{event}");
    assert_eq!(
        public(&s, Method::GET, &path, other, Value::Null).await.0,
        404
    );
    assert_eq!(a.save_shop(data).await.0, 400);

    // Only with the right to change settings.
    assert_eq!(shop_get(&s, "/api/organizers/1/shop").await.0, 401);
}

#[tokio::test]
async fn an_assistant_sets_up_the_shop() {
    let s = start().await;
    let a = s.admin().await;
    let (status, v) = a
        .call(
            Method::POST,
            "/api/tokens",
            json!({"name": "test", "password": PASSWORD}),
        )
        .await;
    assert_eq!(status, 201, "{v}");
    let token = v["token"].as_str().unwrap().to_string();
    let (ok, out) = s
        .tool(
            &token,
            "organizer_shop_save",
            json!({"id": 1, "city": "Musterdorf"}),
        )
        .await;
    assert!(ok, "{out}");
    let (ok, out) = s
        .tool(
            &token,
            "organizer_shop_save",
            json!({"id": 1, "shop_domain": "nothing.invalid"}),
        )
        .await;
    assert!(ok, "{out}");
    let (ok, out) = s
        .tool(&token, "organizer_shop_read", json!({"id": 1}))
        .await;
    assert!(
        ok && out.contains("Musterdorf") && out.contains("nothing.invalid"),
        "{out}"
    );
    let (ok, out) = s
        .tool(&token, "organizer_domain_check", json!({"id": 1}))
        .await;
    assert!(ok && out.contains("\"dns\""), "{out}");
}

#[tokio::test]
async fn buyers_read_what_an_event_is_about() {
    let s = start().await;
    let a = s.admin().await;
    let body = |ends_at: &str| {
        json!({
            "organizer_id": 1, "name": "Fachtag", "starts_at": "2027-09-18T09:00",
            "location": "Stadthalle Beispielstadt", "summary": "Ein Tag Vorträge.",
            "description": "Vier Vorträge.\nMittagessen.", "ends_at": ends_at, "address": "Beispielweg 1",
            "ticket_types": [{"name": "Teilnahmekarte", "price_cents": 0, "description": "Mit Mittagessen"}],
        })
    };
    let (status, v) = a
        .call(Method::POST, "/api/events", body("2027-09-18T08:00"))
        .await;
    assert_eq!(status, 400, "an event does not end before it starts: {v}");
    let (status, v) = a
        .call(Method::POST, "/api/events", body("2027-09-18T17:00"))
        .await;
    assert_eq!(status, 201, "{v}");
    let id = v["id"].as_u64().unwrap();
    let (status, v) = a
        .call(
            Method::POST,
            &format!("/api/events/{id}/publish"),
            json!({}),
        )
        .await;
    assert_eq!(status, 200, "{v}");
    for path in [
        format!("/api/events/{id}"),
        format!("/api/shop/events/{id}"),
    ] {
        let (_, v) = a.get(&path).await;
        assert_eq!(v["summary"], "Ein Tag Vorträge.", "{path}: {v}");
        assert_eq!(v["description"], "Vier Vorträge.\nMittagessen.");
        assert_eq!(v["ends_at"], "2027-09-18T17:00");
        assert_eq!(v["address"], "Beispielweg 1");
        assert_eq!(v["ticket_types"][0]["description"], "Mit Mittagessen");
    }
}

#[tokio::test]
async fn publishing_says_what_the_shop_still_misses() {
    let s = start().await;
    let a = s.admin().await;
    let draft = |price: u64| {
        json!({
            "organizer_id": 1, "name": "Fachtag", "starts_at": "2027-09-18T09:00",
            "location": "Stadthalle Beispielstadt",
            "ticket_types": [{"name": "Teilnahmekarte", "price_cents": price}],
        })
    };
    let (_, v) = a.get("/api/organizers/1/publish-warnings?paid=true").await;
    let text = v["warnings"].to_string();
    assert!(
        text.contains("Rechnung") && text.contains("Impressum") && text.contains("Datenschutz"),
        "{v}"
    );
    let (_, v) = a.get("/api/organizers/1/publish-warnings?paid=false").await;
    assert!(!v["warnings"].to_string().contains("Rechnung"), "{v}");

    let (_, v) = a.call(Method::POST, "/api/events", draft(12900)).await;
    let id = v["id"].as_u64().unwrap();
    let (status, v) = a
        .call(
            Method::POST,
            "/api/tokens",
            json!({"name": "test", "password": PASSWORD}),
        )
        .await;
    assert_eq!(status, 201, "{v}");
    let token = v["token"].as_str().unwrap().to_string();
    let (ok, out) = s
        .tool(&token, "event_publish", json!({"id": id, "confirm": true}))
        .await;
    assert!(ok && out.contains("Rechnung"), "{out}");

    let (status, v) = a.save_shop(organizer_data()).await;
    assert_eq!(status, 200, "{v}");
    let (_, v) = a.get("/api/organizers/1/publish-warnings?paid=true").await;
    assert_eq!(v["warnings"], json!([]));
}

#[tokio::test]
async fn an_address_that_cannot_receive_mail_is_refused() {
    let s = start().await;
    let a = s.admin().await;
    let (event, ticket) = on_sale(&a, "Fachtag", 0, 5, 4).await;
    for bad in ["kim@x", "kim@example.", "kim@.test", "kim@example.t"] {
        let mut new = buyer(event, ticket, 1);
        new["email"] = json!(bad);
        let (status, v) = order(&s, new).await;
        assert_eq!(status, 400, "{bad}: {v}");
        assert!(v["error"].as_str().unwrap().contains("E-Mail"), "{v}");
    }
}

// ---- Mails ----------------------------------------------------------------------------------------------------

/// A mail server that only keeps what it is given.
#[derive(Clone)]
struct MailServer {
    url: String,
    received: std::sync::Arc<std::sync::Mutex<Vec<Vec<u8>>>>,
}

struct Mail {
    to: String,
    from: String,
    reply_to: String,
    subject: String,
    text: String,
    html: String,
    attachments: Vec<String>,
    /// Content of the attachments, in the same order.
    files: Vec<Vec<u8>>,
}

async fn mail_server() -> MailServer {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let server = MailServer {
        url: format!("smtp://{}", listener.local_addr().unwrap()),
        received: Default::default(),
    };
    let received = server.received.clone();
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let received = received.clone();
            tokio::spawn(async move {
                let (read, mut write) = stream.into_split();
                let mut read = BufReader::new(read);
                let mut data: Option<Vec<u8>> = None;
                write.write_all(b"220 test\r\n").await.ok()?;
                loop {
                    let mut line = Vec::new();
                    if read.read_until(b'\n', &mut line).await.ok()? == 0 {
                        return Some(());
                    }
                    let answer: &[u8] = match data.as_mut() {
                        Some(body) if line == b".\r\n" => {
                            received.lock().unwrap().push(std::mem::take(body));
                            data = None;
                            b"250 ok\r\n"
                        }
                        Some(body) => {
                            body.extend_from_slice(line.strip_prefix(b".").unwrap_or(&line));
                            continue;
                        }
                        None if line.starts_with(b"DATA") => {
                            data = Some(Vec::new());
                            b"354 go\r\n"
                        }
                        None if line.starts_with(b"QUIT") => b"221 bye\r\n",
                        None => b"250 ok\r\n",
                    };
                    write.write_all(answer).await.ok()?;
                }
            });
        }
        Some(())
    });
    server
}

fn read_mail(raw: &[u8]) -> Mail {
    use mailparse::{MailHeaderMap, ParsedMail};
    let parsed = mailparse::parse_mail(raw).unwrap();
    let header = |name: &str| parsed.headers.get_first_value(name).unwrap_or_default();
    let mut mail = Mail {
        to: header("To"),
        from: header("From"),
        reply_to: header("Reply-To"),
        subject: header("Subject"),
        text: String::new(),
        html: String::new(),
        attachments: Vec::new(),
        files: Vec::new(),
    };
    fn walk(part: &ParsedMail, mail: &mut Mail) {
        let file = part
            .get_content_disposition()
            .params
            .get("filename")
            .cloned();
        match (file, part.ctype.mimetype.as_str()) {
            (Some(file), _) => {
                mail.attachments.push(file);
                mail.files.push(part.get_body_raw().unwrap());
            }
            (None, "text/plain") => mail.text = part.get_body().unwrap().replace("\r\n", "\n"),
            (None, "text/html") => mail.html = part.get_body().unwrap(),
            _ => part.subparts.iter().for_each(|p| walk(p, mail)),
        }
    }
    walk(&parsed, &mut mail);
    mail
}

impl MailServer {
    /// Waits for the `n`th mail (from 1) and reads it.
    async fn mail(&self, n: usize) -> Mail {
        for _ in 0..150 {
            let raw = self.received.lock().unwrap().get(n - 1).cloned();
            if let Some(raw) = raw {
                return read_mail(&raw);
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        panic!("mail {n} did not arrive");
    }
}

async fn start_with_mail() -> (Service, MailServer) {
    let server = mail_server().await;
    let s = start_with(
        &server_url(),
        &[
            ("BESTIX_SMTP_URL", server.url.clone()),
            ("BESTIX_MAIL_FROM", "tickets@example.test".to_string()),
        ],
    )
    .await;
    (s, server)
}

#[tokio::test]
async fn a_buyer_gets_the_order_with_invoice_and_link_in_the_organizers_wording() {
    let (s, server) = start_with_mail().await;
    let a = s.admin().await;
    let (event, ticket) = on_sale(&a, "Fachtag", 12900, 10, 5).await;
    let (status, v) = a.save_shop(organizer_data()).await;
    assert_eq!(status, 200, "{v}");
    let (status, mails) = a.get("/api/organizers/1/mails").await;
    assert_eq!(status, 200, "{mails}");
    assert_eq!(mails["configured"], true);
    let kinds: Vec<&str> = mails["templates"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["kind"].as_str().unwrap())
        .collect();
    assert_eq!(
        kinds,
        [
            "order",
            "paid",
            "reminder",
            "day_before",
            "changed",
            "called_off",
            "cancelled",
            "message"
        ]
    );

    let wording = json!({"subject": "Ihre Karten für {veranstaltung}",
        "body": "Hallo {name},\n\n{bestellung}\n\n{zahlung}\n\n{link}\n\n<b>nicht fett</b>"});
    let (status, answer) = a
        .call(Method::PUT, "/api/organizers/1/mails/order", wording)
        .await;
    assert_eq!(status, 200, "{answer}");

    // Over 250 € the invoice needs the address.
    let mut body = buyer(event, ticket, 2);
    body["street"] = json!("Musterstraße 4");
    body["postal_code"] = json!("12345");
    body["city"] = json!("Beispielstadt");
    body["company"] = json!("Praxis Beispiel");
    let (status, placed) = order(&s, body).await;
    assert_eq!(status, 201, "{placed}");
    let mail = server.mail(1).await;
    assert!(mail.to.contains("robin@example.test"), "{}", mail.to);
    assert!(mail.from.contains("tickets@example.test"), "{}", mail.from);
    assert!(mail.reply_to.contains('@'), "{}", mail.reply_to);
    assert_eq!(mail.subject, "Ihre Karten für Fachtag");
    for part in [
        "Hallo Robin Beispiel,",
        "2 × Teilnahmekarte",
        "258,00 €",
        "IBAN: DE02 1203 0000 0000 2020 51",
        &format!("/order/{}", placed["token"].as_str().unwrap()),
    ] {
        assert!(mail.text.contains(part), "{part}: {}", mail.text);
    }
    assert!(mail.html.contains("&lt;b&gt;nicht fett"), "{}", mail.html);
    assert_eq!(mail.attachments.len(), 1, "{:?}", mail.attachments);
    assert!(mail.attachments[0].starts_with("Rechnung-"));

    // Back to the program's text.
    let (status, _) = a
        .call(Method::DELETE, "/api/organizers/1/mails/order", json!({}))
        .await;
    assert_eq!(status, 200);
    let (_, mails) = a.get("/api/organizers/1/mails").await;
    assert_eq!(mails["templates"][0]["changed"], false);
}

#[tokio::test]
async fn mail_link_and_administration_hand_out_the_same_invoice() {
    let (s, server) = start_with_mail().await;
    let a = s.admin().await;
    assert_eq!(a.save_shop(organizer_data()).await.0, 200);
    let (event, ticket) = on_sale(&a, "Fachtag", 12900, 10, 5).await;
    let (status, placed) = order(&s, buyer(event, ticket, 1)).await;
    assert_eq!(status, 201, "{placed}");
    let mail = server.mail(1).await;
    let pdf = async |url: String| {
        let r = Client::new()
            .get(url)
            .header("cookie", &a.cookie)
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 200);
        r.bytes().await.unwrap().to_vec()
    };
    let token = placed["token"].as_str().unwrap();
    let link = pdf(format!("{}/api/shop/orders/{token}/invoice", s.base)).await;
    let (_, list) = a.get("/api/invoices?organizer=1").await;
    let administration = pdf(format!("{}/api/invoices/{}/pdf", s.base, list[0]["id"])).await;
    // The standard design of a new invoice carries the payment code, so a difference would lose it.
    assert!(mail.files[0] == link, "the mail attaches another invoice");
    assert!(
        administration == link,
        "the administration downloads another invoice"
    );
}

#[tokio::test]
async fn the_mail_names_the_payment_deadline_as_a_day_in_germany() {
    let (s, server) = start_with_mail().await;
    let a = s.admin().await;
    assert_eq!(a.save_shop(organizer_data()).await.0, 200);
    let (event, ticket) = on_sale(&a, "Fachtag", 12900, 10, 5).await;
    // A reservation that ends at 00:30 German time; the service must be done with the date before it mails.
    let mut db = MySqlConnection::connect(&s.db_url).await.unwrap();
    sqlx::raw_sql(
        "CREATE TRIGGER late_deadline BEFORE INSERT ON orders FOR EACH ROW \
         SET NEW.reserved_until = '2099-01-16 23:30:00'",
    )
    .execute(&mut db)
    .await
    .unwrap();
    let (status, placed) = order(&s, buyer(event, ticket, 1)).await;
    assert_eq!(status, 201, "{placed}");
    let mail = server.mail(1).await;
    assert!(mail.text.contains("17.01.2099"), "{}", mail.text);
}

#[tokio::test]
async fn the_operator_chooses_how_an_organizers_invoice_numbers_look() {
    let s = start().await;
    let a = s.admin().await;
    assert_eq!(a.save_shop(organizer_data()).await.0, 200);
    let (event, ticket) = on_sale(&a, "Fachtag", 12900, 10, 5).await;
    let choose = |organizer: &str, format: &str| {
        s.cli(&[
            "organizer",
            "invoice-format",
            "--name",
            organizer,
            "--format",
            format,
        ])
    };
    for bad in [
        "RE-{year}",
        "RE-{number}-{number}",
        "RE-{month}-{number}",
        "RE-{number:x}",
        "RE-1{number}",
        "{year}{number:4}",
        "RE\n{number}",
        "A-very-long-prefix-for-an-invoice-{year}-{number:4}",
    ] {
        let (ok, text) = choose("Mein Veranstalter", bad);
        assert!(!ok, "{bad}: {text}");
    }
    assert!(!choose("Niemand", "R-{number}").0);
    let (ok, text) = choose("Mein Veranstalter", "{year}/A {number:3}");
    assert!(ok, "{text}");

    let numbers = async || {
        let (status, placed) = order(&s, buyer(event, ticket, 1)).await;
        assert_eq!(status, 201, "{placed}");
        let (_, list) = a.get("/api/invoices?organizer=1").await;
        list[0]["number"].as_str().unwrap().to_string()
    };
    let (first, second) = (numbers().await, numbers().await);
    assert!(first.ends_with("/A 001") && first.len() == 10, "{first}");
    assert_eq!(second, first.replace("001", "002"));

    // Numbers are already out: another layout could repeat one or start again at 1.
    let (ok, text) = choose("Mein Veranstalter", "RE-{number}");
    assert!(!ok && text.contains("ersten Rechnung"), "{text}");
    assert_eq!(numbers().await, first.replace("001", "003"));
}

#[tokio::test]
async fn wording_is_checked_and_previewed_in_web_and_assistant() {
    let s = start().await;
    let a = s.admin().await;
    let refused = |kind: &'static str, subject: &'static str, body: &'static str| {
        let a = &a;
        async move {
            let (status, answer) = a
                .call(
                    Method::PUT,
                    &format!("/api/organizers/1/mails/{kind}"),
                    json!({"subject": subject, "body": body}),
                )
                .await;
            assert_eq!(status, 400, "{answer}");
            (
                answer["field"].as_str().unwrap().to_string(),
                answer["error"].as_str().unwrap().to_string(),
            )
        }
    };
    let (field, message) = refused("order", "Hallo", "Hallo {nmae}").await;
    assert_eq!(field, "body");
    assert!(message.contains("{nmae}"), "{message}");
    let (field, message) = refused("message", "Neuigkeiten", "Hallo {name}").await;
    assert_eq!(field, "body");
    assert!(message.contains("{nachricht}"), "{message}");
    assert_eq!(refused("order", " ", "Hallo").await.0, "subject");

    let (status, preview) = a
        .call(
            Method::POST,
            "/api/organizers/1/mails/day_before/preview",
            json!({"subject": "Morgen: {veranstaltung}", "body": "Bis morgen, {name}!"}),
        )
        .await;
    assert_eq!(status, 200, "{preview}");
    assert!(preview["subject"].as_str().unwrap().starts_with("Morgen: "));
    assert!(preview["html"].as_str().unwrap().contains("Bis morgen, "));

    // Without a mail server nothing can be sent, and the page says so.
    let (_, mails) = a.get("/api/organizers/1/mails").await;
    assert_eq!(mails["configured"], false);

    let (status, created) = a
        .call(
            Method::POST,
            "/api/tokens",
            json!({"name": "Laptop", "password": PASSWORD}),
        )
        .await;
    assert_eq!(status, 201);
    let token = created["token"].as_str().unwrap();
    let (ok, out) = s
        .tool(
            token,
            "mail_save",
            json!({"organizer_id": 1, "kind": "paid", "subject": "Danke", "body": "Danke, {name}."}),
        )
        .await;
    assert!(ok, "{out}");
    let (ok, out) = s
        .tool(token, "mails_read", json!({"organizer_id": 1}))
        .await;
    assert!(ok && out.contains("Danke, {name}."), "{out}");
    let (ok, out) = s
        .tool(
            token,
            "mail_preview",
            json!({"organizer_id": 1, "kind": "paid"}),
        )
        .await;
    assert!(ok && out.contains("Danke, "), "{out}");
    let (ok, out) = s
        .tool(
            token,
            "mail_reset",
            json!({"organizer_id": 1, "kind": "paid"}),
        )
        .await;
    assert!(ok, "{out}");
    let (ok, out) = s
        .tool(
            token,
            "mail_save",
            json!({"organizer_id": 1, "kind": "paid", "subject": "Danke", "body": "{x}"}),
        )
        .await;
    assert!(!ok && out.contains("{x}"), "{out}");
}

#[tokio::test]
async fn a_message_reaches_every_participant_once() {
    let (s, server) = start_with_mail().await;
    let a = s.admin().await;
    let (event, ticket) = on_sale(&a, "Fachtag", 0, 20, 5).await;
    let path = format!("/api/events/{event}/mails");
    let send = json!({"kind": "message", "message": "Der Einlass beginnt um 8 Uhr."});
    let (status, answer) = a.call(Method::POST, &path, send.clone()).await;
    assert_eq!(status, 400, "nobody to write to: {answer}");

    // Two orders of one person and one of another.
    for email in [
        "robin@example.test",
        "Robin@example.test",
        "kim@example.test",
    ] {
        let mut body = buyer(event, ticket, 1);
        body["email"] = json!(email);
        assert_eq!(order(&s, body).await.0, 201);
    }
    server.mail(3).await;
    let (_, info) = a.get(&path).await;
    assert_eq!(info, json!({"configured": true, "recipients": 2}));
    let (status, answer) = a.call(Method::POST, &path, send).await;
    assert_eq!(status, 200, "{answer}");
    assert_eq!(answer["recipients"], 2);
    let mut to = Vec::new();
    for n in [4, 5] {
        let mail = server.mail(n).await;
        assert!(
            mail.text.contains("Der Einlass beginnt um 8 Uhr."),
            "{}",
            mail.text
        );
        to.push(mail.to.to_lowercase());
    }
    to.sort();
    assert!(to[0].contains("kim@") && to[1].contains("robin@"), "{to:?}");

    let (status, created) = a
        .call(
            Method::POST,
            "/api/tokens",
            json!({"name": "Laptop", "password": PASSWORD}),
        )
        .await;
    assert_eq!(status, 201);
    let token = created["token"].as_str().unwrap();
    let call = json!({"id": event, "kind": "called_off", "message": "Leider fällt der Tag aus."});
    let (ok, _) = s.tool(token, "event_mail_send", call.clone()).await;
    assert!(!ok, "needs the person's consent");
    let mut call = call;
    call["confirm"] = json!(true);
    let (ok, out) = s.tool(token, "event_mail_send", call).await;
    assert!(ok, "{out}");
    let mail = server.mail(6).await;
    assert!(mail.subject.contains("Absage"), "{}", mail.subject);
    assert!(mail.text.contains("Leider fällt der Tag aus."));
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert_eq!(server.received.lock().unwrap().len(), 7, "each mail once");
}

// ---- Customer accounts -----------------------------------------------------------------------------------------

/// A buyer's browser: signed in to the account of one organizer.
struct Buyer {
    base: String,
    organizer: u64,
    cookie: String,
    csrf: String,
}

impl Buyer {
    async fn raw(&self, method: Method, path: &str, body: Value) -> reqwest::Response {
        let mut r = Client::new()
            .request(method.clone(), format!("{}{path}", self.base))
            .header("cookie", &self.cookie)
            .header("x-csrf-token", &self.csrf);
        if method != Method::GET {
            r = r.json(&body);
        }
        r.send().await.unwrap()
    }

    /// A call below `/api/shop/{organizer}/account`.
    async fn call(&self, method: Method, path: &str, body: Value) -> (StatusCode, Value) {
        let path = format!("/api/shop/{}/account{path}", self.organizer);
        let r = self.raw(method, &path, body).await;
        (r.status(), r.json().await.unwrap_or(Value::Null))
    }

    async fn account(&self) -> Value {
        let (status, v) = self.call(Method::GET, "", Value::Null).await;
        assert_eq!(status, 200, "{v}");
        v
    }

    async fn orders(&self) -> Vec<Value> {
        let (status, v) = self.call(Method::GET, "/orders", Value::Null).await;
        assert_eq!(status, 200, "{v}");
        v.as_array().unwrap().clone()
    }

    async fn file(&self, order: &Value, name: &str) -> (StatusCode, Vec<u8>) {
        let path = format!(
            "/api/shop/{}/account/orders/{}/{name}",
            self.organizer,
            order["id"].as_u64().unwrap()
        );
        let r = self.raw(Method::GET, &path, Value::Null).await;
        (r.status(), r.bytes().await.unwrap().to_vec())
    }

    /// Orders while signed in.
    async fn order(&self, mut body: Value) -> (StatusCode, Value) {
        let s = Client::new();
        let task: Value = s
            .get(format!("{}/api/shop/challenge", self.base))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        let challenge = task["challenge"].as_str().unwrap().to_string();
        let bits = task["bits"].as_u64().unwrap() as u32;
        let nonce = (0u64..)
            .find(|n| verification::leading_zero_bits(&challenge, *n) >= bits)
            .unwrap();
        body["challenge"] = json!(challenge);
        body["nonce"] = json!(nonce);
        body["signed_in"] = json!(true);
        let r = self.raw(Method::POST, "/api/shop/orders", body).await;
        (r.status(), r.json().await.unwrap_or(Value::Null))
    }
}

impl MailServer {
    fn count(&self) -> usize {
        self.received.lock().unwrap().len()
    }

    /// The first mail after `from` to this address whose text contains `needle`.
    async fn find(&self, from: usize, to: &str, needle: &str) -> Mail {
        for _ in 0..150 {
            let raw = self.received.lock().unwrap().clone();
            let found = raw.iter().skip(from).map(|m| read_mail(m)).find(|m| {
                m.to.to_lowercase().contains(&to.to_lowercase()) && m.text.contains(needle)
            });
            if let Some(mail) = found {
                return mail;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        panic!("no mail to {to} with {needle}");
    }
}

/// What the sign-in mail carries: (the secret of the link, the code).
fn sign_in_secrets(mail: &Mail) -> (String, String) {
    let token = mail
        .text
        .split("account/login/")
        .nth(1)
        .and_then(|rest| rest.split_whitespace().next())
        .unwrap_or_else(|| panic!("no link in {}", mail.text));
    let code = mail
        .text
        .split(|c: char| !c.is_ascii_digit())
        .find(|part| part.len() == 6)
        .unwrap_or_else(|| panic!("no code in {}", mail.text));
    (token.to_string(), code.to_string())
}

/// Asks for the sign-in mail: (the browser's request, link secret, code).
async fn ask_to_sign_in(
    s: &Service,
    server: &MailServer,
    organizer: u64,
    email: &str,
) -> (String, String, String) {
    let from = server.count();
    let (status, v) = public(
        s,
        Method::POST,
        &format!("/api/shop/{organizer}/account/login"),
        None,
        json!({"email": email}),
    )
    .await;
    assert_eq!(status, 200, "{v}");
    let mail = server.find(from, email, "account/login/").await;
    let (token, code) = sign_in_secrets(&mail);
    (v["request"].as_str().unwrap().to_string(), token, code)
}

/// Completes a sign-in: the buyer, or the status that refused it.
async fn complete(
    s: &Service,
    organizer: u64,
    way: &str,
    body: Value,
) -> Result<Buyer, StatusCode> {
    let r = post(
        &s.base,
        &format!("/api/shop/{organizer}/account/login/{way}"),
        &body,
    )
    .await;
    if r.status() != 200 {
        return Err(r.status());
    }
    let cookie = r.headers()["set-cookie"].to_str().unwrap().to_string();
    assert!(
        cookie.contains("HttpOnly") && cookie.contains("SameSite=Strict"),
        "{cookie}"
    );
    let v: Value = r.json().await.unwrap();
    Ok(Buyer {
        base: s.base.clone(),
        organizer,
        cookie: cookie.split(';').next().unwrap().to_string(),
        csrf: v["csrf"].as_str().unwrap().to_string(),
    })
}

async fn signed_in_buyer(s: &Service, server: &MailServer, organizer: u64, email: &str) -> Buyer {
    let (_, token, _) = ask_to_sign_in(s, server, organizer, email).await;
    complete(s, organizer, "link", json!({"token": token}))
        .await
        .unwrap_or_else(|status| panic!("sign-in of {email}: {status}"))
}

/// A shop with mail that can sell paid tickets: (service, mail server, admin, event, ticket).
async fn account_shop() -> (Service, MailServer, Session, u64, u64) {
    let (s, server) = start_with_mail().await;
    let a = s.admin().await;
    assert_eq!(a.save_shop(organizer_data()).await.0, 200);
    let (event, ticket) = on_sale(&a, "Fachtag Herbst 2027", 12900, 50, 10).await;
    (s, server, a, event, ticket)
}

fn ordered_by(email: &str, event: u64, ticket: u64) -> Value {
    let mut body = buyer(event, ticket, 1);
    body["email"] = json!(email);
    body
}

async fn database(s: &Service) -> MySqlConnection {
    MySqlConnection::connect(&s.db_url).await.unwrap()
}

#[tokio::test]
async fn a_customer_signs_in_by_link_or_code_and_never_with_a_password() {
    let (s, server, _a, _, _) = account_shop().await;
    let robin = "robin@example.test";

    // Without a session there is no account, and the staff's password is no way in.
    let (status, _) = shop_get(&s, "/api/shop/1/account").await;
    assert_eq!(status, 401);
    let (status, _) = shop_get(&s, "/api/shop/1/account/orders").await;
    assert_eq!(status, 401);
    let (status, v) = public(
        &s,
        Method::POST,
        "/api/shop/1/account/login",
        None,
        json!({"email": "no address"}),
    )
    .await;
    assert_eq!(status, 400, "{v}");

    // The link works once.
    let (_, token, _) = ask_to_sign_in(&s, &server, 1, robin).await;
    let me = complete(&s, 1, "link", json!({"token": token}))
        .await
        .unwrap();
    assert_eq!(me.account().await["email"], robin);
    let again = complete(&s, 1, "link", json!({"token": token})).await;
    assert_eq!(again.err(), Some(StatusCode::BAD_REQUEST));

    // The code works only in the browser that asked, and only a few times.
    let (request, token, code) = ask_to_sign_in(&s, &server, 1, robin).await;
    let wrong = if code == "000000" { "111111" } else { "000000" };
    let other = complete(&s, 1, "code", json!({"request": "x", "code": code})).await;
    assert_eq!(other.err(), Some(StatusCode::BAD_REQUEST));
    let me = complete(&s, 1, "code", json!({"request": request, "code": code}))
        .await
        .unwrap();
    assert_eq!(me.account().await["email"], robin);
    // Both ways of one mail are used up together.
    let used = complete(&s, 1, "link", json!({"token": token})).await;
    assert_eq!(used.err(), Some(StatusCode::BAD_REQUEST));
    let (request, token, code) = ask_to_sign_in(&s, &server, 1, robin).await;
    for _ in 0..5 {
        let guess = complete(&s, 1, "code", json!({"request": request, "code": wrong})).await;
        assert_eq!(guess.err(), Some(StatusCode::BAD_REQUEST));
    }
    let late = complete(&s, 1, "code", json!({"request": request, "code": code})).await;
    assert_eq!(late.err(), Some(StatusCode::BAD_REQUEST));
    drop(token);

    // Nobody can fill someone's inbox.
    let mut refused = false;
    for _ in 0..8 {
        let (status, _) = public(
            &s,
            Method::POST,
            "/api/shop/1/account/login",
            None,
            json!({"email": robin}),
        )
        .await;
        refused |= status == 429;
    }
    assert!(refused);

    // Changing needs the token of the session; signing out ends it.
    let r = Client::new()
        .put(format!("{}/api/shop/1/account", s.base))
        .header("cookie", &me.cookie)
        .json(&json!({"name": "Mallory"}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 403);
    let (status, v) = me
        .call(
            Method::PUT,
            "",
            json!({"name": "Robin Beispiel", "street": "Musterweg 3", "postal_code": "12345",
                   "city": "Beispielstadt", "newsletter": true}),
        )
        .await;
    assert_eq!(status, 200, "{v}");
    let account = me.account().await;
    assert_eq!(account["name"], "Robin Beispiel");
    assert_eq!(account["city"], "Beispielstadt");
    assert_eq!(account["newsletter"], true);
    // Personal data is stored encrypted only.
    let mut db = database(&s).await;
    let stored: Vec<Vec<u8>> =
        sqlx::query_scalar("SELECT email FROM customers UNION ALL SELECT profile FROM customers")
            .fetch_all(&mut db)
            .await
            .unwrap();
    for value in stored {
        let text = String::from_utf8_lossy(&value);
        assert!(
            !text.contains("robin") && !text.contains("Beispiel"),
            "{text}"
        );
    }
    assert_eq!(me.call(Method::POST, "/logout", json!({})).await.0, 200);
    assert_eq!(me.call(Method::GET, "", Value::Null).await.0, 401);
}

#[tokio::test]
async fn guest_orders_appear_only_after_the_address_is_confirmed_and_stay_private() {
    let (s, server, _a, event, ticket) = account_shop().await;
    let (status, placed) = order(&s, ordered_by("Robin@Example.test", event, ticket)).await;
    assert_eq!(status, 201, "{placed}");
    assert_eq!(
        order(&s, ordered_by("kim@example.test", event, ticket))
            .await
            .0,
        201
    );

    // Asking for the mail alone shows nothing.
    let (_, token, _) = ask_to_sign_in(&s, &server, 1, "robin@example.test").await;
    assert_eq!(shop_get(&s, "/api/shop/1/account/orders").await.0, 401);
    let robin = complete(&s, 1, "link", json!({"token": token}))
        .await
        .unwrap();
    let orders = robin.orders().await;
    assert_eq!(orders.len(), 1, "{orders:?}");
    let own = &orders[0];
    assert_eq!(own["status"], "reserved");
    assert_eq!(own["total_cents"], 12900);
    assert_eq!(own["event"]["name"], "Fachtag Herbst 2027");
    // Open payments say how to pay.
    assert_eq!(own["payment"]["iban"], "DE02120300000000202051");
    let (status, pdf) = robin.file(own, "invoice").await;
    assert_eq!(status, 200);
    assert!(pdf.starts_with(b"%PDF"));
    // Cards exist once the order is paid.
    assert_eq!(robin.file(own, "tickets").await.0, 404);
    let mut db = database(&s).await;
    sqlx::query("UPDATE orders SET status = 'paid', paid_at = UTC_TIMESTAMP() WHERE id = ?")
        .bind(own["id"].as_u64().unwrap())
        .execute(&mut db)
        .await
        .unwrap();
    let own = robin.orders().await[0].clone();
    assert_eq!(own["payment"], Value::Null);
    let (status, pdf) = robin.file(&own, "tickets").await;
    assert_eq!(status, 200);
    assert!(pdf.starts_with(b"%PDF"));

    // Someone else's order does not exist: not in the list, not as a file.
    let kim = signed_in_buyer(&s, &server, 1, "kim@example.test").await;
    let others = kim.orders().await;
    assert_eq!(others.len(), 1);
    assert_ne!(others[0]["id"], own["id"]);
    for name in ["invoice", "tickets", "cancellation"] {
        assert_eq!(kim.file(&own, name).await.0, 404, "{name}");
    }
    // A later order made while signed in is in the account, always with the account's address.
    let mut body = ordered_by("someone-else@example.test", event, ticket);
    body["name"] = json!("Kim Muster");
    let (status, v) = kim.order(body).await;
    assert_eq!(status, 201, "{v}");
    assert_eq!(kim.orders().await.len(), 2);
    assert_eq!(robin.orders().await.len(), 1);
    assert_eq!(kim.account().await["name"], "Kim Muster");
}

#[tokio::test]
async fn an_account_belongs_to_one_organizer() {
    let (s, server, a, event, ticket) = account_shop().await;
    let (ok, out) = s.cli(&["organizer", "create", "--name", "Zweiter Veranstalter"]);
    assert!(ok, "{out}");
    assert_eq!(
        order(&s, ordered_by("robin@example.test", event, ticket))
            .await
            .0,
        201
    );
    let (_, token, _) = ask_to_sign_in(&s, &server, 1, "robin@example.test").await;
    // The secret of one organizer's mail opens nothing at another.
    let elsewhere = complete(&s, 2, "link", json!({"token": token})).await;
    assert_eq!(elsewhere.err(), Some(StatusCode::BAD_REQUEST));
    let one = complete(&s, 1, "link", json!({"token": token}))
        .await
        .unwrap();
    // The session of one organizer is none at the other, whatever the cookie is called.
    let value = one.cookie.split_once('=').unwrap().1;
    let forged = Buyer {
        base: s.base.clone(),
        organizer: 2,
        cookie: format!("bestix_customer_2={value}"),
        csrf: one.csrf.clone(),
    };
    assert_eq!(forged.call(Method::GET, "", Value::Null).await.0, 401);
    let two = signed_in_buyer(&s, &server, 2, "robin@example.test").await;
    assert_eq!(two.orders().await.len(), 0);
    let own = one.orders().await[0].clone();
    assert_eq!(two.file(&own, "invoice").await.0, 404);
    // Deleting one leaves the other.
    assert_eq!(
        two.call(Method::DELETE, "", json!({"confirm": true}))
            .await
            .0,
        200
    );
    assert_eq!(one.account().await["email"], "robin@example.test");
    drop(a);
}

#[tokio::test]
async fn a_company_shares_its_orders_and_billing_address() {
    let (s, server, _a, event, ticket) = account_shop().await;
    let boss = signed_in_buyer(&s, &server, 1, "boss@example.test").await;
    let firm = json!({"name": "Beispiel GmbH", "street": "Firmenweg 5", "postal_code": "54321", "city": "Musterdorf"});
    let (status, v) = boss.call(Method::POST, "/companies", firm).await;
    assert_eq!(status, 201, "{v}");
    let company = v["id"].as_u64().unwrap();
    let members = format!("/companies/{company}/members");

    let from = server.count();
    let (status, v) = boss
        .call(Method::POST, &members, json!({"email": "kim@example.test"}))
        .await;
    assert_eq!(status, 200, "{v}");
    server.find(from, "kim@example.test", "Beispiel GmbH").await;

    // The company pays, whatever the form says about the address.
    let mut body = ordered_by("boss@example.test", event, ticket);
    body["company_id"] = json!(company);
    body["name"] = json!("Alex Chef");
    let (status, placed) = boss.order(body).await;
    assert_eq!(status, 201, "{placed}");
    let (_, page) = shop_get(
        &s,
        &format!("/api/shop/orders/{}", placed["token"].as_str().unwrap()),
    )
    .await;
    assert_eq!(page["status"], "reserved", "{page}");
    // A private order of the same person.
    let (status, _) = boss
        .order(ordered_by("boss@example.test", event, ticket))
        .await;
    assert_eq!(status, 201);
    assert_eq!(boss.orders().await.len(), 2);

    // Invited is not yet a member.
    let kim = signed_in_buyer(&s, &server, 1, "kim@example.test").await;
    assert_eq!(kim.orders().await.len(), 0);
    let account = kim.account().await;
    assert_eq!(account["companies"][0]["role"], "invited");
    assert_eq!(account["companies"][0]["members"], json!([]));
    // Declining takes the invitation away; a new one can follow.
    let own = account["companies"][0]["me"].as_u64().unwrap();
    let decline = format!("{members}/{own}");
    assert_eq!(kim.call(Method::DELETE, &decline, json!({})).await.0, 200);
    assert_eq!(kim.account().await["companies"], json!([]));
    let (status, v) = boss
        .call(Method::POST, &members, json!({"email": "kim@example.test"}))
        .await;
    assert_eq!(status, 200, "{v}");
    let mut body = ordered_by("kim@example.test", event, ticket);
    body["company_id"] = json!(company);
    assert_eq!(kim.order(body.clone()).await.0, 404);
    let accept = format!("/companies/{company}/accept");
    assert_eq!(kim.call(Method::POST, &accept, json!({})).await.0, 200);
    let shared = kim.orders().await;
    assert_eq!(shared.len(), 1, "{shared:?}");
    assert_eq!(shared[0]["company"], "Beispiel GmbH");
    let (status, pdf) = kim.file(&shared[0], "invoice").await;
    assert_eq!(status, 200);
    assert!(pdf.starts_with(b"%PDF"));
    assert_eq!(kim.order(body).await.0, 201);
    assert_eq!(boss.orders().await.len(), 3);

    // A member manages nothing; strangers see no company at all.
    let change = json!({"name": "Andere GmbH", "street": "X 1", "postal_code": "1", "city": "Y"});
    let path = format!("/companies/{company}");
    assert_eq!(kim.call(Method::PUT, &path, change.clone()).await.0, 403);
    assert_eq!(
        kim.call(Method::POST, &members, json!({"email": "eve@example.test"}))
            .await
            .0,
        403
    );
    let eve = signed_in_buyer(&s, &server, 1, "eve@example.test").await;
    assert_eq!(eve.account().await["companies"], json!([]));
    assert_eq!(eve.call(Method::PUT, &path, change).await.0, 404);
    assert_eq!(eve.call(Method::POST, &accept, json!({})).await.0, 404);
    assert_eq!(eve.file(&shared[0], "invoice").await.0, 404);

    // The only administrator cannot walk away from the others; removed members lose sight.
    let list = boss.account().await["companies"][0]["members"].clone();
    let id_of = |email: &str| {
        list.as_array()
            .unwrap()
            .iter()
            .find(|m| m["email"] == email)
            .unwrap()["id"]
            .as_u64()
            .unwrap()
    };
    let myself = format!("{members}/{}", id_of("boss@example.test"));
    assert_eq!(boss.call(Method::DELETE, &myself, json!({})).await.0, 400);
    let other = format!("{members}/{}", id_of("kim@example.test"));
    assert_eq!(boss.call(Method::DELETE, &other, json!({})).await.0, 200);
    assert_eq!(kim.orders().await.len(), 0);
    assert_eq!(boss.orders().await.len(), 3);
}

#[tokio::test]
async fn customer_groups_have_their_own_prices_computed_by_the_service() {
    let (s, server, a, event, ticket) = account_shop().await;
    let (status, v) = a
        .call(
            Method::POST,
            "/api/organizers/1/customer-groups",
            json!({"name": "Mitglieder"}),
        )
        .await;
    assert_eq!(status, 201, "{v}");
    let group = v["id"].as_u64().unwrap();
    let price = format!("/api/customer-groups/{group}/prices/{ticket}");
    let (status, v) = a
        .call(Method::PUT, &price, json!({"price_cents": 9900}))
        .await;
    assert_eq!(status, 200, "{v}");
    let (status, v) = a
        .call(
            Method::POST,
            "/api/organizers/1/customers",
            json!({"email": "robin@example.test", "group_id": group}),
        )
        .await;
    assert_eq!(status, 200, "{v}");
    let (status, list) = a.get("/api/organizers/1/customer-groups").await;
    assert_eq!(status, 200, "{list}");
    assert_eq!(
        list["groups"][0]["members"][0]["email"],
        "robin@example.test"
    );
    assert_eq!(list["groups"][0]["prices"][0]["price_cents"], 9900);

    // Typing a member's address as a guest buys nothing cheaper, and what the browser says about prices is ignored.
    let mut body = ordered_by("robin@example.test", event, ticket);
    body["price_cents"] = json!(1);
    body["items"][0]["price_cents"] = json!(1);
    let (status, placed) = order(&s, body).await;
    assert_eq!(status, 201, "{placed}");
    let (_, page) = shop_get(
        &s,
        &format!("/api/shop/orders/{}", placed["token"].as_str().unwrap()),
    )
    .await;
    assert_eq!(page["total_cents"], 12900);
    let (_, shown) = shop_get(&s, &format!("/api/shop/events/{event}")).await;
    assert_eq!(shown["ticket_types"][0]["price_cents"], 12900);

    // Signed in, the group's price is shown and charged.
    let robin = signed_in_buyer(&s, &server, 1, "robin@example.test").await;
    let r = robin
        .raw(
            Method::GET,
            &format!("/api/shop/events/{event}"),
            Value::Null,
        )
        .await;
    let shown: Value = r.json().await.unwrap();
    assert_eq!(shown["ticket_types"][0]["price_cents"], 9900);
    assert_eq!(shown["ticket_types"][0]["regular_cents"], 12900);
    let (status, placed) = robin
        .order(ordered_by("robin@example.test", event, ticket))
        .await;
    assert_eq!(status, 201, "{placed}");
    let orders = robin.orders().await;
    assert_eq!(orders.last().map(|_| ()), Some(()));
    let totals: Vec<u64> = orders
        .iter()
        .map(|o| o["total_cents"].as_u64().unwrap())
        .collect();
    assert!(totals.contains(&9900), "{totals:?}");
    // Who expects to be signed in and is not, does not pay more than shown: nothing is ordered.
    let mut body = ordered_by("robin@example.test", event, ticket);
    body["signed_in"] = json!(true);
    assert_eq!(order(&s, body).await.0, 401);

    // Saving a draft again keeps the group prices of ticket types that keep their name.
    let draft = json!({
        "organizer_id": 1, "name": "Entwurf", "starts_at": "2027-10-01T10:00", "location": "Halle",
        "ticket_types": [{"name": "Teilnahmekarte", "price_cents": 5000}],
    });
    let (status, v) = a.call(Method::POST, "/api/events", draft.clone()).await;
    assert_eq!(status, 201, "{v}");
    let other = v["id"].as_u64().unwrap();
    let (_, read) = a.get(&format!("/api/events/{other}")).await;
    let other_ticket = read["ticket_types"][0]["id"].as_u64().unwrap();
    let path = format!("/api/customer-groups/{group}/prices/{other_ticket}");
    assert_eq!(
        a.call(Method::PUT, &path, json!({"price_cents": 4000}))
            .await
            .0,
        200
    );
    assert_eq!(
        a.call(Method::PUT, &format!("/api/events/{other}"), draft)
            .await
            .0,
        200
    );
    let (_, list) = a.get("/api/organizers/1/customer-groups").await;
    assert_eq!(
        list["groups"][0]["prices"].as_array().unwrap().len(),
        2,
        "{list}"
    );

    // Only with the right, and only within the own organizer.
    let reader = group_id(&a, 1, "Nur Lesen").await;
    let sam = invited(&s, &a, "sam@example.test", &[reader]).await;
    assert_eq!(sam.get("/api/organizers/1/customer-groups").await.0, 403);
    assert_eq!(
        sam.call(Method::PUT, &price, json!({"price_cents": 1}))
            .await
            .0,
        403
    );
    let (ok, out) = s.cli(&["organizer", "create", "--name", "Zweiter Veranstalter"]);
    assert!(ok, "{out}");
    let (_, v) = a
        .call(
            Method::POST,
            "/api/organizers/2/customer-groups",
            json!({"name": "Fremde"}),
        )
        .await;
    let foreign = v["id"].as_u64().unwrap();
    let path = format!("/api/customer-groups/{foreign}/prices/{ticket}");
    assert_eq!(
        a.call(Method::PUT, &path, json!({"price_cents": 1}))
            .await
            .0,
        404
    );
    let (status, _) = a
        .call(
            Method::POST,
            "/api/organizers/1/customers",
            json!({"email": "robin@example.test", "group_id": foreign}),
        )
        .await;
    assert_eq!(status, 404);

    // The same through the assistant.
    let (status, created) = a
        .call(
            Method::POST,
            "/api/tokens",
            json!({"name": "Laptop", "password": PASSWORD}),
        )
        .await;
    assert_eq!(status, 201);
    let token = created["token"].as_str().unwrap();
    let (ok, out) = s
        .tool(
            token,
            "customer_group_save",
            json!({"organizer_id": 1, "name": "Presse"}),
        )
        .await;
    assert!(ok, "{out}");
    let press = serde_json::from_str::<Value>(&out).unwrap()["id"]
        .as_u64()
        .unwrap();
    let (ok, out) = s
        .tool(
            token,
            "customer_group_price_set",
            json!({"id": press, "ticket_type_id": ticket, "price_cents": 0}),
        )
        .await;
    assert!(ok, "{out}");
    let (ok, out) = s
        .tool(
            token,
            "customer_group_assign",
            json!({"organizer_id": 1, "email": "robin@example.test", "group_id": press}),
        )
        .await;
    assert!(ok, "{out}");
    let (ok, out) = s
        .tool(token, "customer_groups_list", json!({"organizer_id": 1}))
        .await;
    assert!(
        ok && out.contains("Presse") && out.contains("robin@example.test"),
        "{out}"
    );
    // Free for this group: paid at once, without an invoice.
    let (status, placed) = robin
        .order(ordered_by("robin@example.test", event, ticket))
        .await;
    assert_eq!(status, 201, "{placed}");
    let (_, page) = shop_get(
        &s,
        &format!("/api/shop/orders/{}", placed["token"].as_str().unwrap()),
    )
    .await;
    assert_eq!(
        (page["total_cents"].as_u64(), page["status"].as_str()),
        (Some(0), Some("paid"))
    );
    let (ok, out) = s
        .tool(
            token,
            "customer_group_delete",
            json!({"id": press, "confirm": true}),
        )
        .await;
    assert!(ok, "{out}");
    let r = robin
        .raw(
            Method::GET,
            &format!("/api/shop/events/{event}"),
            Value::Null,
        )
        .await;
    let shown: Value = r.json().await.unwrap();
    assert_eq!(shown["ticket_types"][0]["price_cents"], 12900);
}

#[tokio::test]
async fn deleting_the_account_keeps_the_invoices() {
    let (s, server, _a, event, ticket) = account_shop().await;
    let robin = signed_in_buyer(&s, &server, 1, "robin@example.test").await;
    let mut body = ordered_by("robin@example.test", event, ticket);
    body["newsletter"] = json!(true);
    let (status, placed) = robin.order(body).await;
    assert_eq!(status, 201, "{placed}");
    let firm = json!({"name": "Beispiel GmbH", "street": "Firmenweg 5", "postal_code": "54321", "city": "Musterdorf"});
    let (status, v) = robin.call(Method::POST, "/companies", firm).await;
    assert_eq!(status, 201, "{v}");
    let members = format!("/companies/{}/members", v["id"].as_u64().unwrap());
    let invite = json!({"email": "never-signed-in@example.test"});
    assert_eq!(robin.call(Method::POST, &members, invite).await.0, 200);
    let mut db = database(&s).await;
    let count = async |db: &mut MySqlConnection, sql: &'static str| -> i64 {
        sqlx::query_scalar(sql).fetch_one(db).await.unwrap()
    };
    let invoices = count(&mut db, "SELECT COUNT(*) FROM invoices").await;
    assert_eq!(invoices, 1);

    assert_eq!(robin.call(Method::DELETE, "", json!({})).await.0, 400);
    assert_eq!(
        robin
            .call(Method::DELETE, "", json!({"confirm": true}))
            .await
            .0,
        200
    );
    assert_eq!(robin.call(Method::GET, "", Value::Null).await.0, 401);
    for sql in [
        "SELECT COUNT(*) FROM customers",
        "SELECT COUNT(*) FROM customer_sessions",
        "SELECT COUNT(*) FROM customer_passkeys",
        "SELECT COUNT(*) FROM companies",
        "SELECT COUNT(*) FROM orders WHERE newsletter",
    ] {
        assert_eq!(count(&mut db, sql).await, 0, "{sql}");
    }
    assert_eq!(
        count(&mut db, "SELECT COUNT(*) FROM invoices").await,
        invoices
    );
    // The order link keeps working, invoice included.
    let token = placed["token"].as_str().unwrap();
    let r = reqwest::get(format!("{}/api/shop/orders/{token}/invoice", s.base))
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
}

#[tokio::test]
async fn the_account_hands_out_the_invoice_in_the_design_it_was_written_with() {
    let (s, server, a, event, ticket) = account_shop().await;
    let (_, v) = a.upload_font("Hausschrift", OWN_FONT).await;
    let path = format!("{DOCUMENTS}/invoice");
    let (code, v) = a
        .call(Method::PUT, &path, design(json!({"font_id": v["id"]})))
        .await;
    assert_eq!(code, 200, "{v}");
    let (status, placed) = order(&s, ordered_by("robin@example.test", event, ticket)).await;
    assert_eq!(status, 201, "{placed}");
    let token = placed["token"].as_str().unwrap();
    let from_link = reqwest::get(format!("{}/api/shop/orders/{token}/invoice", s.base))
        .await
        .unwrap()
        .bytes()
        .await
        .unwrap();

    let robin = signed_in_buyer(&s, &server, 1, "robin@example.test").await;
    let orders = robin.orders().await;
    let (status, from_account) = robin.file(&orders[0], "invoice").await;
    assert_eq!(status, 200);
    assert_eq!(pdf_facts(&from_account), pdf_facts(&from_link));
}

#[tokio::test]
async fn cards_are_in_the_account_once_the_payment_is_recorded() {
    let (s, server, a, event, ticket) = account_shop().await;
    let (status, placed) = order(&s, ordered_by("robin@example.test", event, ticket)).await;
    assert_eq!(status, 201, "{placed}");
    let robin = signed_in_buyer(&s, &server, 1, "robin@example.test").await;
    let open = robin.orders().await.remove(0);
    assert_ne!(robin.file(&open, "tickets").await.0, 200);

    let id = open["id"].as_u64().unwrap();
    let (status, v) = act(&a, id, "paid").await;
    assert_eq!(status, 200, "{v}");

    let paid = robin.orders().await.remove(0);
    assert_eq!(paid["status"], "paid");
    let (status, cards) = robin.file(&paid, "tickets").await;
    assert_eq!(status, 200);
    assert!(cards.starts_with(b"%PDF"));
}

#[tokio::test]
async fn a_passkey_signs_a_customer_in_at_this_organizer_only() {
    let (s, server, a, _, _) = account_shop().await;
    let (ok, out) = s.cli(&["organizer", "create", "--name", "Zweiter Veranstalter"]);
    assert!(ok, "{out}");
    let robin = signed_in_buyer(&s, &server, 1, "robin@example.test").await;
    let mut key = Authenticator::new(9);
    let (status, challenge) = robin
        .call(Method::POST, "/passkeys/challenge", json!({}))
        .await;
    assert_eq!(status, 200, "{challenge}");
    let (status, v) = robin
        .call(Method::POST, "/passkeys", key.register(&challenge, &s.base))
        .await;
    assert_eq!(status, 201, "{v}");
    assert_eq!(robin.account().await["passkeys"][0]["name"], "Laptop");

    let ask = async |organizer: u64| -> Value {
        let path = format!("/api/shop/{organizer}/account/login/passkey/challenge");
        post(&s.base, &path, &json!({})).await.json().await.unwrap()
    };
    let challenge = ask(2).await;
    let elsewhere = complete(&s, 2, "passkey", key.assert(&challenge, &s.base, VERIFIED)).await;
    assert_eq!(elsewhere.err(), Some(StatusCode::UNAUTHORIZED));
    // A customer's passkey opens no administration.
    let challenge = passkey_challenge(&s.base).await;
    let staff = post(
        &s.base,
        "/api/login/passkey",
        &key.assert(&challenge, &s.base, VERIFIED),
    )
    .await;
    assert_eq!(staff.status(), 401);
    let challenge = ask(1).await;
    let me = complete(&s, 1, "passkey", key.assert(&challenge, &s.base, VERIFIED))
        .await
        .unwrap();
    assert_eq!(me.account().await["email"], "robin@example.test");

    // Adding one needs a fresh sign-in.
    let mut db = database(&s).await;
    sqlx::query("UPDATE customer_sessions SET signed_in_at = UTC_TIMESTAMP() - INTERVAL 1 HOUR")
        .execute(&mut db)
        .await
        .unwrap();
    assert_eq!(
        me.call(Method::POST, "/passkeys/challenge", json!({}))
            .await
            .0,
        403
    );
    let id = me.account().await["passkeys"][0]["id"].as_u64().unwrap();
    assert_eq!(
        me.call(Method::DELETE, &format!("/passkeys/{id}"), json!({}))
            .await
            .0,
        200
    );
    assert_eq!(me.account().await["passkeys"], json!([]));
    drop(a);
}

#[tokio::test]
async fn the_account_shows_and_withdraws_the_consent_given_while_ordering() {
    let (s, server, _a, event, ticket) = account_shop().await;
    let mut body = ordered_by("robin@example.test", event, ticket);
    body["newsletter"] = json!(true);
    let (status, placed) = order(&s, body).await;
    assert_eq!(status, 201, "{placed}");
    // The consent of the guest order is the one the account shows.
    let robin = signed_in_buyer(&s, &server, 1, "robin@example.test").await;
    assert_eq!(robin.account().await["newsletter"], true);
    // Switching it off withdraws it everywhere.
    let own =
        json!({"name": "Robin", "street": "", "postal_code": "", "city": "", "newsletter": false});
    let (status, v) = robin.call(Method::PUT, "", own).await;
    assert_eq!(status, 200, "{v}");
    assert_eq!(robin.account().await["newsletter"], false);
    let mut db = database(&s).await;
    let consents: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM orders WHERE newsletter")
        .fetch_one(&mut db)
        .await
        .unwrap();
    assert_eq!(consents, 0);
}

// ---- Documents: one designer for invoice, ticket and certificate ----

const DOCUMENTS: &str = "/api/organizers/1/documents";
/// A second font file at hand, standing for one an organizer brings along.
const OWN_FONT: &[u8] = include_bytes!("../src/fonts/LiberationSans-Bold.ttf");

fn design(changes: Value) -> Value {
    let mut base = json!({"format": "a4", "font_id": 0, "color": "#1f6f50", "title": "",
        "text": "", "footer": "", "payment_code": false});
    for (name, value) in changes.as_object().unwrap() {
        base[name] = value.clone();
    }
    base
}

fn base64(bytes: &[u8]) -> String {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

// ---- Payments and invoices ----------------------------------------------------------------------------------

/// A published event, the seller's data and one open order per (name, address, quantity) at 129 € a ticket.
/// Returns (order id, order page token, invoice number).
async fn open_orders(
    s: &Service,
    a: &Session,
    buyers: &[(&str, &str, u32)],
) -> Vec<(u64, String, String)> {
    let (status, v) = a.save_shop(organizer_data()).await;
    assert_eq!(status, 200, "{v}");
    let (event, ticket) = on_sale(a, "Fachtag Herbst 2027", 12900, 50, 4).await;
    let mut out = Vec::new();
    for (name, email, quantity) in buyers {
        let mut body = buyer(event, ticket, *quantity);
        body["name"] = json!(name);
        body["email"] = json!(email);
        body["street"] = json!("Musterstraße 4");
        body["postal_code"] = json!("12345");
        body["city"] = json!("Beispielstadt");
        let (status, v) = order(s, body).await;
        assert_eq!(status, 201, "{v}");
        let token = v["token"].as_str().unwrap().to_string();
        let (_, page) = shop_get(s, &format!("/api/shop/orders/{token}")).await;
        let number = page["payment"]["reference"].as_str().unwrap().to_string();
        let (_, overview) = a.get("/api/payments?organizer=1").await;
        let id = overview["open"]
            .as_array()
            .unwrap_or_else(|| panic!("{overview}"))
            .iter()
            .find(|o| o["number"] == number.as_str())
            .unwrap()["order_id"]
            .as_u64()
            .unwrap();
        out.push((id, token, number));
    }
    out
}

async fn overview(a: &Session) -> Value {
    let (status, v) = a.get("/api/payments?organizer=1").await;
    assert_eq!(status, 200, "{v}");
    v
}

fn numbers_of(list: &Value) -> Vec<&str> {
    list.as_array()
        .unwrap()
        .iter()
        .map(|o| o["number"].as_str().unwrap())
        .collect()
}

async fn act(a: &Session, order: u64, action: &str) -> (StatusCode, Value) {
    a.call(
        Method::POST,
        &format!("/api/orders/{order}/{action}"),
        json!({}),
    )
    .await
}

async fn upload(a: &Session, text: &[u8]) -> (StatusCode, Value) {
    a.call(
        Method::POST,
        "/api/statements",
        json!({"organizer_id": 1, "content_base64": b64_standard(text)}),
    )
    .await
}

fn b64_standard(bytes: &[u8]) -> String {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

/// Page size in points and the names of the embedded fonts.
fn pdf_facts(bytes: &[u8]) -> ((f32, f32), Vec<String>) {
    let doc = lopdf::Document::load_mem(bytes).expect("a PDF");
    let page = *doc.get_pages().values().next().unwrap();
    let media = doc.get_dictionary(page).unwrap().get(b"MediaBox").unwrap();
    let media: Vec<f32> = media
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_float().unwrap())
        .collect();
    let mut fonts: Vec<String> = doc
        .objects
        .values()
        .filter_map(|o| o.as_dict().ok()?.get(b"BaseFont").ok()?.as_name().ok())
        .map(|n| {
            String::from_utf8_lossy(n)
                .split('+')
                .next_back()
                .unwrap()
                .to_string()
        })
        .collect();
    fonts.sort();
    fonts.dedup();
    ((media[2], media[3]), fonts)
}

impl Session {
    async fn download(&self, path: &str, body: &Value) -> Vec<u8> {
        let r = Client::new()
            .post(format!("{}{path}", self.base))
            .header("cookie", &self.cookie)
            .header("x-csrf-token", &self.csrf)
            .json(body)
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 200);
        assert_eq!(r.headers()["content-type"], "application/pdf");
        r.bytes().await.unwrap().to_vec()
    }

    async fn upload_font(&self, name: &str, data: &[u8]) -> (StatusCode, Value) {
        let body = json!({"name": name, "data": base64(data)});
        self.call(Method::POST, "/api/organizers/1/fonts", body)
            .await
    }

    /// The words of a preview, in one string.
    async fn preview(&self, kind: &str, body: Value) -> (String, Value) {
        let path = format!("{DOCUMENTS}/{kind}/preview");
        let (code, v) = self.call(Method::POST, &path, body).await;
        assert_eq!(code, 200, "{v}");
        let words: Vec<&str> = v["pages"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|p| p["items"].as_array().unwrap())
            .filter_map(|i| i["value"].as_str())
            .collect();
        (words.join(" "), v)
    }
}

#[tokio::test]
async fn invoice_ticket_and_certificate_are_designed_in_web_and_assistant() {
    let s = start().await;
    let a = s.admin().await;
    let (code, v) = a.get(DOCUMENTS).await;
    assert_eq!(code, 200, "{v}");
    for kind in ["invoice", "ticket", "certificate"] {
        assert!(v["designs"][kind]["color"].is_string(), "{kind}: {v}");
    }
    assert_eq!(v["designs"]["ticket"]["format"], "a4_fold");
    assert_eq!(v["designs"]["invoice"]["payment_code"], true);
    assert_eq!(v["fonts"], json!([]));

    let ticket = design(json!({"format": "a6", "title": "Einlasskarte",
        "text": "Bitte zeigen Sie die Karte am Eingang, {name}."}));
    let path = format!("{DOCUMENTS}/ticket");
    let (code, v) = a.call(Method::PUT, &path, ticket).await;
    assert_eq!(code, 200, "{v}");
    let (_, v) = a.get(DOCUMENTS).await;
    assert_eq!(v["designs"]["ticket"]["title"], "Einlasskarte");

    // Mistakes are named at their field and change nothing.
    for (changes, field, word) in [
        (json!({"format": "a3"}), "format", "Format"),
        (json!({"format": "a6", "color": "green"}), "color", "Farbe"),
        (json!({"format": "a6", "color": "#ffffee"}), "color", "hell"),
        (
            json!({"format": "a6", "text": "Hallo {vorname}"}),
            "text",
            "{vorname}",
        ),
        (json!({"format": "a6", "font_id": 99}), "font_id", "Schrift"),
        (
            json!({"format": "a6", "text": "x ".repeat(400)}),
            "text",
            "600",
        ),
        (
            json!({"format": "a6", "text": "Zeile\n".repeat(40)}),
            "text",
            "passt",
        ),
    ] {
        let (code, v) = a.call(Method::PUT, &path, design(changes)).await;
        assert_eq!(code, 400, "{v}");
        assert_eq!(v["field"], field, "{v}");
        assert!(v["error"].as_str().unwrap().contains(word), "{v}");
    }

    // An invoice knows no place to fill in.
    let invoice = format!("{DOCUMENTS}/invoice");
    let (code, v) = a
        .call(
            Method::PUT,
            &invoice,
            design(json!({"text": "Bis bald in {ort}"})),
        )
        .await;
    assert_eq!(
        (code, v["field"].as_str()),
        (StatusCode::BAD_REQUEST, Some("text")),
        "{v}"
    );

    // The preview fills in the placeholders; the PDF has the chosen size.
    let (words, v) = a
        .preview(
            "ticket",
            design(json!({"format": "a6",
        "text": "Gültig für {name} bei {veranstaltung}."})),
        )
        .await;
    assert!(words.contains("Gültig für Robin Muster"), "{words}");
    assert!(words.contains("Muster"), "{words}");
    assert!(v["pages"][0]["width"].as_f64().unwrap() < 300.0, "{v}");
    let small = a
        .download(
            &format!("{DOCUMENTS}/ticket/pdf"),
            &design(json!({"format": "a6"})),
        )
        .await;
    let ((w, h), _) = pdf_facts(&small);
    assert!(
        (w - 298.0).abs() < 2.0 && (h - 420.0).abs() < 2.0,
        "A6: {w} x {h}"
    );
    let folded = a
        .download(
            &format!("{DOCUMENTS}/ticket/pdf"),
            &design(json!({"format": "a4_fold"})),
        )
        .await;
    let ((w, h), _) = pdf_facts(&folded);
    assert!(
        (w - 595.0).abs() < 2.0 && (h - 842.0).abs() < 2.0,
        "A4: {w} x {h}"
    );

    // With an event of the organizer the preview shows that one.
    on_sale(&a, "Fachtag Herbst 2027", 0, 5, 4).await;
    let standard = a.get(DOCUMENTS).await.1["designs"]["certificate"].clone();
    let (words, _) = a.preview("certificate", standard).await;
    assert!(words.contains("Teilnahmebescheinigung"), "{words}");
    assert!(words.contains("Fachtag Herbst 2027"), "{words}");
    assert!(
        words.contains("18.09.2027") && !words.contains('{'),
        "{words}"
    );
    let (words, _) = a
        .preview(
            "invoice",
            design(json!({"text": "Danke für Ihre Bestellung.",
        "payment_code": true})),
        )
        .await;
    assert!(words.contains("Danke für Ihre Bestellung."), "{words}");
    assert!(words.contains("Rechnung"), "{words}");

    // The assistant follows the same rules.
    let (_, t) = a
        .call(
            Method::POST,
            "/api/tokens",
            json!({"name": "laptop", "password": PASSWORD}),
        )
        .await;
    let token = t["token"].as_str().unwrap().to_string();
    let (ok, out) = s
        .tool(
            &token,
            "document_save",
            json!({"organizer_id": 1, "kind": "certificate",
        "footer": "Kim Muster, Leitung"}),
        )
        .await;
    assert!(ok, "{out}");
    let (ok, out) = s
        .tool(&token, "documents_read", json!({"organizer_id": 1}))
        .await;
    assert!(ok, "{out}");
    let read: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(
        read["designs"]["certificate"]["footer"],
        "Kim Muster, Leitung"
    );
    assert_eq!(read["designs"]["ticket"]["title"], "Einlasskarte");
    let (ok, out) = s
        .tool(
            &token,
            "document_preview",
            json!({"organizer_id": 1, "kind": "certificate"}),
        )
        .await;
    assert!(ok && out.contains("Kim Muster, Leitung"), "{out}");
    let (ok, out) = s
        .tool(
            &token,
            "document_save",
            json!({"organizer_id": 1, "kind": "ticket", "color": "red"}),
        )
        .await;
    assert!(!ok && out.contains("Farbe"), "{out}");
}

#[tokio::test]
async fn own_fonts_are_checked_used_and_protected() {
    let s = start().await;
    let a = s.admin().await;
    for (data, word) in [
        (b"not a font at all".as_slice(), "TTF"),
        (b"wOF2 packed for the web".as_slice(), "TTF"),
        (&OWN_FONT[..2000], "lesen"),
    ] {
        let (code, v) = a.upload_font("Kaputt", data).await;
        assert_eq!(code, 400, "{v}");
        assert!(v["error"].as_str().unwrap().contains(word), "{v}");
    }
    let (code, v) = a.upload_font("Hausschrift", OWN_FONT).await;
    assert_eq!(code, 201, "{v}");
    let font = v["id"].as_u64().unwrap();
    let (_, v) = a.get(DOCUMENTS).await;
    assert_eq!(v["fonts"], json!([{"id": font, "name": "Hausschrift"}]));

    let own = design(json!({"format": "a6", "font_id": font}));
    let pdf = a.download(&format!("{DOCUMENTS}/ticket/pdf"), &own).await;
    assert_eq!(pdf_facts(&pdf).1, ["LiberationSans-Bold"]);
    let (code, v) = a
        .call(Method::PUT, &format!("{DOCUMENTS}/ticket"), own)
        .await;
    assert_eq!(code, 200, "{v}");

    // A font in use stays; the message says where.
    let path = format!("/api/organizers/1/fonts/{font}");
    let (code, v) = a.call(Method::DELETE, &path, json!({})).await;
    assert_eq!(code, 400, "{v}");
    assert!(v["error"].as_str().unwrap().contains("Karte"), "{v}");
    let (code, _) = a
        .call(
            Method::PUT,
            &format!("{DOCUMENTS}/ticket"),
            design(json!({"format": "a6"})),
        )
        .await;
    assert_eq!(code, 200);
    let (code, v) = a.call(Method::DELETE, &path, json!({})).await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(a.get(DOCUMENTS).await.1["fonts"], json!([]));

    // The assistant adds and removes fonts the same way.
    let (_, t) = a
        .call(
            Method::POST,
            "/api/tokens",
            json!({"name": "laptop", "password": PASSWORD}),
        )
        .await;
    let token = t["token"].as_str().unwrap().to_string();
    let (ok, out) = s
        .tool(
            &token,
            "font_add",
            json!({"organizer_id": 1, "name": "Per Assistent", "data": base64(OWN_FONT)}),
        )
        .await;
    assert!(ok, "{out}");
    let id = serde_json::from_str::<Value>(&out).unwrap()["id"].clone();
    let (ok, out) = s
        .tool(
            &token,
            "font_remove",
            json!({"organizer_id": 1, "id": id, "confirm": false}),
        )
        .await;
    assert!(!ok, "{out}");
    let (ok, out) = s
        .tool(
            &token,
            "font_remove",
            json!({"organizer_id": 1, "id": id, "confirm": true}),
        )
        .await;
    assert!(ok, "{out}");
}

#[tokio::test]
async fn an_issued_invoice_keeps_the_design_it_was_written_with() {
    let s = start().await;
    let a = s.admin().await;
    assert_eq!(a.save_shop(organizer_data()).await.0, 200);
    let (event, ticket) = on_sale(&a, "Fachtag Herbst 2027", 12900, 5, 4).await;
    let (_, v) = a.upload_font("Hausschrift", OWN_FONT).await;
    let font = v["id"].as_u64().unwrap();
    let path = format!("{DOCUMENTS}/invoice");
    let (code, v) = a
        .call(
            Method::PUT,
            &path,
            design(json!({"font_id": font, "payment_code": true})),
        )
        .await;
    assert_eq!(code, 200, "{v}");

    let (code, v) = order(&s, buyer(event, ticket, 1)).await;
    assert_eq!(code, 201, "{v}");
    let url = format!(
        "{}/api/shop/orders/{}/invoice",
        s.base,
        v["token"].as_str().unwrap()
    );
    let fetch = || async {
        reqwest::get(&url)
            .await
            .unwrap()
            .bytes()
            .await
            .unwrap()
            .to_vec()
    };
    assert_eq!(pdf_facts(&fetch().await).1, ["LiberationSans-Bold"]);

    // Later changes are for later invoices, also when the font is taken off the list.
    let (code, _) = a.call(Method::PUT, &path, design(json!({}))).await;
    assert_eq!(code, 200);
    let (code, v) = a
        .call(
            Method::DELETE,
            &format!("/api/organizers/1/fonts/{font}"),
            json!({}),
        )
        .await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(pdf_facts(&fetch().await).1, ["LiberationSans-Bold"]);
}

#[tokio::test]
async fn designing_documents_is_a_right_of_its_own_per_organizer() {
    let s = start().await;
    let a = s.admin().await;
    let (ok, out) = s.cli(&["organizer", "create", "--name", "Zweiter Veranstalter"]);
    assert!(ok, "{out}");
    for organizer in [1, 2] {
        group_id(&a, organizer, "Gestaltung").await;
    }
    let designer = invited(
        &s,
        &a,
        "design@example.test",
        &[group_id(&a, 1, "Gestaltung").await],
    )
    .await;
    assert_eq!(designer.get(DOCUMENTS).await.0, 200);
    let (code, v) = designer
        .call(
            Method::PUT,
            &format!("{DOCUMENTS}/certificate"),
            design(json!({})),
        )
        .await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(designer.get("/api/organizers/2/documents").await.0, 403);

    let reader = invited(
        &s,
        &a,
        "read@example.test",
        &[group_id(&a, 1, "Nur Lesen").await],
    )
    .await;
    assert_eq!(reader.get(DOCUMENTS).await.0, 403);
    assert_eq!(
        reader
            .call(
                Method::PUT,
                &format!("{DOCUMENTS}/certificate"),
                design(json!({}))
            )
            .await
            .0,
        403
    );
    assert_eq!(reader.upload_font("Nein", OWN_FONT).await.0, 403);
    let (_, t) = reader
        .call(
            Method::POST,
            "/api/tokens",
            json!({"name": "laptop", "password": PASSWORD}),
        )
        .await;
    let (ok, out) = s
        .tool(
            t["token"].as_str().unwrap(),
            "documents_read",
            json!({"organizer_id": 1}),
        )
        .await;
    assert!(!ok, "{out}");
}

/// A bank's CSV export: (amount, payer, purpose) per line.
fn csv(lines: &[(&str, &str, &str)]) -> Vec<u8> {
    let mut out = String::from(
        "\"Buchungstag\";\"Name Zahlungsbeteiligter\";\"Verwendungszweck\";\"Betrag\";\"Waehrung\"\n",
    );
    for (amount, payer, purpose) in lines {
        out.push_str(&format!(
            "\"22.12.2026\";\"{payer}\";\"{purpose}\";\"{amount}\";\"EUR\"\n"
        ));
    }
    out.into_bytes()
}

fn camt(amount: &str, payer: &str, purpose: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<Document xmlns="urn:iso:std:iso:20022:tech:xsd:camt.053.001.08"><BkToCstmrStmt><Stmt>
<Ntry><Amt Ccy="EUR">{amount}</Amt><CdtDbtInd>CRDT</CdtDbtInd><Sts><Cd>BOOK</Cd></Sts>
<BookgDt><Dt>2026-12-23</Dt></BookgDt><AcctSvcrRef>REF-1</AcctSvcrRef>
<NtryDtls><TxDtls><RltdPties><Dbtr><Pty><Nm>{payer}</Nm></Pty></Dbtr></RltdPties>
<RmtInf><Ustrd>{purpose}</Ustrd></RmtInf></TxDtls></NtryDtls></Ntry>
<Ntry><Amt Ccy="EUR">40.00</Amt><CdtDbtInd>DBIT</CdtDbtInd><Sts><Cd>BOOK</Cd></Sts>
<BookgDt><Dt>2026-12-23</Dt></BookgDt></Ntry>
</Stmt></BkToCstmrStmt></Document>"#
    )
}

#[tokio::test]
async fn a_payment_recorded_by_hand_can_be_taken_back() {
    let s = start().await;
    let a = s.admin().await;
    let orders = open_orders(&s, &a, &[("Robin Beispiel", "robin@example.test", 2)]).await;
    let (id, token, number) = &orders[0];
    let v = overview(&a).await;
    assert_eq!(v["open"][0]["name"], "Robin Beispiel");
    assert_eq!(v["open"][0]["total_cents"], 25800);
    assert_eq!(v["open"][0]["event"], "Fachtag Herbst 2027");
    assert_eq!(v["can_manage"], true);

    let (status, v) = act(&a, *id, "paid").await;
    assert_eq!(status, 200, "{v}");
    let v = overview(&a).await;
    assert_eq!(v["open"], json!([]));
    assert_eq!(numbers_of(&v["paid"]), [number.as_str()]);
    let page = format!("/api/shop/orders/{token}");
    assert_eq!(shop_get(&s, &page).await.1["status"], "paid");
    assert_eq!(act(&a, *id, "paid").await.0, 400);

    // A reservation that ran out while the order counted as paid gets a few days again.
    let mut c = MySqlConnection::connect(&s.db_url).await.unwrap();
    sqlx::query("UPDATE orders SET reserved_until = UTC_TIMESTAMP() - INTERVAL 1 DAY")
        .execute(&mut c)
        .await
        .unwrap();
    let (status, v) = act(&a, *id, "unpaid").await;
    assert_eq!(status, 200, "{v}");
    let v = overview(&a).await;
    assert_eq!(v["paid"], json!([]));
    assert_eq!(numbers_of(&v["open"]), [number.as_str()]);
    assert_eq!(shop_get(&s, &page).await.1["status"], "reserved");
    let fresh: bool =
        sqlx::query_scalar("SELECT reserved_until > UTC_TIMESTAMP() + INTERVAL 2 DAY FROM orders")
            .fetch_one(&mut c)
            .await
            .unwrap();
    assert!(fresh);
    let net: i64 = sqlx::query_scalar("SELECT CAST(SUM(amount_cents) AS SIGNED) FROM payments")
        .fetch_one(&mut c)
        .await
        .unwrap();
    assert_eq!(net, 0, "the history keeps both, the sum is nothing");
    assert_eq!(act(&a, *id, "unpaid").await.0, 400);
}

#[tokio::test]
async fn a_bank_statement_ticks_off_what_fits_and_lists_the_rest() {
    let s = start().await;
    let a = s.admin().await;
    let orders = open_orders(
        &s,
        &a,
        &[
            ("Robin Beispiel", "robin@example.test", 2),
            ("Kim Muster", "kim@example.test", 1),
            ("Sam Probe", "sam@example.test", 3),
        ],
    )
    .await;
    let [robin, kim, sam] = [&orders[0], &orders[1], &orders[2]];
    let written = robin.2.replace('-', " ").to_lowercase();
    let purpose = format!("Karten {written} danke");
    let short = format!("Rechnung {}", sam.2);
    let file = csv(&[
        ("258,00", "Robin Beispiel", &purpose),
        ("129,00", "Kim Muster", "Fachtag"),
        ("200,00", "Praxis Beispiel", &short),
        ("17,50", "Toni Anders", "Mitgliedsbeitrag"),
        ("-40,00", "Stadtwerke", "Abschlag"),
    ]);
    let (status, v) = upload(&a, &file).await;
    assert_eq!(status, 200, "{v}");
    assert_eq!(
        v,
        json!({"matched": 1, "review": 2, "unmatched": 1, "duplicates": 0, "ignored": 1})
    );
    let v = overview(&a).await;
    assert_eq!(numbers_of(&v["paid"]), [robin.2.as_str()]);
    let review = v["review"].as_array().unwrap();
    let of = |payer: &str| {
        review
            .iter()
            .find(|t| t["payer"] == payer)
            .unwrap_or_else(|| panic!("{payer}: {v}"))
            .clone()
    };
    let t = of("Kim Muster");
    assert_eq!(t["kind"], "check");
    assert_eq!(t["suggestions"][0]["number"], kim.2.as_str());
    assert!(
        t["reason"]
            .as_str()
            .unwrap()
            .contains("ohne Rechnungsnummer"),
        "{t}"
    );
    let t = of("Praxis Beispiel");
    assert_eq!(t["kind"], "check");
    assert_eq!(t["suggestions"][0]["number"], sam.2.as_str());
    assert!(
        t["reason"].as_str().unwrap().contains("Es fehlen 187,00 €"),
        "{t}"
    );
    let t = of("Toni Anders");
    assert_eq!(t["kind"], "unmatched", "nothing fits");
    assert_eq!(t["suggestions"], json!([]));

    // The same statement again changes nothing.
    let (status, v) = upload(&a, &file).await;
    assert_eq!(status, 200, "{v}");
    assert_eq!(
        v,
        json!({"matched": 0, "review": 0, "unmatched": 0, "duplicates": 4, "ignored": 1})
    );
    assert_eq!(overview(&a).await["review"].as_array().unwrap().len(), 3);

    // Assigning by suggestion ticks the order off; taking it back returns the money to the list.
    let id = of("Kim Muster")["id"].as_u64().unwrap();
    let assign = format!("/api/transactions/{id}/assign");
    let (status, v) = a
        .call(Method::POST, &assign, json!({"order_id": kim.0}))
        .await;
    assert_eq!(status, 200, "{v}");
    assert_eq!(
        a.call(Method::POST, &assign, json!({"order_id": kim.0}))
            .await
            .0,
        400
    );
    assert_eq!(overview(&a).await["review"].as_array().unwrap().len(), 2);
    let (status, v) = act(&a, kim.0, "unpaid").await;
    assert_eq!(status, 200, "{v}");
    assert_eq!(overview(&a).await["review"].as_array().unwrap().len(), 3);
    // Also by the invoice number typed in.
    let (status, v) = a
        .call(
            Method::POST,
            &assign,
            json!({"number": kim.2.to_lowercase()}),
        )
        .await;
    assert_eq!(status, 200, "{v}");
    let (status, v) = a
        .call(Method::POST, &assign, json!({"number": "RE-0"}))
        .await;
    assert_eq!(status, 400, "{v}");

    // What does not belong here is put aside, and can be fetched back.
    let id = of("Toni Anders")["id"].as_u64().unwrap();
    let aside = format!("/api/transactions/{id}/dismiss");
    assert_eq!(a.call(Method::POST, &aside, json!({})).await.0, 200);
    let v = overview(&a).await;
    assert_eq!(v["dismissed"][0]["payer"], "Toni Anders");
    assert_eq!(v["review"].as_array().unwrap().len(), 1);
    let back = format!("/api/transactions/{id}/restore");
    assert_eq!(a.call(Method::POST, &back, json!({})).await.0, 200);
    assert_eq!(overview(&a).await["review"].as_array().unwrap().len(), 2);

    // A second payment for a paid order is noticed, and its money is to be paid back once assigned.
    let again = camt("258.00", "Robin Beispiel", &robin.2);
    let (status, v) = upload(&a, again.as_bytes()).await;
    assert_eq!(status, 200, "{v}");
    assert_eq!(
        v,
        json!({"matched": 0, "review": 1, "unmatched": 0, "duplicates": 0, "ignored": 1})
    );
    let v = overview(&a).await;
    let t = v["review"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["booked_on"] == "2026-12-23")
        .unwrap();
    assert!(
        t["reason"].as_str().unwrap().contains("schon bezahlt"),
        "{t}"
    );
    let assign = format!("/api/transactions/{}/assign", t["id"]);
    let (status, v) = a
        .call(Method::POST, &assign, json!({"order_id": robin.0}))
        .await;
    assert_eq!(status, 200, "{v}");
    let v = overview(&a).await;
    assert_eq!(v["refunds"][0]["due_cents"], 25800);

    // Payers and purposes are stored encrypted.
    let mut c = MySqlConnection::connect(&s.db_url).await.unwrap();
    let stored: Vec<u8> = sqlx::query_scalar("SELECT details FROM bank_transactions LIMIT 1")
        .fetch_one(&mut c)
        .await
        .unwrap();
    assert!(!String::from_utf8_lossy(&stored).contains("Robin"));
}

#[tokio::test]
async fn a_statement_that_cannot_be_read_says_so() {
    let s = start().await;
    let a = s.admin().await;
    for file in [
        &b"%PDF-1.7 not a statement"[..],
        b"",
        b"<Document><Other/></Document>",
        b"Datum;Irgendwas\n1;2\n",
        b"Buchungstag;Verwendungszweck;Betrag\n22.12.2026;x;zwoelf\n",
    ] {
        let (status, v) = upload(&a, file).await;
        assert_eq!(status, 400, "{v}");
        assert!(
            v["error"]
                .as_str()
                .unwrap()
                .starts_with("Der Kontoauszug ist nicht lesbar"),
            "{v}"
        );
    }
    assert_eq!(overview(&a).await["review"], json!([]));
}

#[tokio::test]
async fn a_cancelled_paid_order_stays_listed_until_the_money_is_back() {
    let s = start().await;
    let a = s.admin().await;
    let orders = open_orders(&s, &a, &[("Robin Beispiel", "robin@example.test", 2)]).await;
    let (id, token, number) = &orders[0];
    assert_eq!(act(&a, *id, "refunded").await.0, 400);
    assert_eq!(act(&a, *id, "paid").await.0, 200);
    assert_eq!(act(&a, *id, "cancel").await.0, 200);
    let v = overview(&a).await;
    assert_eq!(v["paid"], json!([]));
    assert_eq!(numbers_of(&v["refunds"]), [number.as_str()]);
    assert_eq!(v["refunds"][0]["due_cents"], 25800);
    assert_eq!(v["refunds"][0]["status"], "cancelled");
    assert_eq!(
        shop_get(&s, &format!("/api/shop/orders/{token}")).await.1["status"],
        "cancelled"
    );
    let (status, v) = act(&a, *id, "refunded").await;
    assert_eq!(status, 200, "{v}");
    assert_eq!(overview(&a).await["refunds"], json!([]));
    assert_eq!(act(&a, *id, "refunded").await.0, 400);
    assert_eq!(act(&a, *id, "unpaid").await.0, 400);
    assert_eq!(act(&a, *id, "cancel").await.0, 400);
}

#[tokio::test]
async fn a_reminder_is_written_for_the_person_to_send() {
    let s = start().await;
    let a = s.admin().await;
    let orders = open_orders(&s, &a, &[("Robin Beispiel", "robin@example.test", 2)]).await;
    let (id, _, number) = &orders[0];
    let (status, v) = a.get(&format!("/api/orders/{id}/reminder")).await;
    assert_eq!(status, 200, "{v}");
    assert_eq!(v["to"], "robin@example.test");
    assert!(
        v["subject"].as_str().unwrap().contains(number.as_str()),
        "{v}"
    );
    let body = v["body"].as_str().unwrap();
    for part in [
        "Robin Beispiel",
        "258,00 €",
        "DE02 1203 0000 0000 2020 51",
        number,
    ] {
        assert!(body.contains(part), "{part}: {body}");
    }
    assert_eq!(overview(&a).await["open"][0]["reminded_at"], Value::Null);
    assert_eq!(act(&a, *id, "reminded").await.0, 200);
    assert!(overview(&a).await["open"][0]["reminded_at"].is_string());
    assert_eq!(act(&a, *id, "paid").await.0, 200);
    assert_eq!(a.get(&format!("/api/orders/{id}/reminder")).await.0, 400);
}

#[tokio::test]
async fn invoices_are_listed_downloaded_and_exported() {
    let s = start().await;
    let a = s.admin().await;
    let orders = open_orders(&s, &a, &[("=Robin; \"B\"", "robin@example.test", 2)]).await;
    let (id, _, number) = &orders[0];
    assert_eq!(act(&a, *id, "cancel").await.0, 200);
    let (status, v) = a.get("/api/invoices?organizer=1").await;
    assert_eq!(status, 200, "{v}");
    let list = v.as_array().unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(list[0]["kind"], "cancellation");
    assert_eq!(list[0]["cancels"], number.as_str());
    assert_eq!(list[0]["total_cents"], -25800);
    assert_eq!(list[1]["number"], number.as_str());
    let download = async |path: String| {
        let r = Client::new()
            .get(format!("{}{path}", s.base))
            .header("cookie", &a.cookie)
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 200, "{path}");
        let kind = r.headers()["content-type"].to_str().unwrap().to_string();
        (kind, r.bytes().await.unwrap().to_vec())
    };
    let (kind, pdf) = download(format!("/api/invoices/{}/pdf", list[1]["id"])).await;
    assert_eq!(kind, "application/pdf");
    assert!(pdf.starts_with(b"%PDF"));
    let (kind, export) = download("/api/invoices/export.csv?organizer=1".into()).await;
    assert!(kind.starts_with("text/csv"), "{kind}");
    let export = String::from_utf8(export).unwrap();
    assert!(export.starts_with('\u{feff}'), "Excel reads umlauts");
    assert_eq!(export.trim_end().lines().count(), 3);
    assert!(export.contains(&format!("\"{number}\"")), "{export}");
    // A name must not run as a formula in a spreadsheet, and quotes stay inside their cell.
    assert!(export.contains("\"'=Robin; \"\"B\"\"\""), "{export}");
    assert!(export.contains(";-258,00;"), "{export}");
    let (kind, pdf) = download("/api/invoices/export.pdf?organizer=1".into()).await;
    assert_eq!(kind, "application/pdf");
    assert!(pdf.starts_with(b"%PDF"));
}

#[tokio::test]
async fn payments_need_their_rights_and_stay_with_their_organizer() {
    let s = start().await;
    let a = s.admin().await;
    let orders = open_orders(&s, &a, &[("Robin Beispiel", "robin@example.test", 1)]).await;
    let (id, _, _) = &orders[0];
    let (ok, out) = s.cli(&["organizer", "create", "--name", "Zweiter Veranstalter"]);
    assert!(ok, "{out}");
    let other = invited(
        &s,
        &a,
        "other@example.test",
        &[group_id(&a, 2, "Inhaber").await],
    )
    .await;
    let lead = invited(
        &s,
        &a,
        "lead@example.test",
        &[group_id(&a, 1, "Veranstaltungsleitung").await],
    )
    .await;
    let books = invited(
        &s,
        &a,
        "books@example.test",
        &[group_id(&a, 1, "Buchhaltung").await],
    )
    .await;
    assert_eq!(other.get("/api/payments?organizer=1").await.0, 403);
    assert_eq!(other.get("/api/invoices?organizer=1").await.0, 403);
    assert_eq!(act(&other, *id, "paid").await.0, 404);
    assert_eq!(upload(&other, &csv(&[("1,00", "x", "y")])).await.0, 403);
    // Seeing orders is not enough to change money or to take the data away.
    let v = overview(&lead).await;
    assert_eq!(v["can_manage"], false);
    assert_eq!(v["review"], json!([]));
    for action in ["paid", "unpaid", "cancel", "refunded", "reminded"] {
        assert_eq!(act(&lead, *id, action).await.0, 403, "{action}");
    }
    assert_eq!(lead.get(&format!("/api/orders/{id}/reminder")).await.0, 403);
    assert_eq!(upload(&lead, &csv(&[("1,00", "x", "y")])).await.0, 403);
    assert_eq!(
        lead.get("/api/invoices/export.csv?organizer=1").await.0,
        403
    );
    assert_eq!(overview(&books).await["can_manage"], true);
    assert_eq!(act(&books, *id, "paid").await.0, 200);
}

#[tokio::test]
async fn an_assistant_handles_payments_like_the_interface() {
    let s = start().await;
    let a = s.admin().await;
    let orders = open_orders(&s, &a, &[("Robin Beispiel", "robin@example.test", 2)]).await;
    let (id, _, number) = &orders[0];
    let (_, made) = a
        .call(
            Method::POST,
            "/api/tokens",
            json!({"name": "assistant", "password": PASSWORD}),
        )
        .await;
    let token = made["token"].as_str().unwrap();
    let parsed = async |name: &str, args: Value| {
        let (ok, text) = s.tool(token, name, args).await;
        assert!(ok, "{name}: {text}");
        serde_json::from_str::<Value>(&text).unwrap()
    };
    let v = parsed("payments_read", json!({"organizer_id": 1})).await;
    assert_eq!(v["open"][0]["number"], number.as_str());
    let v = parsed("order_reminder", json!({"id": id})).await;
    assert_eq!(v["to"], "robin@example.test");
    parsed("order_reminder_noted", json!({"id": id})).await;
    // Money and places only move after the person agreed.
    for name in [
        "order_paid",
        "order_payment_undo",
        "order_cancel",
        "order_refunded",
    ] {
        let (ok, text) = s.tool(token, name, json!({"id": id})).await;
        assert!(!ok && text.contains("confirm"), "{name}: {text}");
    }
    let file = String::from_utf8(csv(&[("258,00", "Robin Beispiel", number)])).unwrap();
    let v = parsed(
        "statement_import",
        json!({"organizer_id": 1, "content": file}),
    )
    .await;
    assert_eq!(v["matched"], 1);
    parsed("order_payment_undo", json!({"id": id, "confirm": true})).await;
    let v = parsed("payments_read", json!({"organizer_id": 1})).await;
    let transaction = v["review"][0]["id"].clone();
    parsed("transaction_dismiss", json!({"id": transaction})).await;
    parsed("transaction_restore", json!({"id": transaction})).await;
    let (ok, text) = s
        .tool(
            token,
            "transaction_assign",
            json!({"id": transaction, "order_id": id}),
        )
        .await;
    assert!(!ok && text.contains("confirm"), "{text}");
    parsed(
        "transaction_assign",
        json!({"id": transaction, "order_id": id, "confirm": true}),
    )
    .await;
    parsed("order_cancel", json!({"id": id, "confirm": true})).await;
    parsed("order_refunded", json!({"id": id, "confirm": true})).await;
    let v = parsed("invoices_list", json!({"organizer_id": 1})).await;
    assert_eq!(v.as_array().unwrap().len(), 2);
    let v = parsed("invoices_export", json!({"organizer_id": 1})).await;
    assert!(v["csv"].as_str().unwrap().contains(number.as_str()));
}

const CALLBACK: &str = "https://client.example.test/callback";
const VERIFIER: &str = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
/// S256 of `VERIFIER` (the example of RFC 7636).
const CHALLENGE: &str = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";

fn unfollowing() -> Client {
    Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap()
}

/// One query or form parameter of a redirect target.
fn param(url: &str, name: &str) -> Option<String> {
    url::Url::parse(url)
        .unwrap()
        .query_pairs()
        .find(|(k, _)| k == name)
        .map(|(_, v)| v.into_owned())
}

impl Service {
    async fn register_client(&self, redirect: &str) -> (StatusCode, Value) {
        let r = Client::new()
            .post(format!("{}/oauth/register", self.base))
            .json(&json!({"client_name": "Example Assistant", "redirect_uris": [redirect]}))
            .send()
            .await
            .unwrap();
        (r.status(), r.json().await.unwrap_or(Value::Null))
    }

    async fn token(&self, form: &[(&str, &str)]) -> (StatusCode, Value) {
        let r = Client::new()
            .post(format!("{}/oauth/token", self.base))
            .form(form)
            .send()
            .await
            .unwrap();
        (r.status(), r.json().await.unwrap_or(Value::Null))
    }

    async fn redeem(&self, client: &str, code: &str, verifier: &str) -> (StatusCode, Value) {
        self.token(&[
            ("grant_type", "authorization_code"),
            ("client_id", client),
            ("code", code),
            ("redirect_uri", CALLBACK),
            ("code_verifier", verifier),
        ])
        .await
    }

    async fn refresh(&self, client: &str, refresh: &str) -> (StatusCode, Value) {
        self.token(&[
            ("grant_type", "refresh_token"),
            ("client_id", client),
            ("refresh_token", refresh),
        ])
        .await
    }

    async fn status_with(&self, token: &str) -> StatusCode {
        self.mcp(token, "ping", json!({})).await.0
    }
}

fn request_of(client: &str, redirect: &str) -> Value {
    json!({
        "response_type": "code", "client_id": client, "redirect_uri": redirect,
        "code_challenge": CHALLENGE, "code_challenge_method": "S256", "state": "xyz 1&2",
    })
}

impl Session {
    async fn consent(&self, request: Value, allow: bool) -> (StatusCode, Value) {
        let body = json!({"request": request, "allow": allow});
        self.call(Method::POST, "/api/oauth/consent", body).await
    }

    /// Consents and returns the code the client gets back.
    async fn code_for(&self, client: &str) -> String {
        let (status, v) = self.consent(request_of(client, CALLBACK), true).await;
        assert_eq!(status, 200, "{v}");
        param(v["redirect"].as_str().unwrap(), "code").expect("code")
    }
}

#[tokio::test]
async fn an_assistant_connects_with_oauth_after_the_person_agreed() {
    let s = start().await;
    let a = s.admin().await;

    // Without a token the endpoint says where to learn how to get one.
    let r = Client::new()
        .post(format!("{}/mcp", s.base))
        .json(&json!({"jsonrpc": "2.0", "id": 1, "method": "ping"}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 401);
    let hint = r.headers()["www-authenticate"]
        .to_str()
        .unwrap()
        .to_string();
    let resource_metadata = format!("{}/.well-known/oauth-protected-resource/mcp", s.base);
    assert!(hint.contains(&resource_metadata), "{hint}");
    let resource: Value = reqwest::get(&resource_metadata)
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(resource["resource"], format!("{}/mcp", s.base));
    assert_eq!(resource["authorization_servers"][0], s.base);
    let server: Value = reqwest::get(format!("{}/.well-known/oauth-authorization-server", s.base))
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(server["issuer"], s.base);
    assert_eq!(
        server["authorization_endpoint"],
        format!("{}/oauth/authorize", s.base)
    );
    assert_eq!(server["token_endpoint"], format!("{}/oauth/token", s.base));
    assert_eq!(
        server["registration_endpoint"],
        format!("{}/oauth/register", s.base)
    );
    assert_eq!(server["code_challenge_methods_supported"], json!(["S256"]));

    // Clients register themselves; a code never travels over a plain connection.
    let (status, v) = s
        .register_client("http://client.example.test/callback")
        .await;
    assert_eq!(status, 400, "{v}");
    assert_eq!(v["error"], "invalid_redirect_uri");
    let (status, v) = s.register_client(CALLBACK).await;
    assert_eq!(status, 201, "{v}");
    assert_eq!(v["token_endpoint_auth_method"], "none");
    let client = v["client_id"].as_str().unwrap().to_string();

    // The browser arrives: to the consent page, or back to the client with what is wrong.
    let ask = |extra: &'static str| {
        let url = format!(
            "{}/oauth/authorize?response_type=code&client_id={client}&redirect_uri={CALLBACK}&state=s1{extra}",
            s.base
        );
        async move {
            let r = unfollowing().get(url).send().await.unwrap();
            assert_eq!(r.status(), 303);
            r.headers()["location"].to_str().unwrap().to_string()
        }
    };
    let good = ask(
        "&code_challenge=E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM&code_challenge_method=S256",
    )
    .await;
    assert!(
        good.starts_with(&format!("{}/#/authorize?", s.base)),
        "{good}"
    );
    let bad = ask("").await;
    assert!(bad.starts_with(CALLBACK), "{bad}");
    assert_eq!(param(&bad, "error").unwrap(), "invalid_request");
    assert_eq!(param(&bad, "state").unwrap(), "s1");

    // What the consent page shows, only to a signed-in person.
    let query = format!(
        "/api/oauth/request?response_type=code&client_id={client}&redirect_uri={CALLBACK}&code_challenge={CHALLENGE}&code_challenge_method=S256"
    );
    let r = reqwest::get(format!("{}{query}", s.base)).await.unwrap();
    assert_eq!(r.status(), 401);
    let (status, v) = a.get(&query).await;
    assert_eq!(status, 200, "{v}");
    assert_eq!(v["client_name"], "Example Assistant");
    assert_eq!(v["host"], "client.example.test");
    // Nobody to ask about: "not there", so the page offers no second try.
    let (status, v) = a.get(&query.replace(&client, "unknown")).await;
    assert_eq!(status, 404, "{v}");
    // An address the client did not register gets nothing, not even an error.
    let elsewhere = request_of(&client, "https://other.example.test/callback");
    let (status, v) = a.consent(elsewhere, true).await;
    assert_eq!(status, 400, "{v}");
    assert!(v["redirect"].is_null());
    let r = Client::new()
        .post(format!("{}/api/oauth/consent", s.base))
        .header("cookie", &a.cookie)
        .json(&json!({"request": request_of(&client, CALLBACK), "allow": true}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 403, "consent needs the CSRF token");

    let (_, v) = a.consent(request_of(&client, CALLBACK), false).await;
    let denied = v["redirect"].as_str().unwrap();
    assert_eq!(param(denied, "error").unwrap(), "access_denied");
    assert!(param(denied, "code").is_none());
    let (_, v) = a.consent(request_of(&client, CALLBACK), true).await;
    let agreed = v["redirect"].as_str().unwrap();
    assert_eq!(param(agreed, "state").unwrap(), "xyz 1&2");
    assert_eq!(param(agreed, "iss").unwrap(), s.base);

    // A code works once, and only with the verifier of whoever started.
    let code = param(agreed, "code").unwrap();
    let (status, v) = s.redeem(&client, &code, &"a".repeat(43)).await;
    assert_eq!(
        (status.as_u16(), &v["error"]),
        (400, &json!("invalid_grant"))
    );
    let code = a.code_for(&client).await;
    let (status, first) = s.redeem(&client, &code, VERIFIER).await;
    assert_eq!(status, 200, "{first}");
    assert_eq!(first["token_type"], "Bearer");
    assert_eq!(first["expires_in"], 3600);
    let access = first["access_token"].as_str().unwrap();
    let refresh = first["refresh_token"].as_str().unwrap();
    let (status, v) = s.redeem(&client, &code, VERIFIER).await;
    assert_eq!(
        (status.as_u16(), &v["error"]),
        (400, &json!("invalid_grant"))
    );

    // It acts for the person, and the person sees the connection in both ways.
    let (ok, who) = s.tool(access, "account_read", json!({})).await;
    assert!(ok && who.contains("admin@example.test"), "{who}");
    let (_, list) = a.get("/api/tokens").await;
    assert_eq!(list[0]["name"], "Example Assistant", "{list}");
    assert_eq!(list[0]["connection"], true);
    let (ok, listed) = s.tool(access, "tokens_list", json!({})).await;
    assert!(ok && listed.contains("Example Assistant"), "{listed}");

    // Renewing replaces both; a second use of the old renewal token ends the connection.
    let (status, second) = s.refresh(&client, refresh).await;
    assert_eq!(status, 200, "{second}");
    let access2 = second["access_token"].as_str().unwrap();
    assert_eq!(s.status_with(access).await, 401);
    assert_eq!(s.status_with(access2).await, 200);
    let (status, v) = s.refresh(&client, refresh).await;
    assert_eq!(
        (status.as_u16(), &v["error"]),
        (400, &json!("invalid_grant"))
    );
    assert_eq!(s.status_with(access2).await, 401);
    assert_eq!(a.get("/api/tokens").await.1, json!([]));

    // An access token runs out; renewing brings a new one.
    let code = a.code_for(&client).await;
    let (_, v) = s.redeem(&client, &code, VERIFIER).await;
    let mut db = MySqlConnection::connect(&s.db_url).await.unwrap();
    sqlx::query("UPDATE oauth_grants SET access_expires_at = UTC_TIMESTAMP() - INTERVAL 1 MINUTE")
        .execute(&mut db)
        .await
        .unwrap();
    assert_eq!(
        s.status_with(v["access_token"].as_str().unwrap()).await,
        401
    );
    let (status, v) = s
        .refresh(&client, v["refresh_token"].as_str().unwrap())
        .await;
    assert_eq!(status, 200, "{v}");
    let access = v["access_token"].as_str().unwrap().to_string();
    assert_eq!(s.status_with(&access).await, 200);

    // Withdrawn by the person: nothing works any more.
    let (_, list) = a.get("/api/tokens").await;
    let (ok, out) = s
        .tool(
            &access,
            "token_revoke",
            json!({"id": list[0]["id"], "confirm": true}),
        )
        .await;
    assert!(ok, "{out}");
    assert_eq!(s.status_with(&access).await, 401);
    let (status, _) = s
        .refresh(&client, v["refresh_token"].as_str().unwrap())
        .await;
    assert_eq!(status, 400);

    // A program on the person's own computer may listen on any port.
    let (_, v) = s.register_client("http://127.0.0.1/callback").await;
    let local = v["client_id"].as_str().unwrap();
    let (status, v) = a
        .consent(request_of(local, "http://127.0.0.1:51234/callback"), true)
        .await;
    assert_eq!(status, 200, "{v}");
}

#[tokio::test]
async fn a_new_password_link_ends_oauth_connections_and_pending_consents() {
    let s = start().await;
    let a = s.admin().await;
    let (_, v) = s.register_client(CALLBACK).await;
    let client = v["client_id"].as_str().unwrap().to_string();
    let code = a.code_for(&client).await;
    let (_, connected) = s.redeem(&client, &code, VERIFIER).await;
    let access = connected["access_token"].as_str().unwrap();
    assert_eq!(s.status_with(access).await, 200);
    // Agreed, but the assistant has not fetched its tokens yet.
    let pending = a.code_for(&client).await;

    let id = a.me["id"].as_u64().unwrap();
    let link = format!("/api/users/{id}/password-link");
    let (_, link) = a.call(Method::POST, &link, json!({})).await;
    s.set_password(&token_in(link["link"].as_str().unwrap()), PASSWORD)
        .await;

    assert_eq!(s.status_with(access).await, 401);
    let refresh = connected["refresh_token"].as_str().unwrap();
    assert_eq!(s.refresh(&client, refresh).await.0, 400);
    let (status, v) = s.redeem(&client, &pending, VERIFIER).await;
    assert_eq!(status, 400, "{v}");
}

/// Uploads one booking and returns it as it waits for the person.
async fn waiting(a: &Session, amount: &str, payer: &str, purpose: &str) -> Value {
    let (status, v) = upload(a, &csv(&[(amount, payer, purpose)])).await;
    assert_eq!(status, 200, "{v}");
    overview(a).await["review"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["payer"] == payer && t["purpose"] == purpose)
        .unwrap_or_else(|| panic!("{payer} is not waiting"))
        .clone()
}

#[tokio::test]
async fn only_a_booking_that_fits_nothing_counts_as_without_an_order() {
    let s = start().await;
    let a = s.admin().await;
    let orders = open_orders(
        &s,
        &a,
        &[
            ("Robin Beispiel", "robin@example.test", 2),
            ("Kim Muster", "kim@example.test", 1),
        ],
    )
    .await;
    let [robin, kim] = [&orders[0], &orders[1]];
    assert_eq!(act(&a, robin.0, "paid").await.0, 200);
    assert_eq!(act(&a, kim.0, "cancel").await.0, 200);

    // The name or the amount of an order that is no longer open still points somewhere.
    for (amount, payer, purpose, order, state) in [
        ("20,00", "Robin Beispiel", "Nachzahlung", robin, "bezahlt"),
        ("258,00", "Verein Anders", "Karten", robin, "bezahlt"),
        ("129,00", "Praxis Anders", "Fachtag", kim, "storniert"),
        ("5,00", "Kim Muster", "Rest", kim, "storniert"),
    ] {
        let t = waiting(&a, amount, payer, purpose).await;
        assert_eq!(t["kind"], "check", "{t}");
        assert_eq!(t["suggestions"][0]["number"], order.2.as_str(), "{t}");
        let reason = t["reason"].as_str().unwrap();
        assert!(reason.contains(state), "{t}");
    }
    let t = waiting(&a, "17,50", "Toni Anders", "Mitgliedsbeitrag").await;
    assert_eq!(t["kind"], "unmatched", "{t}");
    assert_eq!(t["suggestions"], json!([]));
}

#[tokio::test]
async fn an_assignment_can_be_taken_back_without_touching_earlier_money() {
    let s = start().await;
    let a = s.admin().await;
    let orders = open_orders(
        &s,
        &a,
        &[
            ("Robin Beispiel", "robin@example.test", 2),
            ("Kim Muster", "kim@example.test", 1),
        ],
    )
    .await;
    let [robin, kim] = [&orders[0], &orders[1]];
    assert_eq!(act(&a, robin.0, "paid").await.0, 200);

    // A second payment for a paid order: taking the assignment back leaves the first one alone.
    let second = waiting(&a, "258,00", "Robin Beispiel", "noch einmal").await;
    let first = waiting(&a, "100,00", "Kim Muster", "Anzahlung").await;
    for (booking, order) in [(&second, robin), (&first, kim)] {
        let path = format!("/api/transactions/{}/assign", booking["id"]);
        let (status, v) = a
            .call(Method::POST, &path, json!({"order_id": order.0}))
            .await;
        assert_eq!(status, 200, "{v}");
    }
    let back = format!("/api/transactions/{}/unassign", second["id"]);
    let (status, v) = a.call(Method::POST, &back, json!({})).await;
    assert_eq!(status, 200, "{v}");
    let v = overview(&a).await;
    assert!(numbers_of(&v["paid"]).contains(&robin.2.as_str()), "{v}");
    assert_eq!(v["refunds"], json!([]), "{v}");
    assert_eq!(v["review"][0]["id"], second["id"], "{v}");
    assert_eq!(a.call(Method::POST, &back, json!({})).await.0, 400);

    // The assignment that paid an open order: the order is open again. The assistant does it the same way.
    let (_, made) = a
        .call(
            Method::POST,
            "/api/tokens",
            json!({"name": "assistant", "password": PASSWORD}),
        )
        .await;
    let token = made["token"].as_str().unwrap();
    let id = &first["id"];
    let (ok, text) = s
        .tool(token, "transaction_unassign", json!({"id": id}))
        .await;
    assert!(!ok && text.contains("confirm"), "{text}");
    let (ok, text) = s
        .tool(
            token,
            "transaction_unassign",
            json!({"id": id, "confirm": true}),
        )
        .await;
    assert!(ok, "{text}");
    let v = overview(&a).await;
    assert_eq!(numbers_of(&v["open"]), [kim.2.as_str()], "{v}");
    assert_eq!(numbers_of(&v["paid"]), [robin.2.as_str()], "{v}");
    assert_eq!(v["review"].as_array().unwrap().len(), 2, "{v}");
}

#[tokio::test]
async fn the_payment_mail_also_follows_a_bank_statement_and_an_assignment() {
    let (s, server) = start_with_mail().await;
    let a = s.admin().await;
    let orders = open_orders(
        &s,
        &a,
        &[
            ("Robin Beispiel", "robin@example.test", 2),
            ("Kim Muster", "kim@example.test", 1),
        ],
    )
    .await;
    let [robin, kim] = [&orders[0], &orders[1]];
    let file = csv(&[
        ("258,00", "Robin Beispiel", &robin.2),
        ("129,00", "Kim Muster", "Fachtag"),
    ]);
    let (status, v) = upload(&a, &file).await;
    assert_eq!(status, 200, "{v}");
    assert_eq!(v["matched"], 1);
    let booking = overview(&a).await["review"][0]["id"].as_u64().unwrap();
    let (status, v) = a
        .call(
            Method::POST,
            &format!("/api/transactions/{booking}/assign"),
            json!({"order_id": kim.0}),
        )
        .await;
    assert_eq!(status, 200, "{v}");

    // Two confirmations of the orders, then one payment mail for each.
    let mut paid = Vec::new();
    for n in 1..=4 {
        let mail = server.mail(n).await;
        if mail.subject.starts_with("Zahlung") {
            paid.push(mail.to.to_lowercase());
        }
    }
    paid.sort();
    assert_eq!(paid.len(), 2, "{paid:?}");
    assert!(
        paid[0].contains("kim@") && paid[1].contains("robin@"),
        "{paid:?}"
    );

    let v = overview(&a).await;
    assert_eq!(v["mails"], true, "the page says that the buyer is told");
}

// ---- Reports ------------------------------------------------------------------------------------------------

async fn sql(s: &Service, statement: &str) {
    let mut c = MySqlConnection::connect(&s.db_url).await.unwrap();
    sqlx::raw_sql(AssertSqlSafe(statement.to_string()))
        .execute(&mut c)
        .await
        .unwrap();
}

/// An event starting `days` from today, at noon.
async fn starts_in(s: &Service, event: u64, days: i64) {
    sql(
        s,
        &format!(
            "UPDATE events SET starts_at = TIMESTAMP(DATE(UTC_TIMESTAMP() + INTERVAL 1 HOUR) \
             + INTERVAL {days} DAY, '12:00') WHERE id = {event}"
        ),
    )
    .await;
}

/// An order of `quantity` tickets; returns its id.
async fn bought(s: &Service, event: u64, ticket: u64, quantity: u32, campaign: &str) -> u64 {
    let mut body = buyer(event, ticket, quantity);
    body["street"] = json!("Musterstraße 4");
    body["postal_code"] = json!("12345");
    body["city"] = json!("Beispielstadt");
    body["campaign"] = json!(campaign);
    let (status, v) = order(s, body).await;
    assert_eq!(status, 201, "{v}");
    let mut c = MySqlConnection::connect(&s.db_url).await.unwrap();
    sqlx::query_scalar("SELECT MAX(id) FROM orders")
        .fetch_one(&mut c)
        .await
        .unwrap()
}

/// Moves an order to the day `before` days ahead of its event.
async fn ordered_before(s: &Service, order: u64, before: i64) {
    sql(
        s,
        &format!(
            "UPDATE orders o JOIN events e ON e.id = o.event_id \
             SET o.created_at = e.starts_at - INTERVAL {before} DAY WHERE o.id = {order}"
        ),
    )
    .await;
}

fn at(series: &Value, days: i64) -> i64 {
    series
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["days"] == days)
        .unwrap_or_else(|| panic!("no day {days} in {series}"))["sold"]
        .as_i64()
        .unwrap()
}

/// An earlier and a coming event with a known history of orders.
async fn two_events(s: &Service, a: &Session) -> (u64, u64, u64) {
    let (status, v) = a.save_shop(organizer_data()).await;
    assert_eq!(status, 200, "{v}");
    let (earlier, earlier_ticket) = on_sale(a, "Fachtag 2026", 12_900, 100, 10).await;
    let (now, ticket) = on_sale(a, "Fachtag 2027", 12_900, 120, 10).await;
    // Earlier event: 2 tickets 100 days ahead, 4 more at 90 days that are cancelled at 60, 3 at 10 days.
    let first = bought(s, earlier, earlier_ticket, 2, "").await;
    let dropped = bought(s, earlier, earlier_ticket, 4, "").await;
    let late = bought(s, earlier, earlier_ticket, 3, "").await;
    let (status, v) = act(a, dropped, "cancel").await;
    assert_eq!(status, 200, "{v}");
    starts_in(s, earlier, -200).await;
    ordered_before(s, first, 100).await;
    ordered_before(s, dropped, 90).await;
    ordered_before(s, late, 10).await;
    sql(
        s,
        &format!(
            "UPDATE orders o JOIN events e ON e.id = o.event_id \
             SET o.closed_at = e.starts_at - INTERVAL 60 DAY WHERE o.id = {dropped}"
        ),
    )
    .await;
    starts_in(s, now, 40).await;
    (earlier, now, ticket)
}

#[tokio::test]
async fn sales_numbers_agree_with_each_other_and_compare_with_an_earlier_event() {
    let s = start().await;
    let a = s.admin().await;
    let (status, empty) = a.get("/api/reports?organizer=1").await;
    assert_eq!(status, 200, "{empty}");
    assert!(empty["event"].is_null() && empty["events"] == json!([]));

    let (earlier, now, ticket) = two_events(&s, &a).await;
    let early = bought(&s, now, ticket, 2, "").await;
    let recent = bought(&s, now, ticket, 1, "").await;
    let gone = bought(&s, now, ticket, 3, "").await;
    let (status, v) = act(&a, gone, "cancel").await;
    assert_eq!(status, 200, "{v}");
    ordered_before(&s, early, 60).await;
    ordered_before(&s, recent, 42).await;
    ordered_before(&s, gone, 42).await;
    let (status, v) = act(&a, early, "paid").await;
    assert_eq!(status, 200, "{v}");

    let (status, r) = a.get("/api/reports?organizer=1").await;
    assert_eq!(status, 200, "{r}");
    let event = &r["event"];
    assert_eq!(event["id"], now, "the next event is shown by default");
    let left = event["days_left"].as_i64().unwrap();
    assert!((39..=41).contains(&left), "{left}");
    // The cancelled order counted while it existed and no longer does.
    let series = &event["series"];
    assert_eq!(at(series, 60), 2);
    assert_eq!(at(series, 43), 2);
    assert_eq!(at(series, 42), 6);
    assert_eq!(at(series, left), 3);
    // The curve ends today, at exactly the number that is sold everywhere else.
    let last = series.as_array().unwrap().last().unwrap();
    assert_eq!(last["days"], left);
    assert_eq!(last["sold"], event["sold"]);
    let (_, list) = a.get("/api/events?organizer=1").await;
    let listed = list.as_array().unwrap().iter().find(|e| e["id"] == now);
    assert_eq!(event["sold"], listed.unwrap()["sold"]);
    assert_eq!(event["capacity"], 120);
    assert_eq!(event["week"], 1);
    assert_eq!(
        event["money"],
        json!({
            "open_cents": 12_900, "open_orders": 1, "paid_cents": 25_800, "paid_orders": 1,
        })
    );

    let other = &r["comparison"];
    assert_eq!(other["id"], earlier);
    assert_eq!(at(&other["series"], 90), 6);
    assert_eq!(other["sold_same_time"], 2);
    assert_eq!(other["sold_same_time"], at(&other["series"], left));
    assert_eq!(other["sold"], 5);
    assert_eq!(at(&other["series"], 0), 5);
    assert_eq!(r["earlier"][0]["id"], earlier);
    assert_eq!(r["earlier"][0]["sold_same_time"], 2);
    assert_eq!(r["earlier"][0]["sold"], 5);

    // Without a comparison, and only with an event from before.
    let (_, r) = a
        .get(&format!("/api/reports?organizer=1&event={now}&compare=0"))
        .await;
    assert!(r["comparison"].is_null());
    let (status, v) = a
        .get(&format!(
            "/api/reports?organizer=1&event={earlier}&compare={now}"
        ))
        .await;
    assert_eq!(status, 400, "{v}");
    let (status, r) = a
        .get(&format!("/api/reports?organizer=1&event={earlier}"))
        .await;
    assert_eq!(status, 200, "{r}");
    assert_eq!(r["event"]["sold"], 5);
    assert_eq!(
        r["event"]["series"].as_array().unwrap().last().unwrap()["days"],
        0
    );
    assert!(r["comparison"].is_null());
}

#[tokio::test]
async fn campaign_links_count_orders_without_cookies() {
    let s = start().await;
    let a = s.admin().await;
    let (earlier, now, ticket) = two_events(&s, &a).await;
    let links = format!("/api/events/{now}/links");
    let (status, link) = a
        .call(Method::POST, &links, json!({"name": "Newsletter März"}))
        .await;
    assert_eq!(status, 201, "{link}");
    let code = link["code"].as_str().unwrap().to_string();
    assert!(
        link["url"]
            .as_str()
            .unwrap()
            .ends_with(&format!("/event/{now}?k={code}")),
        "{link}"
    );
    let (status, v) = a
        .call(Method::POST, &links, json!({"name": "newsletter märz"}))
        .await;
    assert_eq!(status, 400, "{v}");
    let (_, foreign) = a
        .call(
            Method::POST,
            &format!("/api/events/{earlier}/links"),
            json!({"name": "Aushang"}),
        )
        .await;

    bought(&s, now, ticket, 2, &code).await;
    bought(&s, now, ticket, 1, "unknown1").await;
    bought(&s, now, ticket, 3, foreign["code"].as_str().unwrap()).await;
    let r = Client::new()
        .get(format!("{}/api/shop/events/{now}", s.base))
        .send()
        .await
        .unwrap();
    assert!(r.headers().get("set-cookie").is_none());

    let (_, r) = a.get("/api/reports?organizer=1").await;
    assert_eq!(r["links"].as_array().unwrap().len(), 1, "{r}");
    let shown = &r["links"][0];
    assert_eq!(
        (&shown["tickets"], &shown["orders"], &shown["cents"]),
        (&json!(2), &json!(1), &json!(25_800))
    );
    assert_eq!(r["event"]["sold"], 6);

    // Someone who only looks sees the tickets, no money, and cannot create or delete links.
    let reading = invited(
        &s,
        &a,
        "kim@example.test",
        &[group_id(&a, 1, "Nur Lesen").await],
    )
    .await;
    let (status, seen) = reading.get("/api/reports?organizer=1").await;
    assert_eq!(status, 200, "{seen}");
    assert!(
        seen["event"]["money"].is_null() && seen["links"][0]["cents"].is_null(),
        "{seen}"
    );
    assert_eq!(seen["manage"], false);
    let (status, _) = reading
        .call(Method::POST, &links, json!({"name": "Plakat"}))
        .await;
    assert_eq!(status, 403);
    let one = format!("/api/links/{}", link["id"]);
    // A typo is corrected without losing the count; the address stays.
    let (status, _) = reading
        .call(Method::PUT, &one, json!({"name": "Plakat"}))
        .await;
    assert_eq!(status, 403);
    a.call(Method::POST, &links, json!({"name": "Aushang"}))
        .await;
    for taken in ["aushang", " "] {
        let (status, v) = a.call(Method::PUT, &one, json!({"name": taken})).await;
        assert_eq!(status, 400, "{v}");
    }
    let (status, v) = a
        .call(Method::PUT, &one, json!({"name": "Newsletter April"}))
        .await;
    assert_eq!(status, 200, "{v}");
    let (_, r) = a.get("/api/reports?organizer=1").await;
    let renamed = r["links"]
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["id"] == link["id"])
        .unwrap();
    assert_eq!(
        (&renamed["name"], &renamed["url"], &renamed["tickets"]),
        (&json!("Newsletter April"), &link["url"], &json!(2))
    );
    let other = r["links"]
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["id"] != link["id"])
        .unwrap();
    let (status, _) = a
        .call(
            Method::DELETE,
            &format!("/api/links/{}", other["id"]),
            json!({}),
        )
        .await;
    assert_eq!(status, 200);
    let (status, _) = reading.call(Method::DELETE, &one, json!({})).await;
    assert_eq!(status, 403);
    let (status, v) = a.call(Method::DELETE, &one, json!({})).await;
    assert_eq!(status, 200, "{v}");
    let (_, r) = a.get("/api/reports?organizer=1").await;
    assert_eq!(r["links"], json!([]));
    assert_eq!(r["event"]["sold"], 6, "deleting a link keeps the orders");
}

#[tokio::test]
async fn every_person_chooses_their_own_tiles() {
    let s = start().await;
    let a = s.admin().await;
    let all = json!(["sold", "remaining", "comparison", "free", "open", "paid"]);
    let (_, r) = a.get("/api/reports?organizer=1").await;
    assert_eq!(r["tiles"], all);
    assert_eq!(r["available"], all);
    let tiles = "/api/reports/tiles";
    for wrong in [json!([]), json!(["sold", "cookies"])] {
        let (status, v) = a.call(Method::PUT, tiles, json!({"tiles": wrong})).await;
        assert_eq!(status, 400, "{v}");
    }
    let (status, v) = a
        .call(Method::PUT, tiles, json!({"tiles": ["open", "sold"]}))
        .await;
    assert_eq!(status, 200, "{v}");
    let (_, r) = a.get("/api/reports?organizer=1").await;
    // The tiles stay in the order the person put them in, all in the normal size.
    assert_eq!(r["tiles"], json!(["open", "sold"]));
    assert_eq!(r["wide"], json!([]));

    let (status, v) = a
        .call(
            Method::PUT,
            tiles,
            json!({"tiles": ["paid", "sold", "paid", "free"], "wide": ["sold", "open"]}),
        )
        .await;
    assert_eq!(status, 200, "{v}");
    let (_, r) = a.get("/api/reports?organizer=1").await;
    assert_eq!(r["tiles"], json!(["paid", "sold", "free"]));
    // Only a tile that is shown has a size.
    assert_eq!(r["wide"], json!(["sold"]));
    let (status, v) = a
        .call(
            Method::PUT,
            tiles,
            json!({"tiles": ["sold"], "wide": ["cookies"]}),
        )
        .await;
    assert_eq!(status, 400, "{v}");

    let kim = invited(
        &s,
        &a,
        "kim@example.test",
        &[group_id(&a, 1, "Nur Lesen").await],
    )
    .await;
    let (_, r) = kim.get("/api/reports?organizer=1").await;
    // No money for who may not see orders; another person's choice does not apply.
    assert_eq!(
        r["available"],
        json!(["sold", "remaining", "comparison", "free"])
    );
    assert_eq!(r["tiles"], r["available"]);
    assert_eq!(r["wide"], json!([]));
}

/// The subjects of everything received so far that is a weekly report.
fn reports(server: &MailServer) -> Vec<Mail> {
    let raw = server.received.lock().unwrap().clone();
    raw.iter()
        .map(|m| read_mail(m))
        .filter(|m| m.subject.starts_with("Wochenbericht"))
        .collect()
}

#[tokio::test]
async fn the_weekly_report_is_off_until_switched_on_and_is_sent_once_a_week() {
    let (s, server) = start_with_mail().await;
    let a = s.admin().await;
    let (_, now, ticket) = two_events(&s, &a).await;
    bought(&s, now, ticket, 2, "").await;
    let (_, r) = a.get("/api/reports?organizer=1").await;
    assert_eq!(r["weekly"], json!({"enabled": false, "configured": true}));
    let weekly = "/api/reports/weekly";
    let (status, v) = a
        .call(
            Method::PUT,
            weekly,
            json!({"organizer_id": 1, "enabled": true}),
        )
        .await;
    assert_eq!(status, 200, "{v}");
    // Nothing for the week in which it was switched on.
    tokio::time::sleep(Duration::from_secs(5)).await;
    assert_eq!(reports(&server).len(), 0);
    sql(&s, "UPDATE report_subscriptions SET week = 0").await;
    for _ in 0..150 {
        if !reports(&server).is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    tokio::time::sleep(Duration::from_secs(5)).await;
    let sent = reports(&server);
    assert_eq!(sent.len(), 1);
    let mail = &sent[0];
    assert!(mail.to.contains("admin@example.test"), "{}", mail.to);
    assert!(
        mail.subject.contains("Mein Veranstalter"),
        "{}",
        mail.subject
    );
    for text in [
        "Fachtag 2027",
        "2 von 120 Karten",
        "Fachtag 2026 hatte zur gleichen Zeit 2 Karten",
        "258,00 €",
        "/#/reports",
    ] {
        assert!(mail.text.contains(text), "{text}: {}", mail.text);
    }
    assert!(!mail.text.contains("Robin"), "no buyer data: {}", mail.text);

    let (status, v) = a
        .call(
            Method::PUT,
            weekly,
            json!({"organizer_id": 1, "enabled": false}),
        )
        .await;
    assert_eq!(status, 200, "{v}");
    let (_, r) = a.get("/api/reports?organizer=1").await;
    assert_eq!(r["weekly"]["enabled"], false);
}

#[tokio::test]
async fn an_assistant_reads_the_reports_like_the_interface() {
    let s = start().await;
    let a = s.admin().await;
    let (earlier, now, _) = two_events(&s, &a).await;
    let (_, made) = a
        .call(
            Method::POST,
            "/api/tokens",
            json!({"name": "assistant", "password": PASSWORD}),
        )
        .await;
    let token = made["token"].as_str().unwrap();
    let parsed = async |name: &str, args: Value| {
        let (ok, text) = s.tool(token, name, args).await;
        assert!(ok, "{name}: {text}");
        serde_json::from_str::<Value>(&text).unwrap()
    };
    let (_, web) = a.get("/api/reports?organizer=1").await;
    let v = parsed("report_read", json!({"organizer_id": 1})).await;
    assert_eq!(v, web);
    let v = parsed(
        "report_read",
        json!({"organizer_id": 1, "event_id": earlier}),
    )
    .await;
    assert_eq!(v["event"]["id"], earlier);
    let link = parsed(
        "campaign_link_create",
        json!({"event_id": now, "name": "Aushang"}),
    )
    .await;
    parsed(
        "campaign_link_rename",
        json!({"id": link["id"], "name": "Plakat"}),
    )
    .await;
    let v = parsed("report_read", json!({"organizer_id": 1, "event_id": now})).await;
    assert_eq!(v["links"][0]["name"], "Plakat");
    assert!(
        !s.tool(token, "campaign_link_delete", json!({"id": link["id"]}))
            .await
            .0
    );
    parsed(
        "campaign_link_delete",
        json!({"id": link["id"], "confirm": true}),
    )
    .await;
    parsed(
        "report_tiles_save",
        json!({"tiles": ["remaining", "sold"], "wide": ["remaining"]}),
    )
    .await;
    parsed(
        "report_weekly_set",
        json!({"organizer_id": 1, "enabled": true}),
    )
    .await;
    let v = parsed("report_read", json!({"organizer_id": 1})).await;
    assert_eq!(v["tiles"], json!(["remaining", "sold"]));
    assert_eq!(v["wide"], json!(["remaining"]));
    assert_eq!(v["weekly"], json!({"enabled": true, "configured": false}));
    assert_eq!(v["links"], json!([]));
}

async fn assistant_token(a: &Session) -> String {
    let body = json!({"name": "a", "password": PASSWORD});
    a.call(Method::POST, "/api/tokens", body).await.1["token"]
        .as_str()
        .unwrap()
        .to_string()
}

#[tokio::test]
async fn a_secret_event_is_only_reached_through_its_link() {
    let s = start().await;
    let a = s.admin().await;
    assert_eq!(a.save_shop(organizer_data()).await.0, 200);
    let mut event = fachtag(1);
    event["secret"] = json!(true);
    let id = a.call(Method::POST, "/api/events", event.clone()).await.1["id"]
        .as_u64()
        .unwrap();
    let path = format!("/api/events/{id}");
    let draft = a.get(&path).await.1;
    assert_eq!(draft["secret"], true, "{draft}");
    let link = draft["shop_link"].as_str().unwrap().to_string();
    let code = link.split_once("?code=").unwrap().1.to_string();
    assert!(code.len() >= 16, "{link}");
    assert!(link.contains(&format!("event/{id}?code=")), "{link}");
    // Saving again keeps the link that may have been handed out.
    assert_eq!(a.call(Method::PUT, &path, event.clone()).await.0, 200);
    assert_eq!(a.get(&path).await.1["shop_link"], link.as_str());
    let publish = format!("{path}/publish");
    assert_eq!(a.call(Method::POST, &publish, json!({})).await.0, 200);

    // Not on the shop's start page, and without the code it does not exist.
    let front = shop_get(&s, "/api/shop?organizer=1").await.1;
    assert_eq!(front["events"], json!([]), "{front}");
    let page = format!("/api/shop/events/{id}");
    assert_eq!(shop_get(&s, &page).await.0, 404);
    assert_eq!(shop_get(&s, &format!("{page}?code=wrong")).await.0, 404);
    let (status, shown) = shop_get(&s, &format!("{page}?code={code}")).await;
    assert_eq!(status, 200, "{shown}");
    assert_eq!(shown["name"], "Fachtag Herbst");

    // The same holds for an order.
    let ticket = shown["ticket_types"][0]["id"].as_u64().unwrap();
    assert_eq!(order(&s, buyer(id, ticket, 1)).await.0, 400);
    let mut with_code = buyer(id, ticket, 1);
    with_code["code"] = json!(code);
    let (status, v) = order(&s, with_code).await;
    assert_eq!(status, 201, "{v}");

    // A campaign link of a secret event leads in as well.
    let made = a
        .call(
            Method::POST,
            &format!("{path}/links"),
            json!({"name": "Brief"}),
        )
        .await
        .1;
    assert!(
        made["url"]
            .as_str()
            .unwrap()
            .contains(&format!("?code={code}&k=")),
        "{made}"
    );

    // The assistant creates one too and reads the link.
    let token = assistant_token(&a).await;
    let (ok, out) = s.tool(&token, "event_save", event).await;
    assert!(ok, "{out}");
    let other = serde_json::from_str::<Value>(&out).unwrap()["id"].clone();
    let (ok, out) = s.tool(&token, "event_read", json!({"id": other})).await;
    assert!(
        ok && out.contains("?code=") && !out.contains(&code),
        "{out}"
    );
}

#[tokio::test]
async fn an_early_price_applies_until_its_last_day() {
    let s = start().await;
    let a = s.admin().await;
    assert_eq!(a.save_shop(organizer_data()).await.0, 200);
    let mut event = fachtag(1);
    event["ticket_types"][0]["early_price_cents"] = json!(9900);
    // Both halves belong together, the early price is lower, and the day exists before the event.
    for (price, until) in [
        (json!(9900), json!("")),
        (Value::Null, json!("2099-06-30")),
        (json!(12900), json!("2099-06-30")),
        (json!(9900), json!("2099-02-30")),
        (json!(9900), json!("2099-09-19")),
    ] {
        let mut bad = event.clone();
        bad["ticket_types"][0]["early_price_cents"] = price.clone();
        bad["ticket_types"][0]["early_until"] = until.clone();
        let (status, v) = a.call(Method::POST, "/api/events", bad).await;
        assert_eq!(status, 400, "{price} {until}: {v}");
    }
    event["ticket_types"][0]["early_until"] = json!("2099-06-30");
    let id = a.call(Method::POST, "/api/events", event.clone()).await.1["id"]
        .as_u64()
        .unwrap();
    let path = format!("/api/events/{id}");
    let read = a.get(&path).await.1;
    assert_eq!(read["ticket_types"][0]["early_price_cents"], 9900, "{read}");
    assert_eq!(
        read["ticket_types"][0]["early_until"], "2099-06-30",
        "{read}"
    );
    let publish = format!("{path}/publish");
    assert_eq!(a.call(Method::POST, &publish, json!({})).await.0, 200);

    let shown = shop_get(&s, &format!("/api/shop/events/{id}")).await.1;
    let ticket = &shown["ticket_types"][0];
    assert_eq!(ticket["price_cents"], 9900, "{shown}");
    assert_eq!(ticket["regular_cents"], 12900, "{shown}");
    assert_eq!(ticket["early_until"], "2099-06-30", "{shown}");
    let front = shop_get(&s, "/api/shop?organizer=1").await.1;
    assert_eq!(front["events"][0]["from_cents"], 9900, "{front}");
    let ticket = ticket["id"].as_u64().unwrap();
    let (status, v) = order(&s, buyer(id, ticket, 2)).await;
    assert_eq!(status, 201, "{v}");
    let token = v["token"].as_str().unwrap();
    let paid = shop_get(&s, &format!("/api/shop/orders/{token}")).await.1;
    assert_eq!(paid["total_cents"], 19800, "{paid}");

    // After the last day the regular price counts. The day is moved back in the database.
    let mut db = MySqlConnection::connect(&s.db_url).await.unwrap();
    sqlx::query("UPDATE ticket_types SET early_until = '2000-01-01'")
        .execute(&mut db)
        .await
        .unwrap();
    let shown = shop_get(&s, &format!("/api/shop/events/{id}")).await.1;
    assert_eq!(shown["ticket_types"][0]["price_cents"], 12900, "{shown}");
    assert_eq!(
        shown["ticket_types"][0]["early_until"],
        Value::Null,
        "{shown}"
    );
    let (_, v) = order(&s, buyer(id, ticket, 1)).await;
    let token = v["token"].as_str().unwrap();
    let paid = shop_get(&s, &format!("/api/shop/orders/{token}")).await.1;
    assert_eq!(paid["total_cents"], 12900, "{paid}");
}

#[tokio::test]
async fn an_add_on_comes_only_with_a_normal_ticket() {
    let s = start().await;
    let a = s.admin().await;
    assert_eq!(a.save_shop(organizer_data()).await.0, 200);
    let mut event = fachtag(1);
    event["ticket_types"] = json!([
        {"name": "Vortrag Prophylaxe", "price_cents": 2000, "capacity": 50, "add_on": true},
    ]);
    // Nothing to add to.
    let (status, v) = a.call(Method::POST, "/api/events", event.clone()).await;
    assert_eq!(status, 400, "{v}");
    event["ticket_types"].as_array_mut().unwrap().insert(
        0,
        json!({"name": "Teilnahmekarte", "price_cents": 10000, "capacity": 100}),
    );
    let id = a.call(Method::POST, "/api/events", event.clone()).await.1["id"]
        .as_u64()
        .unwrap();
    let path = format!("/api/events/{id}");
    let read = a.get(&path).await.1;
    assert_eq!(read["ticket_types"][1]["add_on"], true, "{read}");
    assert_eq!(read["ticket_types"][0]["add_on"], false, "{read}");
    let publish = format!("{path}/publish");
    assert_eq!(a.call(Method::POST, &publish, json!({})).await.0, 200);
    // Places for the add-on are no places of the event.
    let list = a.get("/api/events?organizer=1").await.1;
    assert_eq!(list[0]["capacity"], 100, "{list}");

    let shown = shop_get(&s, &format!("/api/shop/events/{id}")).await.1;
    assert_eq!(shown["ticket_types"][1]["add_on"], true, "{shown}");
    let normal = shown["ticket_types"][0]["id"].as_u64().unwrap();
    let extra = shown["ticket_types"][1]["id"].as_u64().unwrap();
    let front = shop_get(&s, "/api/shop?organizer=1").await.1;
    assert_eq!(front["events"][0]["from_cents"], 10000, "{front}");

    let items = |normals: u32, extras: u32| {
        let mut body = buyer(id, normal, normals);
        body["items"] = json!([]);
        for (ticket, quantity) in [(normal, normals), (extra, extras)] {
            if quantity > 0 {
                body["items"]
                    .as_array_mut()
                    .unwrap()
                    .push(json!({"ticket_type_id": ticket, "quantity": quantity}));
            }
        }
        body
    };
    // Alone, or more often than there are normal tickets: refused.
    for body in [items(0, 1), items(1, 2)] {
        let (status, v) = order(&s, body).await;
        assert_eq!(status, 400, "{v}");
        assert!(
            v["error"].as_str().unwrap().contains("Vortrag Prophylaxe"),
            "{v}"
        );
    }
    let (status, v) = order(&s, items(2, 1)).await;
    assert_eq!(status, 201, "{v}");
    let first = v["token"].as_str().unwrap().to_string();
    // The list counts the event's tickets, not the add-ons.
    let list = a.get("/api/events?organizer=1").await.1;
    assert_eq!(list[0]["sold"], 2, "{list}");

    // Bought earlier: the link of that order counts, but only once per ticket.
    let later = |link: &str| {
        let mut body = items(0, 1);
        body["earlier_order"] = json!(link);
        body
    };
    assert_eq!(order(&s, later("nonsense")).await.0, 400);
    let (status, v) = order(&s, later(&format!("{}/#/shop/1/order/{first}", s.base))).await;
    assert_eq!(status, 201, "{v}");
    let (status, v) = order(&s, later(&first)).await;
    assert_eq!(status, 400, "{v}");

    // An order that has expired proves nothing.
    let (_, v) = order(&s, items(1, 0)).await;
    let second = v["token"].as_str().unwrap().to_string();
    let mut db = MySqlConnection::connect(&s.db_url).await.unwrap();
    sqlx::query("UPDATE orders SET status = 'expired' ORDER BY id DESC LIMIT 1")
        .execute(&mut db)
        .await
        .unwrap();
    assert_eq!(order(&s, later(&second)).await.0, 400);

    // The assistant sets the same.
    let token = assistant_token(&a).await;
    let (ok, out) = s.tool(&token, "event_save", event).await;
    assert!(ok, "{out}");
    let other = serde_json::from_str::<Value>(&out).unwrap()["id"].clone();
    let (ok, out) = s.tool(&token, "event_read", json!({"id": other})).await;
    assert!(ok && out.contains("\"add_on\":true"), "{out}");
}

#[tokio::test]
async fn a_signed_in_buyer_buys_an_add_on_for_an_earlier_ticket() {
    let (s, server) = start_with_mail().await;
    let a = s.admin().await;
    assert_eq!(a.save_shop(organizer_data()).await.0, 200);
    let mut event = fachtag(1);
    event["ticket_types"] = json!([
        {"name": "Teilnahmekarte", "price_cents": 10000},
        {"name": "Vortrag Prophylaxe", "price_cents": 2000, "add_on": true},
    ]);
    let id = a.call(Method::POST, "/api/events", event).await.1["id"]
        .as_u64()
        .unwrap();
    let publish = format!("/api/events/{id}/publish");
    assert_eq!(a.call(Method::POST, &publish, json!({})).await.0, 200);
    let shown = shop_get(&s, &format!("/api/shop/events/{id}")).await.1;
    let normal = shown["ticket_types"][0]["id"].as_u64().unwrap();
    let extra = shown["ticket_types"][1]["id"].as_u64().unwrap();
    // The normal ticket was bought as a guest with this address.
    let (status, v) = order(&s, buyer(id, normal, 1)).await;
    assert_eq!(status, 201, "{v}");

    let robin = signed_in_buyer(&s, &server, 1, "robin@example.test").await;
    let mut body = buyer(id, extra, 1);
    body["signed_in"] = json!(true);
    let (status, v) = robin.order(body.clone()).await;
    assert_eq!(status, 201, "{v}");
    let (status, v) = robin.order(body).await;
    assert_eq!(status, 400, "{v}");
}
