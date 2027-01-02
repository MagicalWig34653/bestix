//! Organizers. They are created by whoever runs the server (no self registration); each gets the standard
//! roles, which are ordinary groups scoped to that organizer.

use crate::accounts::{
    self, Actor, DESIGN_MANAGE, EVENTS_MANAGE, EVENTS_VIEW, ORDERS_VIEW, ORGANIZER_RIGHTS,
    PAYMENTS_MANAGE, SETTINGS_MANAGE, clean_name,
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
    ("Gestaltung", &[EVENTS_VIEW, DESIGN_MANAGE]),
    ("Nur Lesen", &[EVENTS_VIEW]),
];

#[derive(Serialize)]
pub struct Organizer {
    pub id: u64,
    pub name: String,
    /// What the person may do here.
    pub rights: Vec<&'static str>,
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
    let name = clean_name(name, 100)?;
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

/// A layout of invoice numbers: `{number}` or `{number:4}` once, `{year}` at most once, and plain text. The
/// running number never touches a digit, so it can be read back from the invoice number.
fn check_invoice_format(format: &str) -> Result<()> {
    let refused = Error::Invalid(
        "So geht der Aufbau nicht: höchstens 40 Zeichen, genau einmal {number} oder {number:4}, höchstens \
         einmal {year}, sonst nur Buchstaben, Ziffern, Leerzeichen und - _ / . – direkt neben der laufenden \
         Nummer weder eine Ziffer noch {year}.",
    );
    let plain = |text: &str| {
        text.chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_/. ".contains(c))
    };
    let Some((before, rest)) = format.split_once("{number") else {
        return Err(refused);
    };
    let Some((width, after)) = rest.split_once('}') else {
        return Err(refused);
    };
    let width_ok = width.is_empty()
        || width
            .strip_prefix(':')
            .and_then(|w| w.parse::<u8>().ok())
            .is_some_and(|w| (1..=12).contains(&w));
    // The year stands for the digits it will become.
    let (before, after) = (
        before.replacen("{year}", "0", 1),
        after.replacen("{year}", "0", 1),
    );
    let years = format.matches("{year}").count();
    if format.len() > 40
        || !width_ok
        || years > 1
        || !plain(&before)
        || !plain(&after)
        || before.ends_with(|c: char| c.is_ascii_digit())
        || after.starts_with(|c: char| c.is_ascii_digit())
    {
        return Err(refused);
    }
    Ok(())
}

/// How the invoice numbers of an organizer look. Fixed with the first invoice: a later change could repeat a
/// number or start counting again.
pub async fn set_invoice_format(db: &MySqlPool, name: &str, format: &str) -> Result<()> {
    check_invoice_format(format)?;
    let mut tx = db.begin().await?;
    let id: u64 = sqlx::query_scalar("SELECT id FROM organizers WHERE name = ? FOR UPDATE")
        .bind(name)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Error::Invalid(
            "Einen Veranstalter mit diesem Namen gibt es nicht.",
        ))?;
    let issued: Option<u64> =
        sqlx::query_scalar("SELECT id FROM invoices WHERE organizer_id = ? LIMIT 1")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?;
    if issued.is_some() {
        return Err(Error::Invalid(
            "Der Aufbau lässt sich nur vor der ersten Rechnung ändern.",
        ));
    }
    sqlx::query("UPDATE organizers SET invoice_format = ? WHERE id = ?")
        .bind(format)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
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
    let name = clean_name(name, 100).map_err(|e| e.at("name"))?;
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
