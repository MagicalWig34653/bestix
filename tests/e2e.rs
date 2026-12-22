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

impl Service {
    /// Runs a command line subcommand against the same database.
    fn cli(&self, args: &[&str]) -> (bool, String) {
        let out = Command::new(BIN)
            .args(args)
            .env("DATABASE_URL", &self.db_url)
            .env("BESTIX_LISTEN", self.base.trim_start_matches("http://"))
            .env("BESTIX_PUBLIC_URL", &self.base)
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
    assert_eq!(a.me["rights"], json!(["settings.manage", "users.manage"]));
    let (code, status) = a.get("/api/status").await;
    assert_eq!(code, 200);
    assert_eq!(status["database"], true);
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
        .call(Method::POST, "/api/tokens", json!({"name": "assistant"}))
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
    assert_eq!(a.get("/api/groups").await.1.as_array().unwrap().len(), 1);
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
        .call(Method::POST, "/api/tokens", json!({"name": "laptop"}))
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
    assert!(s.tool(&token, "service_status", json!({})).await.0);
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
        .call(Method::POST, "/api/tokens", json!({"name": "phone"}))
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
async fn an_assistant_never_gets_success_for_a_value_of_the_wrong_kind() {
    let s = start().await;
    let a = s.admin().await;
    let (_, t) = a
        .call(Method::POST, "/api/tokens", json!({"name": "laptop"}))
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
    assert_eq!(admin.get("/api/status").await.1["database"], true);

    proxy.abort();
    let started = std::time::Instant::now();
    let (status, body) = admin.get("/api/status").await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");
    assert!(
        body["error"].as_str().unwrap().contains("Datenbank"),
        "{body}"
    );
    assert!(started.elapsed() < Duration::from_secs(10));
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
