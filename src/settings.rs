//! Settings people change in the interface. The display name lives here and nowhere else.

use crate::accounts::{Actor, SETTINGS_MANAGE};
use crate::error::{Error, Result};
use sqlx::{MySqlConnection, MySqlPool};

/// Display name until someone changes it under "Einstellungen".
pub const DEFAULT_APP_NAME: &str = "Bestix";

pub async fn app_name(db: &MySqlPool) -> Result<String> {
    let stored: Option<String> =
        sqlx::query_scalar("SELECT value FROM settings WHERE name = 'app_name'")
            .fetch_optional(db)
            .await?;
    Ok(stored.unwrap_or_else(|| DEFAULT_APP_NAME.to_string()))
}

pub async fn set_app_name(db: &mut MySqlConnection, actor: &Actor, name: &str) -> Result<()> {
    actor.require(SETTINGS_MANAGE)?;
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 60 || name.chars().any(char::is_control) {
        return Err(Error::Invalid("Der Name braucht 1 bis 60 Zeichen.").at("app_name"));
    }
    sqlx::query("REPLACE INTO settings (name, value) VALUES ('app_name', ?)")
        .bind(name)
        .execute(db)
        .await?;
    Ok(())
}
