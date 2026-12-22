//! Configuration from the environment. Everything an operator sets; everything else is in the settings table.

use crate::crypto::DataKey;
use crate::proxy::TrustedProxies;

#[derive(Clone)]
pub struct Config {
    pub database_url: String,
    pub listen: String,
    /// Public base address without trailing slash, used for links and the cookie's `Secure` flag.
    pub public_url: String,
    pub trusted_proxies: TrustedProxies,
    /// Encrypts buyer data. Given directly or as a file (container secret).
    pub data_key: DataKey,
}

impl Config {
    pub fn from_env() -> Result<Self, String> {
        let var = |name: &str| std::env::var(name).ok().filter(|v| !v.trim().is_empty());
        let database_url = var("DATABASE_URL").ok_or("DATABASE_URL is missing")?;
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
        Ok(Self {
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

pub fn listen() -> String {
    std::env::var("BESTIX_LISTEN")
        .ok()
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| "127.0.0.1:8080".into())
}
