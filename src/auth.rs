//! Passwords (Argon2id), secrets for cookies, links and tokens, sessions and the login brake.
//! Structure follows newsletter-rs (MIT, see NOTICE).

use crate::error::{Error, Result};
use argon2::Argon2;
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use rand::RngCore;
use sha2::{Digest, Sha256};
use sqlx::{MySqlPool, Row};
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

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
    let row = sqlx::query(
        "SELECT t.user_id FROM api_tokens t JOIN users u ON u.id = t.user_id WHERE t.token_hash = ? AND NOT u.disabled",
    )
    .bind(&hash)
    .fetch_optional(db)
    .await?
    .ok_or(Error::NotSignedIn)?;
    sqlx::query("UPDATE api_tokens SET last_used_at = UTC_TIMESTAMP() WHERE token_hash = ?")
        .bind(&hash)
        .execute(db)
        .await?;
    Ok(row.try_get(0)?)
}

/// Login brake in memory: 10 failures per address and account, 100 per address, in 15 minutes.
/// Keyed by address as well, so a stranger cannot lock the owner out.
#[derive(Default)]
pub struct Throttle(Mutex<HashMap<String, Vec<Instant>>>);

const WINDOW: Duration = Duration::from_secs(15 * 60);

impl Throttle {
    /// Counts the attempt before the password is checked, so parallel guesses cannot slip through.
    pub fn attempt(&self, ip: &str, email: &str) -> Result<()> {
        let mut map = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        map.retain(|_, times| {
            times.retain(|t| now.duration_since(*t) < WINDOW);
            !times.is_empty()
        });
        let pair = Self::pair(ip, email);
        let blocked = map.get(&pair).is_some_and(|t| t.len() >= 10)
            || map.get(ip).is_some_and(|t| t.len() >= 100);
        if blocked {
            return Err(Error::TooManyAttempts);
        }
        map.entry(pair).or_default().push(now);
        map.entry(ip.to_string()).or_default().push(now);
        Ok(())
    }

    pub fn succeeded(&self, ip: &str, email: &str) {
        let mut map = self.0.lock().unwrap_or_else(|e| e.into_inner());
        map.remove(&Self::pair(ip, email));
    }

    /// Spelled like the account lookup reads it: spaces around the address and its case do not matter.
    fn pair(ip: &str, email: &str) -> String {
        format!("{ip} {}", email.trim().to_lowercase())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brake_is_per_address_and_account() {
        let t = Throttle::default();
        for _ in 0..10 {
            t.attempt("a", "x@example.test").unwrap();
        }
        assert!(t.attempt("a", "X@example.test").is_err());
        assert!(t.attempt("b", "x@example.test").is_ok());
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
