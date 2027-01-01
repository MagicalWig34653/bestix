//! Bestix: self-hosted base service. Domain logic lives in `accounts` and `settings` and is shared by the
//! web interface (`web`) and the assistant interface (`mcp`), so both follow the same rules.

pub mod accounts;
pub mod auth;
pub mod config;
pub mod crypto;
pub mod customer_groups;
pub mod customers;
pub mod documents;
pub mod einvoice;
pub mod error;
pub mod events;
pub mod healthcheck;
pub mod invoices;
pub mod layout;
pub mod mail_text;
pub mod mails;
pub mod mcp;
pub mod oauth;
pub mod orders;
pub mod organizers;
pub mod passkeys;
pub mod payments;
pub mod proxy;
pub mod render;
pub mod reports;
pub mod settings;
pub mod shop;
pub mod statement;
pub mod tickets;
pub mod web;

/// Brings the database to the current schema. Safe to call from every replica at once.
pub async fn migrate(db: &sqlx::MySqlPool) -> Result<(), sqlx::migrate::MigrateError> {
    // A rolled back program must start on a database a newer one has already migrated.
    let mut migrator = sqlx::migrate!();
    migrator.set_ignore_missing(true);
    migrator.run(db).await
}

/// Version with the commit of the build (`BESTIX_REVISION` at compile time).
pub fn version() -> String {
    match option_env!("BESTIX_REVISION") {
        Some(r) => format!("{} ({})", env!("CARGO_PKG_VERSION"), &r[..r.len().min(7)]),
        None => env!("CARGO_PKG_VERSION").to_string(),
    }
}
