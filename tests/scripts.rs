//! Operating scripts against the rules of the service. Needs bash and git, no Docker.

use bestix::proxy::TrustedProxies;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const SCRIPTS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/deploy/compose");

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("bestix-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn settings(env_file: &Path, args: &[&str]) -> Output {
    settings_of("deploy/compose/settings.sh", env_file, args)
}

fn settings_of(script: &str, env_file: &Path, args: &[&str]) -> Output {
    Command::new("bash")
        .arg(format!("{}/{script}", env!("CARGO_MANIFEST_DIR")))
        .args(args)
        .env("BESTIX_ENV_FILE", env_file)
        .output()
        .unwrap()
}

const ENV: &str =
    "BESTIX_PUBLIC_URL=https://tickets.example.test\nBESTIX_PORT=8080\nBESTIX_TRUSTED_PROXIES=\n";

#[test]
fn settings_accepts_exactly_the_proxy_lists_the_service_accepts() {
    proxy_lists("deploy/compose/settings.sh", None, "proxies");
}

/// The Swarm script needs bash 4.4 or newer; macOS ships 3.2.
#[test]
fn swarm_settings_accepts_exactly_the_proxy_lists_the_service_accepts() {
    proxy_lists("deploy/swarm/settings.sh", Some("--env"), "swarm-proxies");
}

fn proxy_lists(script: &str, env_option: Option<&str>, name: &str) {
    let env = if script.contains("swarm") {
        format!("{ENV}DB_HOST=db.example.test\n")
    } else {
        ENV.to_string()
    };
    let env_file = scratch(name).join(".env");
    let lists = [
        "",
        "192.0.2.1",
        "192.0.2.1,192.0.2.2",
        " 192.0.2.1 , 192.0.2.2 ,",
        "0.0.0.0,255.255.255.255",
        "::",
        "::1",
        "2001:db8::",
        "2001:DB8::a:1",
        "2001:db8:0:0:0:0:0:1",
        "1:2:3:4:5:6:7::",
        "::ffff:192.0.2.1",
        "64:ff9b::192.0.2.1",
        "1:2:3:4:5:6:192.0.2.1",
        "192.0.2.1 192.0.2.2",
        "192.0.2.300",
        "192.0.2",
        "192.0.2.1.5",
        "192.0.2.01",
        "192.0.2.0/24",
        "192.0.2.1:80",
        "[::1]",
        "example.test",
        ":",
        ":::",
        "1::2::3",
        ":1::2",
        "1::2:",
        "12345::",
        "1:2:3:4:5:6:7",
        "1:2:3:4:5:6:7:8:9",
        "1:2:3:4::5:6:7:8",
        "192.0.2.1::",
        "1:2:3:4:5:6:7:192.0.2.1",
        "::192.0.2.300",
        "192.0.2.1;192.0.2.2",
    ];
    let run = |args: &[&str]| {
        let path = env_file.to_str().unwrap();
        let option: Vec<&str> = env_option.iter().flat_map(|o| [*o, path]).collect();
        settings_of(script, &env_file, &[&option[..], args].concat())
    };
    let mut wrong = Vec::new();
    for list in lists {
        let service = TrustedProxies::parse(list).is_ok();
        std::fs::write(&env_file, &env).unwrap();
        let set = run(&["--set", &format!("BESTIX_TRUSTED_PROXIES={list}")]);
        let saved = std::fs::read_to_string(&env_file).unwrap();
        if set.status.success() != service || (!service && saved != env) {
            wrong.push(format!("--set {list:?}: service accepts = {service}"));
        }
        // Edited by hand: --check has to judge the file the same way.
        std::fs::write(
            &env_file,
            env.replace("PROXIES=", &format!("PROXIES={list}")),
        )
        .unwrap();
        if run(&["--check"]).status.success() != service {
            wrong.push(format!("--check {list:?}: service accepts = {service}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn every_save_keeps_its_own_backup() {
    let dir = scratch("backups");
    let env_file = dir.join(".env");
    std::fs::write(&env_file, ENV).unwrap();
    for port in ["8081", "8082", "8083", "8084"] {
        let out = settings(&env_file, &["--set", &format!("BESTIX_PORT={port}")]);
        assert!(out.status.success());
    }
    let backups = std::fs::read_dir(&dir)
        .unwrap()
        .filter(|e| {
            let name = e.as_ref().unwrap().file_name();
            name.to_string_lossy().starts_with(".env.bak.")
        })
        .count();
    assert_eq!(backups, 4);
}

#[test]
fn refused_git_folder_is_reported() {
    let dir = scratch("owner");
    let git = Command::new("git")
        .args(["init", "-q", "-b", "deploy"])
        .arg(&dir)
        .status()
        .unwrap();
    assert!(git.success());
    std::fs::create_dir_all(dir.join("deploy/compose")).unwrap();
    std::fs::copy(
        format!("{SCRIPTS}/lib.sh"),
        dir.join("deploy/compose/lib.sh"),
    )
    .unwrap();
    let out = Command::new("bash")
        .args([
            "-c",
            "set -euo pipefail; source deploy/compose/lib.sh; sync_scripts",
        ])
        .current_dir(&dir)
        // Git's own test switch for "this folder belongs to someone else".
        .env("GIT_TEST_ASSUME_DIFFERENT_OWNER", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{err}");
    assert!(
        err.contains("Hinweis:") && err.contains("safe.directory"),
        "{err}"
    );
}

#[test]
fn a_data_key_is_created_once_and_then_kept() {
    let dir = std::env::temp_dir().join(format!("bestix-key-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let env = dir.join("env");
    std::fs::write(&env, "BESTIX_PORT=8080\nBESTIX_DATA_KEY=\n").unwrap();
    let run = || {
        let lib = format!("{}/deploy/compose/lib.sh", env!("CARGO_MANIFEST_DIR"));
        let out = Command::new("bash")
            .args([
                "-c",
                "set -euo pipefail; source \"$0\"; ensure_data_key",
                &lib,
            ])
            .env("BESTIX_ENV_FILE", &env)
            .output()
            .unwrap();
        assert!(out.status.success());
        std::fs::read_to_string(&env).unwrap()
    };
    let first = run();
    let key = first
        .lines()
        .find_map(|l| l.strip_prefix("BESTIX_DATA_KEY="))
        .unwrap();
    assert!(bestix::crypto::DataKey::parse(key).is_ok(), "{first}");
    assert_eq!(run(), first);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A registry as the image workflow leaves it (`latest` and `sha-<commit>`), served by a fake `curl`.
const FAKE_REGISTRY: &str = r#"#!/bin/sh
url=""; head=0
for a in "$@"; do case "$a" in -*I*) head=1 ;; https://*) url="$a" ;; esac; done
[ -z "$REGISTRY_DOWN" ] || { echo "curl: (6) Could not resolve host: ghcr.io" >&2; exit 6; }
case "$url" in
  *token*) echo '{"token":"t"}' ;;
  */manifests/latest|*/manifests/sha-abc1234)
    if [ $head = 1 ]; then printf 'docker-content-digest: sha256:1111\r\n'; else echo '{"config":{"digest":"sha256:2222"}}'; fi ;;
  */blobs/*) echo '{"config":{"Labels":{"org.opencontainers.image.revision":"abc1234def"}}}' ;;
  *) echo "curl: (22) The requested URL returned error: 404" >&2; exit 22 ;;
esac
"#;

fn swarm_dry_run(name: &str, env_extra: &str, args: &[&str], down: bool) -> (bool, String) {
    use std::os::unix::fs::PermissionsExt;
    let dir = scratch(name);
    let curl = dir.join("curl");
    std::fs::write(&curl, FAKE_REGISTRY).unwrap();
    std::fs::set_permissions(&curl, std::fs::Permissions::from_mode(0o755)).unwrap();
    let env_file = dir.join(".env");
    std::fs::write(
        &env_file,
        format!("{ENV}DB_HOST=db.example.test\nDB_PORT=3306\nDB_NAME=bestix\nDB_USER=bestix\n{env_extra}"),
    )
    .unwrap();
    let out = Command::new("bash")
        .arg(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/deploy/swarm/update.sh"
        ))
        .args(["--dry-run", "--env-file"])
        .arg(&env_file)
        .args(args)
        .env(
            "PATH",
            format!("{}:{}", dir.display(), std::env::var("PATH").unwrap()),
        )
        .env("REGISTRY_DOWN", if down { "1" } else { "" })
        .output()
        .unwrap();
    let text = [out.stdout, out.stderr].concat();
    (out.status.success(), String::from_utf8(text).unwrap())
}

#[test]
fn swarm_update_finds_the_newest_published_state_without_a_tag() {
    let (ok, out) = swarm_dry_run("swarm-newest", "BESTIX_IMAGE_TAG=sha-0000001\n", &[], false);
    assert!(ok, "{out}");
    assert!(out.contains("bestix:sha-abc1234"), "{out}");
}

#[test]
fn swarm_update_says_why_the_search_failed() {
    let (ok, out) = swarm_dry_run("swarm-offline", "BESTIX_IMAGE_TAG=sha-0000001\n", &[], true);
    assert!(!ok, "{out}");
    assert!(out.contains("Could not resolve host"), "{out}");
    assert!(out.contains("Fehler:") && out.contains("--tag"), "{out}");
}

#[test]
fn swarm_rollback_goes_to_the_recorded_previous_state() {
    let env = "BESTIX_IMAGE_TAG=sha-abc1234\nBESTIX_PREVIOUS_TAG=sha-0000001\n";
    let (ok, out) = swarm_dry_run("swarm-rollback", env, &["--rollback"], false);
    assert!(ok, "{out}");
    assert!(out.contains("bestix:sha-0000001"), "{out}");
    let env = "BESTIX_IMAGE_TAG=sha-abc1234\n";
    let (ok, out) = swarm_dry_run("swarm-no-previous", env, &["--rollback"], false);
    assert!(
        !ok && out.contains("kein vorheriger Stand bekannt"),
        "{out}"
    );
}

/// Linux hands out the ports from 32768 on to outgoing connections; a service that picks one of them to listen on
/// can find it taken, and the browser run fails with „Address already in use“.
#[test]
fn the_browser_run_listens_below_the_ports_of_outgoing_connections() {
    let script = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/scripts/e2e.sh"));
    let script = script.unwrap();
    let choice = script.lines().find(|l| l.starts_with("port=")).unwrap();
    // The mail server of the run listens one port higher.
    let check = format!(
        "for i in {{1..2000}}; do {choice}\n[ $((port + 1)) -lt 32768 ] || {{ echo $port; exit 1; }}; done"
    );
    let out = Command::new("bash")
        .args(["-c", &check])
        .env_remove("E2E_PORT")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "port {}",
        String::from_utf8_lossy(&out.stdout)
    );
}
