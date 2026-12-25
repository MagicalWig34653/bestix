//! Passwords (Argon2id), secrets for cookies, links and tokens, sessions and the login brake.
//! Structure follows newsletter-rs (MIT, see NOTICE).

use crate::error::{Error, Result};
use argon2::Argon2;
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use rand::RngCore;
use sha2::{Digest, Sha256};
use sqlx::{MySqlPool, Row};

pub const MIN_PASSWORD: usize = 10;

/// 32 random bytes, URL safe (43 characters).
pub fn secret() -> String {
    let mut b = [0u8; 32];
    rand::rng().fill_bytes(&mut b);
    URL_SAFE_NO_PAD.encode(b)
}

/// What is stored of a secret.
pub fn digest(secret: &str) -> String {
    Sha256::digest(secret.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn hash(password: &str) -> Option<String> {
    let mut salt = [0u8; 16];
    rand::rng().fill_bytes(&mut salt);
    let salt = SaltString::encode_b64(&salt).ok()?;
    Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .ok()
        .map(|h| h.to_string())
}

pub async fn hash_password(password: &str) -> Result<String> {
    if password.chars().count() < MIN_PASSWORD {
        return Err(Error::Invalid(
            "Das Passwort braucht mindestens 10 Zeichen.",
        ));
    }
    if password.len() > 1000 {
        return Err(Error::Invalid("Das Passwort ist zu lang."));
    }
    let password = password.to_string();
    tokio::task::spawn_blocking(move || hash(&password))
        .await
        .ok()
        .flatten()
        .ok_or(Error::Invalid("Das Passwort ließ sich nicht speichern."))
}

/// Takes the same time whether or not there is a stored hash.
pub async fn verify_password(password: &str, stored: Option<String>) -> bool {
    let password = password.to_string();
    tokio::task::spawn_blocking(move || match stored {
        Some(s) => PasswordHash::new(&s).is_ok_and(|h| {
            Argon2::default()
                .verify_password(password.as_bytes(), &h)
                .is_ok()
        }),
        None => {
            let _ = hash(&password);
            false
        }
    })
    .await
    .unwrap_or(false)
}

/// New session; returns (cookie value, CSRF token).
pub async fn start_session(db: &MySqlPool, user_id: u64) -> Result<(String, String)> {
    let (token, csrf) = (secret(), secret());
    sqlx::query("DELETE FROM sessions WHERE expires_at < UTC_TIMESTAMP() OR last_seen < UTC_TIMESTAMP() - INTERVAL 1 DAY")
        .execute(db)
        .await?;
    sqlx::query(
        "INSERT INTO sessions (token_hash, user_id, csrf, last_seen, expires_at) \
         VALUES (?, ?, ?, UTC_TIMESTAMP(), UTC_TIMESTAMP() + INTERVAL 30 DAY)",
    )
    .bind(digest(&token))
    .bind(user_id)
    .bind(&csrf)
    .execute(db)
    .await?;
    Ok((token, csrf))
}

/// (user id, CSRF token) of a live session of an active person; ends after a day without use.
pub async fn session(db: &MySqlPool, token: &str) -> Result<(u64, String)> {
    let hash = digest(token);
    let row = sqlx::query(
        "SELECT s.user_id, s.csrf FROM sessions s JOIN users u ON u.id = s.user_id \
         WHERE s.token_hash = ? AND NOT u.disabled AND s.expires_at > UTC_TIMESTAMP() \
         AND s.last_seen > UTC_TIMESTAMP() - INTERVAL 1 DAY",
    )
    .bind(&hash)
    .fetch_optional(db)
    .await?
    .ok_or(Error::NotSignedIn)?;
    sqlx::query("UPDATE sessions SET last_seen = UTC_TIMESTAMP() WHERE token_hash = ?")
        .bind(&hash)
        .execute(db)
        .await?;
    Ok((row.try_get(0)?, row.try_get(1)?))
}

/// Owner of an access token.
pub async fn token_user(db: &MySqlPool, token: &str) -> Result<u64> {
    let hash = digest(token);
    // An access key, or the current access token of an OAuth connection.
    let row = sqlx::query(
        "SELECT t.id, t.user_id FROM api_tokens t JOIN users u ON u.id = t.user_id \
         WHERE NOT u.disabled AND t.id IN (SELECT id FROM api_tokens WHERE token_hash = ? \
         UNION ALL SELECT token_id FROM oauth_grants WHERE access_hash = ? AND access_expires_at > UTC_TIMESTAMP())",
    )
    .bind(&hash)
    .bind(&hash)
    .fetch_optional(db)
    .await?
    .ok_or(Error::NotSignedIn)?;
    sqlx::query("UPDATE api_tokens SET last_used_at = UTC_TIMESTAMP() WHERE id = ?")
        .bind(row.try_get::<u64, _>(0)?)
        .execute(db)
        .await?;
    Ok(row.try_get(1)?)
}

/// Login brake, shared by all replicas through the database: 10 failures per address and account, 100 per
/// address, in 15 minutes. Keyed by address as well, so a stranger cannot lock the owner out.
pub mod brake {
    use super::digest;
    use crate::error::{Error, Result};
    use sqlx::MySqlPool;

    /// Spelled like the account lookup reads it: spaces around the address and its case do not matter.
    fn pair(ip: &str, email: &str) -> String {
        digest(&format!("{ip} {}", email.trim().to_lowercase()))
    }

    /// An IPv6 client owns a whole /64, so that counts as one address.
    pub(crate) fn network(ip: &str) -> String {
        match ip.parse::<std::net::Ipv6Addr>() {
            Ok(v6) if v6.to_ipv4_mapped().is_none() => {
                let s = v6.segments();
                format!("{:x}:{:x}:{:x}:{:x}::/64", s[0], s[1], s[2], s[3])
            }
            _ => ip.to_owned(),
        }
    }

    /// Counts the attempt before the password is checked, so parallel guesses cannot slip through.
    pub async fn attempt(db: &MySqlPool, ip: &str, email: &str) -> Result<()> {
        let ip = &network(ip);
        sqlx::query(
            "DELETE FROM login_attempts WHERE attempted < UTC_TIMESTAMP() - INTERVAL 15 MINUTE",
        )
        .execute(db)
        .await?;
        let keys = [(pair(ip, email), 10i64), (digest(ip), 100)];
        let mut ids = Vec::new();
        for (key, _) in &keys {
            let done = sqlx::query(
                "INSERT INTO login_attempts (key_hash, attempted) VALUES (?, UTC_TIMESTAMP())",
            )
            .bind(key)
            .execute(db)
            .await?;
            ids.push(done.last_insert_id());
        }
        for (key, limit) in &keys {
            let count: i64 =
                sqlx::query_scalar("SELECT COUNT(*) FROM login_attempts WHERE key_hash = ?")
                    .bind(key)
                    .fetch_one(db)
                    .await?;
            if count > *limit {
                // A refused attempt does not extend the wait.
                for id in ids {
                    sqlx::query("DELETE FROM login_attempts WHERE id = ?")
                        .bind(id)
                        .execute(db)
                        .await?;
                }
                return Err(Error::TooManyAttempts);
            }
        }
        Ok(())
    }

    pub async fn succeeded(db: &MySqlPool, ip: &str, email: &str) -> Result<()> {
        let ip = &network(ip);
        sqlx::query("DELETE FROM login_attempts WHERE key_hash = ?")
            .bind(pair(ip, email))
            .execute(db)
            .await?;
        // A successful sign-in does not count against the address either.
        sqlx::query("DELETE FROM login_attempts WHERE key_hash = ? ORDER BY id DESC LIMIT 1")
            .bind(digest(ip))
            .execute(db)
            .await?;
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_ipv6_network_counts_as_one_address() {
        assert_eq!(
            brake::network("2001:db8:1:2::1"),
            brake::network("2001:db8:1:2:ffff::9")
        );
        assert_ne!(
            brake::network("2001:db8:1:2::1"),
            brake::network("2001:db8:1:3::1")
        );
        assert_eq!(brake::network("192.0.2.7"), "192.0.2.7");
        assert_eq!(brake::network("::ffff:192.0.2.7"), "::ffff:192.0.2.7");
    }

    #[tokio::test]
    async fn passwords_round_trip() {
        let h = hash_password("long enough pw").await.unwrap();
        assert!(verify_password("long enough pw", Some(h.clone())).await);
        assert!(!verify_password("something else", Some(h)).await);
        assert!(!verify_password("long enough pw", None).await);
        assert!(hash_password("short").await.is_err());
    }
}
