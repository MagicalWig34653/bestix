//! Settings people change in the interface. The display name lives here and nowhere else.

use crate::accounts::{Actor, SETTINGS_MANAGE, clean_name};
use crate::error::Result;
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
    let name = clean_name(name, 60).map_err(|e| e.at("app_name"))?;
    sqlx::query("REPLACE INTO settings (name, value) VALUES ('app_name', ?)")
        .bind(name)
        .execute(db)
        .await?;
    Ok(())
}
