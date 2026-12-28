//! Configuration from the environment. Everything an operator sets; everything else is in the settings table.

use crate::crypto::DataKey;
use crate::proxy::TrustedProxies;
use lettre::message::Mailbox;
use lettre::{AsyncSmtpTransport, Tokio1Executor};

#[derive(Clone)]
pub struct Config {
    pub database_url: String,
    pub listen: String,
    /// Public base address without trailing slash, used for links and the cookie's `Secure` flag.
    pub public_url: String,
    pub trusted_proxies: TrustedProxies,
    /// Encrypts buyer data. Given directly or as a file (container secret).
    pub data_key: DataKey,
    /// The mail server; without one nothing is sent.
    pub mail: Option<Mail>,
}

#[derive(Clone)]
pub struct Mail {
    pub transport: AsyncSmtpTransport<Tokio1Executor>,
    /// Sender address of every mail; replies go to the organizer.
    pub from: Mailbox,
}

impl Config {
    pub fn from_env() -> Result<Self, String> {
        let var = |name: &str| std::env::var(name).ok().filter(|v| !v.trim().is_empty());
        let database_url = database_url(&var)?;
        let public_url = var("BESTIX_PUBLIC_URL").ok_or("BESTIX_PUBLIC_URL is missing")?;
        let public_url = public_url.trim().trim_end_matches('/').to_string();
        if !(public_url.starts_with("http://") || public_url.starts_with("https://")) {
            return Err("BESTIX_PUBLIC_URL must start with http:// or https://".into());
        }
        let data_key = match var("BESTIX_DATA_KEY_FILE") {
            Some(file) => std::fs::read_to_string(file.trim())
                .map_err(|e| format!("cannot read BESTIX_DATA_KEY_FILE: {e}"))?,
            None => var("BESTIX_DATA_KEY").ok_or("BESTIX_DATA_KEY is missing")?,
        };
        let smtp = match var("BESTIX_SMTP_URL_FILE") {
            Some(file) => Some(
                std::fs::read_to_string(file.trim())
                    .map_err(|e| format!("cannot read BESTIX_SMTP_URL_FILE: {e}"))?,
            ),
            None => var("BESTIX_SMTP_URL"),
        };
        let mail = match smtp {
            Some(url) => Some(mail(url.trim(), var("BESTIX_MAIL_FROM"))?),
            None => None,
        };
        Ok(Self {
            mail,
            data_key: DataKey::parse(&data_key)?,
            database_url,
            listen: listen(),
            public_url,
            trusted_proxies: TrustedProxies::parse(
                &var("BESTIX_TRUSTED_PROXIES").unwrap_or_default(),
            )?,
        })
    }
}

/// Encrypted to any other machine; without encryption only to this one. The messages never repeat the URL, which
/// may hold a password.
fn mail(url: &str, from: Option<String>) -> Result<Mail, String> {
    let local = url
        .strip_prefix("smtp://")
        .map(|rest| rest.rsplit('@').next().unwrap_or_default())
        .is_some_and(|host| {
            ["localhost", "127.0.0.1", "[::1]"]
                .iter()
                .any(|name| host == *name || host.starts_with(&format!("{name}:")))
        });
    let encrypted = url.starts_with("smtps://") || url.contains("tls=required");
    if !local && !encrypted {
        return Err("BESTIX_SMTP_URL must be smtps://… or smtp://…?tls=required".into());
    }
    let transport = AsyncSmtpTransport::<Tokio1Executor>::from_url(url)
        .map_err(|_| "BESTIX_SMTP_URL cannot be read".to_string())?
        .timeout(Some(std::time::Duration::from_secs(30)))
        .build();
    let from = from
        .ok_or("BESTIX_MAIL_FROM is missing")?
        .trim()
        .parse()
        .map_err(|_| "BESTIX_MAIL_FROM is not an email address".to_string())?;
    Ok(Mail { transport, from })
}

/// `DATABASE_URL`, or built from `DB_HOST`, `DB_PORT`, `DB_NAME`, `DB_USER` and `DB_PASSWORD` or
/// `DB_PASSWORD_FILE` (container secret). The database is reached without TLS in that case.
fn database_url(var: &dyn Fn(&str) -> Option<String>) -> Result<String, String> {
    if let Some(url) = var("DATABASE_URL") {
        return Ok(url);
    }
    let host = var("DB_HOST").ok_or("DATABASE_URL or DB_HOST is missing")?;
    let password = match var("DB_PASSWORD_FILE") {
        Some(file) => std::fs::read_to_string(file.trim())
            .map_err(|e| format!("cannot read DB_PASSWORD_FILE: {e}"))?
            .trim_end_matches(['\r', '\n'])
            .to_string(),
        None => var("DB_PASSWORD").ok_or("DB_PASSWORD or DB_PASSWORD_FILE is missing")?,
    };
    Ok(format!(
        "mysql://{}:{}@{}:{}/{}?ssl-mode=disabled",
        escape(var("DB_USER").as_deref().unwrap_or("bestix")),
        escape(&password),
        host.trim(),
        var("DB_PORT").as_deref().unwrap_or("3306").trim(),
        escape(var("DB_NAME").as_deref().unwrap_or("bestix")),
    ))
}

/// Percent encoding for the user, password and database parts of a URL.
fn escape(value: &str) -> String {
    value
        .bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

pub fn listen() -> String {
    std::env::var("BESTIX_LISTEN")
        .ok()
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| "127.0.0.1:8080".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn url(pairs: &[(&str, &str)]) -> Result<String, String> {
        let map: HashMap<_, _> = pairs.iter().copied().collect();
        database_url(&|name| map.get(name).map(|v| v.to_string()))
    }

    #[test]
    fn mail_is_only_sent_unencrypted_to_this_machine() {
        let from = || Some("tickets@example.test".to_string());
        for good in [
            "smtp://127.0.0.1:25",
            "smtps://user:secret@mail.example.test",
            "smtp://user:secret@mail.example.test:587?tls=required",
        ] {
            assert!(mail(good, from()).is_ok(), "{good}");
        }
        for bad in [
            "smtp://mail.example.test",
            "smtp://localhost.example.test",
            "smtp://127.0.0.1@mail.example.test",
        ] {
            assert!(mail(bad, from()).is_err(), "{bad}");
        }
        assert!(mail("smtp://localhost", None).is_err());
    }

    #[test]
    fn database_url_wins_over_the_single_values() {
        assert_eq!(
            url(&[("DATABASE_URL", "mysql://a@b/c"), ("DB_HOST", "x")]).unwrap(),
            "mysql://a@b/c"
        );
    }

    #[test]
    fn database_url_is_built_from_host_and_password_file() {
        let file = std::env::temp_dir().join(format!("bestix-pw-{}", std::process::id()));
        std::fs::write(&file, "p@ss/w:rd %#?\n").unwrap();
        let built = url(&[
            ("DB_HOST", "db.example.test"),
            ("DB_PASSWORD_FILE", file.to_str().unwrap()),
        ]);
        std::fs::remove_file(&file).unwrap();
        assert_eq!(
            built.unwrap(),
            "mysql://bestix:p%40ss%2Fw%3Ard%20%25%23%3F@db.example.test:3306/bestix?ssl-mode=disabled"
        );
    }

    #[test]
    fn single_values_need_host_and_password() {
        assert!(url(&[]).unwrap_err().contains("DB_HOST"));
        assert!(
            url(&[("DB_HOST", "db")])
                .unwrap_err()
                .contains("DB_PASSWORD")
        );
    }
}
