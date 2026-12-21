//! Bestix: self-hosted base service. Domain logic lives in `accounts` and `settings` and is shared by the
//! web interface (`web`) and the assistant interface (`mcp`), so both follow the same rules.

pub mod accounts;
pub mod auth;
pub mod config;
pub mod error;
pub mod healthcheck;
pub mod mcp;
pub mod proxy;
pub mod settings;
pub mod web;

/// Version with the commit of the build (`BESTIX_REVISION` at compile time).
pub fn version() -> String {
    match option_env!("BESTIX_REVISION") {
        Some(r) => format!("{} ({})", env!("CARGO_PKG_VERSION"), &r[..r.len().min(7)]),
        None => env!("CARGO_PKG_VERSION").to_string(),
    }
}
