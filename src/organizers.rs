//! Organizers. They are created by whoever runs the server (no self registration); each gets the standard
//! roles, which are ordinary groups scoped to that organizer.

use crate::accounts::{
    self, Actor, EVENTS_MANAGE, EVENTS_VIEW, ORDERS_VIEW, ORGANIZER_RIGHTS, PAYMENTS_MANAGE,
    SETTINGS_MANAGE,
};
use crate::error::{Error, Result};
use serde::Serialize;
use sqlx::{MySqlConnection, MySqlPool, Row};

/// Standard roles (names are shown to people, hence German). The same as in migration 0002.
const ROLES: &[(&str, &[&str])] = &[
    ("Inhaber", ORGANIZER_RIGHTS),
    (
        "Veranstaltungsleitung",
        &[EVENTS_VIEW, EVENTS_MANAGE, ORDERS_VIEW],
    ),
    ("Buchhaltung", &[EVENTS_VIEW, ORDERS_VIEW, PAYMENTS_MANAGE]),
    ("Nur Lesen", &[EVENTS_VIEW]),
];

#[derive(Serialize)]
pub struct Organizer {
    pub id: u64,
    pub name: String,
    /// What the person may do here.
    pub rights: Vec<&'static str>,
}

fn clean_name(name: &str) -> Result<&str> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 100 || name.chars().any(char::is_control) {
        return Err(Error::Invalid(
            "Bitte geben Sie einen Namen mit höchstens 100 Zeichen an.",
        ));
    }
    Ok(name)
}

fn taken(e: sqlx::Error) -> Error {
    match e.as_database_error() {
        Some(d) if d.is_unique_violation() => {
            Error::Invalid("Einen Veranstalter mit diesem Namen gibt es schon.")
        }
        _ => e.into(),
    }
}

pub async fn create(db: &MySqlPool, name: &str) -> Result<u64> {
    let name = clean_name(name)?;
    let mut tx = db.begin().await?;
    let id = sqlx::query("INSERT INTO organizers (name) VALUES (?)")
        .bind(name)
        .execute(&mut *tx)
        .await
        .map_err(taken)?
        .last_insert_id();
    for (role, rights) in ROLES {
        let group = sqlx::query("INSERT INTO user_groups (name, organizer_id) VALUES (?, ?)")
            .bind(role)
            .bind(id)
            .execute(&mut *tx)
            .await?
            .last_insert_id();
        for right in *rights {
            sqlx::query("INSERT INTO user_group_rights (group_id, right_name) VALUES (?, ?)")
                .bind(group)
                .bind(right)
                .execute(&mut *tx)
                .await?;
        }
    }
    tx.commit().await?;
    Ok(id)
}

/// The organizers in which the person may do something, also if only for single events.
pub async fn visible(db: &MySqlPool, actor: &Actor) -> Result<Vec<Organizer>> {
    let rows = sqlx::query("SELECT id, name FROM organizers ORDER BY name")
        .fetch_all(db)
        .await?;
    let mut out = Vec::new();
    for row in rows {
        let id: u64 = row.try_get(0)?;
        let rights = actor.rights_within(id);
        if !rights.is_empty() {
            out.push(Organizer {
                id,
                name: row.try_get(1)?,
                rights,
            });
        }
    }
    Ok(out)
}

pub async fn rename(db: &mut MySqlConnection, actor: &Actor, id: u64, name: &str) -> Result<()> {
    actor.require(SETTINGS_MANAGE)?;
    let name = clean_name(name).map_err(|e| e.at("name"))?;
    let exists: Option<u64> = sqlx::query_scalar("SELECT id FROM organizers WHERE id = ?")
        .bind(id)
        .fetch_optional(&mut *db)
        .await?;
    exists.ok_or(Error::NotFound)?;
    sqlx::query("UPDATE organizers SET name = ? WHERE id = ?")
        .bind(name)
        .bind(id)
        .execute(&mut *db)
        .await
        .map_err(|e| taken(e).at("name"))?;
    Ok(())
}

/// All organizers, for choosing where a group applies.
pub async fn all(db: &MySqlPool, actor: &Actor) -> Result<Vec<(u64, String)>> {
    actor.require(accounts::USERS_MANAGE)?;
    Ok(
        sqlx::query_as("SELECT id, name FROM organizers ORDER BY name")
            .fetch_all(db)
            .await?,
    )
}
