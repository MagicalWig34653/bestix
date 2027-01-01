//! People, groups, rights, password links and access tokens. Every change goes through these functions,
//! from the web interface, from MCP and from the command line, so the rules hold everywhere:
//! nobody hands out or touches more rights than they have, nobody locks themselves out, and at least one
//! active person can always manage people.

use crate::auth::{self, digest, secret};
use crate::error::{Error, Result};
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::{MySqlConnection, MySqlPool, Row};
use std::collections::BTreeSet;

pub const USERS_MANAGE: &str = "users.manage";
pub const SETTINGS_MANAGE: &str = "settings.manage";

pub const EVENTS_VIEW: &str = "events.view";
pub const EVENTS_MANAGE: &str = "events.manage";
pub const ORDERS_VIEW: &str = "orders.view";
pub const PAYMENTS_MANAGE: &str = "payments.manage";
pub const CUSTOMERS_MANAGE: &str = "customers.manage";
pub const DESIGN_MANAGE: &str = "design.manage";

/// All rights with their label for people.
pub const RIGHTS: &[(&str, &str)] = &[
    (USERS_MANAGE, "Team und Gruppen verwalten"),
    (SETTINGS_MANAGE, "Einstellungen ändern"),
    (EVENTS_VIEW, "Veranstaltungen ansehen"),
    (EVENTS_MANAGE, "Veranstaltungen und Karten verwalten"),
    (ORDERS_VIEW, "Bestellungen ansehen"),
    (PAYMENTS_MANAGE, "Zahlungen, Rechnungen und Storno"),
    (CUSTOMERS_MANAGE, "Kundengruppen und ihre Preise verwalten"),
    (DESIGN_MANAGE, "Dokumente gestalten"),
];

/// All rights as a group is put together from them, for the interface and the assistant.
pub fn right_list() -> Value {
    RIGHTS
        .iter()
        .map(|(id, label)| json!({"id": id, "label": label, "organizer": ORGANIZER_RIGHTS.contains(id)}))
        .collect()
}

/// The rights a role of one organizer may carry; the others concern the whole system.
pub const ORGANIZER_RIGHTS: &[&str] = &[
    EVENTS_VIEW,
    EVENTS_MANAGE,
    ORDERS_VIEW,
    PAYMENTS_MANAGE,
    CUSTOMERS_MANAGE,
    DESIGN_MANAGE,
];

const NO_RIGHT: &str = "Dafür fehlt Ihnen das Recht. Wer das Team verwaltet, kann es vergeben.";

const TOO_MUCH: &str = "Dafür brauchen Sie selbst mindestens dieselben Rechte.";
const OWN_RIGHT: &str =
    "Das geht nicht: Sie würden sich selbst das Recht nehmen, das Team zu verwalten.";
const LAST_MANAGER: &str =
    "Das geht nicht: Mindestens eine aktive Person muss das Team verwalten können.";

/// The person on whose behalf something happens.
#[derive(Debug, Clone)]
pub struct Actor {
    pub user_id: u64,
    /// Rights from groups without organizer: they hold everywhere.
    pub rights: BTreeSet<String>,
    /// Rights from roles of one organizer, or of one of its events.
    pub grants: Vec<Grant>,
}

#[derive(Debug, Clone)]
pub struct Grant {
    pub organizer_id: u64,
    pub event_id: Option<u64>,
    pub right: String,
}

impl Actor {
    pub fn require(&self, right: &str) -> Result<()> {
        if self.rights.contains(right) {
            Ok(())
        } else {
            Err(Error::Forbidden(NO_RIGHT))
        }
    }

    /// Whether the right holds for this organizer, and for this event if one is named.
    pub fn may(&self, organizer_id: u64, event_id: Option<u64>, right: &str) -> bool {
        self.rights.contains(right)
            || self.grants.iter().any(|g| {
                g.organizer_id == organizer_id
                    && g.right == right
                    && (g.event_id.is_none() || g.event_id == event_id)
            })
    }

    pub fn require_in(&self, organizer_id: u64, event_id: Option<u64>, right: &str) -> Result<()> {
        if self.may(organizer_id, event_id, right) {
            Ok(())
        } else {
            Err(Error::Forbidden(NO_RIGHT))
        }
    }

    /// The organizer rights held anywhere within this organizer, also for single events.
    pub fn rights_within(&self, organizer_id: u64) -> Vec<&'static str> {
        ORGANIZER_RIGHTS
            .iter()
            .copied()
            .filter(|right| {
                self.rights.contains(*right)
                    || self
                        .grants
                        .iter()
                        .any(|g| g.organizer_id == organizer_id && g.right == *right)
            })
            .collect()
    }

    /// Whether the right is held at all, for showing what a person can reach.
    pub fn has_anywhere(&self, right: &str) -> bool {
        self.rights.contains(right) || self.grants.iter().any(|g| g.right == right)
    }

    /// Nobody hands out or takes away more than they have, in the place where it applies.
    fn covers(&self, scope: Scope, rights: &BTreeSet<String>) -> Result<()> {
        let held = rights.iter().all(|right| match scope.0 {
            Some(organizer) => self.may(organizer, scope.1, right),
            None => self.rights.contains(right),
        });
        if held {
            Ok(())
        } else {
            Err(Error::Forbidden(TOO_MUCH))
        }
    }
}

/// (organizer, event) a group applies to.
type Scope = (Option<u64>, Option<u64>);

#[derive(Serialize)]
pub struct User {
    pub id: u64,
    pub email: String,
    pub name: String,
    pub disabled: bool,
    /// Whether the person has chosen a password yet.
    pub has_password: bool,
    pub group_ids: Vec<u64>,
}

#[derive(Serialize)]
pub struct Group {
    pub id: u64,
    pub name: String,
    pub rights: Vec<String>,
    pub members: i64,
    /// Set for a role of one organizer.
    pub organizer_id: Option<u64>,
    pub organizer_name: Option<String>,
}

#[derive(Serialize)]
pub struct Token {
    pub id: u64,
    pub name: String,
    pub created_at: String,
    pub last_used_at: Option<String>,
    /// Connected with OAuth, not an access key that was copied by hand.
    pub connection: bool,
}

pub async fn rights_of(db: &MySqlPool, user_id: u64) -> Result<BTreeSet<String>> {
    Ok(rights_in(&mut *db.acquire().await?, user_id).await?)
}

async fn rights_in(
    c: &mut MySqlConnection,
    user_id: u64,
) -> std::result::Result<BTreeSet<String>, sqlx::Error> {
    let rows: Vec<String> = sqlx::query_scalar(
        "SELECT DISTINCT r.right_name FROM user_group_members m JOIN user_group_rights r ON r.group_id = m.group_id \
         JOIN user_groups g ON g.id = m.group_id WHERE m.user_id = ? AND g.organizer_id IS NULL",
    )
    .bind(user_id)
    .fetch_all(c)
    .await?;
    Ok(rows.into_iter().collect())
}

async fn grants_of(c: &mut MySqlConnection, user_id: u64) -> Result<Vec<Grant>> {
    let rows: Vec<(u64, Option<u64>, String)> = sqlx::query_as(
        "SELECT g.organizer_id, g.event_id, r.right_name FROM user_group_members m \
         JOIN user_groups g ON g.id = m.group_id JOIN user_group_rights r ON r.group_id = g.id \
         WHERE m.user_id = ? AND g.organizer_id IS NOT NULL",
    )
    .bind(user_id)
    .fetch_all(c)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(organizer_id, event_id, right)| Grant {
            organizer_id,
            event_id,
            right,
        })
        .collect())
}

pub async fn actor(db: &MySqlPool, user_id: u64) -> Result<Actor> {
    Ok(Actor {
        user_id,
        rights: rights_of(db, user_id).await?,
        grants: grants_of(&mut *db.acquire().await?, user_id).await?,
    })
}

async fn scope_of(c: &mut MySqlConnection, group_id: u64) -> Result<Option<Scope>> {
    Ok(
        sqlx::query_as("SELECT organizer_id, event_id FROM user_groups WHERE id = ?")
            .bind(group_id)
            .fetch_optional(c)
            .await?,
    )
}

pub async fn user(db: &MySqlPool, id: u64) -> Result<User> {
    list(db)
        .await?
        .into_iter()
        .find(|u| u.id == id)
        .ok_or(Error::NotFound)
}

async fn list(db: &MySqlPool) -> Result<Vec<User>> {
    let members = sqlx::query("SELECT user_id, group_id FROM user_group_members ORDER BY group_id")
        .fetch_all(db)
        .await?;
    let rows = sqlx::query(
        "SELECT id, email, name, disabled, password_hash IS NOT NULL FROM users ORDER BY name, email",
    )
    .fetch_all(db)
    .await?;
    rows.into_iter()
        .map(|r| {
            let id: u64 = r.try_get(0)?;
            let mut group_ids = Vec::new();
            for m in &members {
                if m.try_get::<u64, _>(0)? == id {
                    group_ids.push(m.try_get(1)?);
                }
            }
            Ok(User {
                id,
                email: r.try_get(1)?,
                name: r.try_get(2)?,
                disabled: r.try_get(3)?,
                has_password: r.try_get::<i64, _>(4)? != 0,
                group_ids,
            })
        })
        .collect()
}

pub async fn users(db: &MySqlPool, actor: &Actor) -> Result<Vec<User>> {
    actor.require(USERS_MANAGE)?;
    list(db).await
}

/// The one check for names of people, groups, access keys, passkeys, organizers and the system.
pub(crate) fn clean_name(name: &str, max: usize) -> Result<&str> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > max || name.chars().any(char::is_control) {
        return Err(Error::InvalidText(format!(
            "Bitte geben Sie einen Namen an (höchstens {max} Zeichen)."
        )));
    }
    Ok(name)
}

fn clean_email(email: &str) -> Result<&str> {
    let email = email.trim();
    let valid = email.len() <= 254
        && !email.chars().any(|c| c.is_whitespace() || c.is_control())
        && email
            .split_once('@')
            .is_some_and(|(a, b)| !a.is_empty() && !b.is_empty());
    if valid {
        Ok(email)
    } else {
        Err(Error::Invalid(
            "Die E-Mail-Adresse sieht nicht richtig aus.",
        ))
    }
}

fn taken(e: sqlx::Error, message: &'static str) -> Error {
    match e.as_database_error() {
        Some(d) if d.is_unique_violation() => Error::Invalid(message),
        _ => e.into(),
    }
}

const EMAIL_TAKEN: &str = "Zu dieser E-Mail-Adresse gibt es schon eine Person.";
const NAME_TAKEN: &str = "Eine Gruppe mit diesem Namen gibt es schon.";

/// Serializes changes to people and groups, so the "last manager" rule cannot be raced.
async fn lock(c: &mut MySqlConnection) -> Result<()> {
    sqlx::query("SELECT id FROM user_groups ORDER BY id FOR UPDATE")
        .fetch_all(c)
        .await?;
    Ok(())
}

/// Checked at the end of every change: the actor keeps managing people, and someone active can.
async fn require_manager_left(c: &mut MySqlConnection, actor: &Actor) -> Result<()> {
    if !rights_in(c, actor.user_id).await?.contains(USERS_MANAGE) {
        return Err(Error::Invalid(OWN_RIGHT));
    }
    let n: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM users u WHERE NOT u.disabled AND u.password_hash IS NOT NULL AND EXISTS \
         (SELECT 1 FROM user_group_members m JOIN user_group_rights r ON r.group_id = m.group_id \
          JOIN user_groups g ON g.id = m.group_id \
          WHERE m.user_id = u.id AND r.right_name = ? AND g.organizer_id IS NULL)",
    )
    .bind(USERS_MANAGE)
    .fetch_one(c)
    .await?;
    if n == 0 {
        Err(Error::Invalid(LAST_MANAGER))
    } else {
        Ok(())
    }
}

/// Replaces the memberships; the actor must cover every right that is added or taken away.
async fn set_groups(
    c: &mut MySqlConnection,
    actor: Option<&Actor>,
    user_id: u64,
    group_ids: &[u64],
) -> Result<()> {
    let wanted: BTreeSet<u64> = group_ids.iter().copied().collect();
    let current: Vec<u64> =
        sqlx::query_scalar("SELECT group_id FROM user_group_members WHERE user_id = ?")
            .bind(user_id)
            .fetch_all(&mut *c)
            .await?;
    let current: BTreeSet<u64> = current.into_iter().collect();
    for group in wanted.symmetric_difference(&current) {
        let scope = scope_of(c, *group)
            .await?
            .ok_or(Error::Invalid("Diese Gruppe gibt es nicht (mehr)."))?;
        if let Some(actor) = actor {
            actor.covers(scope, &group_rights(c, *group).await?)?;
        }
    }
    sqlx::query("DELETE FROM user_group_members WHERE user_id = ?")
        .bind(user_id)
        .execute(&mut *c)
        .await?;
    for group in wanted {
        sqlx::query("INSERT INTO user_group_members (user_id, group_id) VALUES (?, ?)")
            .bind(user_id)
            .bind(group)
            .execute(&mut *c)
            .await?;
    }
    Ok(())
}

async fn group_rights(c: &mut MySqlConnection, group_id: u64) -> Result<BTreeSet<String>> {
    let rows: Vec<String> =
        sqlx::query_scalar("SELECT right_name FROM user_group_rights WHERE group_id = ?")
            .bind(group_id)
            .fetch_all(c)
            .await?;
    Ok(rows.into_iter().collect())
}

/// A password link, valid once and for seven days. Older links of the person stop working.
async fn new_link(c: &mut MySqlConnection, user_id: u64, public_url: &str) -> Result<String> {
    let token = secret();
    sqlx::query("DELETE FROM password_links WHERE user_id = ?")
        .bind(user_id)
        .execute(&mut *c)
        .await?;
    sqlx::query(
        "INSERT INTO password_links (token_hash, user_id, expires_at) VALUES (?, ?, UTC_TIMESTAMP() + INTERVAL 7 DAY)",
    )
    .bind(digest(&token))
    .bind(user_id)
    .execute(c)
    .await?;
    Ok(format!("{public_url}/#/set-password/{token}"))
}

async fn insert_user(c: &mut MySqlConnection, email: &str, name: &str) -> Result<u64> {
    let done = sqlx::query("INSERT INTO users (email, name) VALUES (?, ?)")
        .bind(clean_email(email)?)
        .bind(clean_name(name, 100)?)
        .execute(c)
        .await
        .map_err(|e| taken(e, EMAIL_TAKEN))?;
    Ok(done.last_insert_id())
}

/// Returns the new id and the link for choosing a password.
pub async fn create_user(
    db: &MySqlPool,
    actor: &Actor,
    email: &str,
    name: &str,
    group_ids: &[u64],
    public_url: &str,
) -> Result<(u64, String)> {
    actor.require(USERS_MANAGE)?;
    let mut tx = db.begin().await?;
    lock(&mut tx).await?;
    let id = insert_user(&mut tx, email, name).await?;
    set_groups(&mut tx, Some(actor), id, group_ids).await?;
    let link = new_link(&mut tx, id, public_url).await?;
    tx.commit().await?;
    Ok((id, link))
}

pub struct UserChange<'a> {
    pub email: &'a str,
    pub name: &'a str,
    pub disabled: bool,
    pub group_ids: &'a [u64],
}

pub async fn update_user(
    db: &MySqlPool,
    actor: &Actor,
    id: u64,
    change: UserChange<'_>,
) -> Result<()> {
    actor.require(USERS_MANAGE)?;
    if id == actor.user_id && change.disabled {
        return Err(Error::Invalid("Sich selbst kann man nicht sperren."));
    }
    let mut tx = db.begin().await?;
    lock(&mut tx).await?;
    target(&mut tx, actor, id).await?;
    sqlx::query("UPDATE users SET email = ?, name = ?, disabled = ? WHERE id = ?")
        .bind(clean_email(change.email)?)
        .bind(clean_name(change.name, 100)?)
        .bind(change.disabled)
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(|e| taken(e, EMAIL_TAKEN))?;
    set_groups(&mut tx, Some(actor), id, change.group_ids).await?;
    if change.disabled {
        for sql in [
            "DELETE FROM sessions WHERE user_id = ?",
            "DELETE FROM password_links WHERE user_id = ?",
        ] {
            sqlx::query(sql).bind(id).execute(&mut *tx).await?;
        }
    }
    require_manager_left(&mut tx, actor).await?;
    tx.commit().await?;
    Ok(())
}

/// The person exists and has no right the actor lacks.
async fn target(c: &mut MySqlConnection, actor: &Actor, id: u64) -> Result<()> {
    let exists: Option<u64> = sqlx::query_scalar("SELECT id FROM users WHERE id = ? FOR UPDATE")
        .bind(id)
        .fetch_optional(&mut *c)
        .await?;
    exists.ok_or(Error::NotFound)?;
    let groups: Vec<u64> =
        sqlx::query_scalar("SELECT group_id FROM user_group_members WHERE user_id = ?")
            .bind(id)
            .fetch_all(&mut *c)
            .await?;
    for group in groups {
        let scope = scope_of(c, group).await?.ok_or(Error::NotFound)?;
        actor.covers(scope, &group_rights(c, group).await?)?;
    }
    Ok(())
}

pub async fn delete_user(db: &MySqlPool, actor: &Actor, id: u64) -> Result<()> {
    actor.require(USERS_MANAGE)?;
    if id == actor.user_id {
        return Err(Error::Invalid("Sich selbst kann man nicht löschen."));
    }
    let mut tx = db.begin().await?;
    lock(&mut tx).await?;
    target(&mut tx, actor, id).await?;
    sqlx::query("DELETE FROM users WHERE id = ?")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    require_manager_left(&mut tx, actor).await?;
    tx.commit().await?;
    Ok(())
}

/// New link for someone who forgot the password or never set one.
pub async fn password_link(
    db: &MySqlPool,
    actor: &Actor,
    id: u64,
    public_url: &str,
) -> Result<String> {
    actor.require(USERS_MANAGE)?;
    let mut tx = db.begin().await?;
    target(&mut tx, actor, id).await?;
    let disabled: bool = sqlx::query_scalar("SELECT disabled FROM users WHERE id = ?")
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
    if disabled {
        return Err(Error::Invalid(
            "Diese Person ist gesperrt. Bitte heben Sie erst die Sperre auf.",
        ));
    }
    let link = new_link(&mut tx, id, public_url).await?;
    tx.commit().await?;
    Ok(link)
}

/// Command line: the operator has the server, so no actor. `admin` puts the person into a group with every right.
pub async fn cli_create_user(
    db: &MySqlPool,
    email: &str,
    name: &str,
    admin: bool,
    public_url: &str,
) -> Result<String> {
    let mut tx = db.begin().await?;
    lock(&mut tx).await?;
    let id = insert_user(&mut tx, email, name).await?;
    if admin {
        let group = full_group(&mut tx).await?;
        set_groups(&mut tx, None, id, &[group]).await?;
    }
    let link = new_link(&mut tx, id, public_url).await?;
    tx.commit().await?;
    Ok(link)
}

/// A group that carries every right; created again if someone narrowed all of them.
async fn full_group(c: &mut MySqlConnection) -> Result<u64> {
    let ids: Vec<u64> =
        sqlx::query_scalar("SELECT id FROM user_groups WHERE organizer_id IS NULL ORDER BY id")
            .fetch_all(&mut *c)
            .await?;
    for id in ids {
        if group_rights(c, id).await?.len() >= RIGHTS.len() {
            return Ok(id);
        }
    }
    let id = sqlx::query(
        "INSERT INTO user_groups (name) VALUES (CONCAT('Verwaltung ', UNIX_TIMESTAMP()))",
    )
    .execute(&mut *c)
    .await?
    .last_insert_id();
    for (right, _) in RIGHTS {
        sqlx::query("INSERT INTO user_group_rights (group_id, right_name) VALUES (?, ?)")
            .bind(id)
            .bind(right)
            .execute(&mut *c)
            .await?;
    }
    Ok(id)
}

/// Command line: new password link by email address; also lifts a block, so the owner always gets back in.
pub async fn cli_password_link(db: &MySqlPool, email: &str, public_url: &str) -> Result<String> {
    let mut c = db.acquire().await?;
    let id: u64 = sqlx::query_scalar("SELECT id FROM users WHERE email_norm = LOWER(?)")
        .bind(email.trim())
        .fetch_optional(&mut *c)
        .await?
        .ok_or(Error::Invalid(
            "Zu dieser E-Mail-Adresse gibt es kein Konto. Anlegen: deploy/compose/admin.sh create --email ADRESSE --name NAME --admin",
        ))?;
    sqlx::query("UPDATE users SET disabled = FALSE WHERE id = ?")
        .bind(id)
        .execute(&mut *c)
        .await?;
    new_link(&mut c, id, public_url).await
}

/// Name and address behind an open link.
pub async fn link_owner(db: &MySqlPool, token: &str) -> Result<(u64, String)> {
    let row = sqlx::query(
        "SELECT u.id, u.email FROM password_links l JOIN users u ON u.id = l.user_id \
         WHERE l.token_hash = ? AND l.expires_at > UTC_TIMESTAMP() AND NOT u.disabled",
    )
    .bind(digest(token))
    .fetch_optional(db)
    .await?
    .ok_or(Error::Invalid(
        "Dieser Link gilt nicht mehr. Bitten Sie um einen neuen.",
    ))?;
    Ok((row.try_get(0)?, row.try_get(1)?))
}

/// Sets the password through a link (once) and ends every other way in: sessions, passkeys and access tokens.
pub async fn use_link(db: &MySqlPool, token: &str, password: &str) -> Result<()> {
    let (id, _) = link_owner(db, token).await?;
    let hash = auth::hash_password(password).await?;
    let mut tx = db.begin().await?;
    let used = sqlx::query("DELETE FROM password_links WHERE token_hash = ?")
        .bind(digest(token))
        .execute(&mut *tx)
        .await?;
    if used.rows_affected() == 0 {
        return Err(Error::Invalid(
            "Dieser Link gilt nicht mehr. Bitten Sie um einen neuen.",
        ));
    }
    sqlx::query("UPDATE users SET password_hash = ? WHERE id = ?")
        .bind(hash)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM sessions WHERE user_id = ?")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    // Whoever recovers the account starts clean.
    for sql in [
        "DELETE FROM passkeys WHERE user_id = ?",
        "DELETE FROM api_tokens WHERE user_id = ?",
        "DELETE FROM oauth_codes WHERE user_id = ?",
    ] {
        sqlx::query(sql).bind(id).execute(&mut *tx).await?;
    }
    tx.commit().await?;
    Ok(())
}

/// Returns the person when email and password fit.
pub async fn check_login(db: &MySqlPool, email: &str, password: &str) -> Result<u64> {
    let row = sqlx::query(
        "SELECT id, password_hash FROM users WHERE email_norm = LOWER(?) AND NOT disabled",
    )
    .bind(email.trim())
    .fetch_optional(db)
    .await?;
    let (id, hash) = match row {
        Some(r) => (
            Some(r.try_get::<u64, _>(0)?),
            r.try_get::<Option<String>, _>(1)?,
        ),
        None => (None, None),
    };
    match (auth::verify_password(password, hash).await, id) {
        (true, Some(id)) => Ok(id),
        _ => Err(Error::Invalid(
            "E-Mail-Adresse oder Passwort stimmen nicht.",
        )),
    }
}

pub async fn rename_self(db: &MySqlPool, user_id: u64, name: &str) -> Result<()> {
    sqlx::query("UPDATE users SET name = ? WHERE id = ?")
        .bind(clean_name(name, 100)?)
        .bind(user_id)
        .execute(db)
        .await?;
    Ok(())
}

/// The person's own password, asked again before something that lets somebody in is changed.
pub async fn check_password(db: &MySqlPool, user_id: u64, password: &str) -> Result<()> {
    let stored: Option<String> = sqlx::query_scalar("SELECT password_hash FROM users WHERE id = ?")
        .bind(user_id)
        .fetch_one(db)
        .await?;
    if !auth::verify_password(password, stored).await {
        return Err(Error::Invalid("Das Passwort stimmt nicht."));
    }
    Ok(())
}

/// Changes the own password; every other session ends.
pub async fn change_password(
    db: &MySqlPool,
    user_id: u64,
    current: &str,
    new: &str,
    session: &str,
) -> Result<()> {
    check_password(db, user_id, current).await?;
    let hash = auth::hash_password(new).await?;
    sqlx::query("UPDATE users SET password_hash = ? WHERE id = ?")
        .bind(hash)
        .bind(user_id)
        .execute(db)
        .await?;
    sqlx::query("DELETE FROM sessions WHERE user_id = ? AND token_hash <> ?")
        .bind(user_id)
        .bind(digest(session))
        .execute(db)
        .await?;
    Ok(())
}

pub async fn groups(db: &MySqlPool, actor: &Actor) -> Result<Vec<Group>> {
    actor.require(USERS_MANAGE)?;
    let rows = sqlx::query(
        "SELECT g.id, g.name, (SELECT COUNT(*) FROM user_group_members m WHERE m.group_id = g.id), \
         g.organizer_id, o.name FROM user_groups g LEFT JOIN organizers o ON o.id = g.organizer_id \
         ORDER BY o.name, g.name",
    )
    .fetch_all(db)
    .await?;
    let mut c = db.acquire().await?;
    let mut out = Vec::new();
    for r in rows {
        let id: u64 = r.try_get(0)?;
        out.push(Group {
            id,
            name: r.try_get(1)?,
            members: r.try_get(2)?,
            organizer_id: r.try_get(3)?,
            organizer_name: r.try_get(4)?,
            rights: group_rights(&mut c, id).await?.into_iter().collect(),
        });
    }
    Ok(out)
}

/// Creates (`id` none) or changes a group. A new group applies to `organizer_id`, or everywhere without one;
/// where an existing group applies does not change.
pub async fn save_group(
    db: &MySqlPool,
    actor: &Actor,
    id: Option<u64>,
    name: &str,
    rights: &[String],
    organizer_id: Option<u64>,
) -> Result<u64> {
    actor.require(USERS_MANAGE)?;
    let name = clean_name(name, 64)?;
    let rights: BTreeSet<String> = rights.iter().cloned().collect();
    if rights
        .iter()
        .any(|r| !RIGHTS.iter().any(|(known, _)| known == r))
    {
        return Err(Error::Invalid("Dieses Recht gibt es nicht."));
    }
    let mut tx = db.begin().await?;
    lock(&mut tx).await?;
    let scope = match id {
        Some(id) => scope_of(&mut tx, id).await?.ok_or(Error::NotFound)?,
        None => (organizer_id, None),
    };
    if scope.0.is_some()
        && rights
            .iter()
            .any(|r| !ORGANIZER_RIGHTS.contains(&r.as_str()))
    {
        return Err(Error::Invalid(
            "Eine Gruppe für einen Veranstalter kann nur dessen Rechte enthalten, keine für das ganze System.",
        ));
    }
    actor.covers(scope, &rights)?;
    let id = match id {
        None => sqlx::query("INSERT INTO user_groups (name, organizer_id) VALUES (?, ?)")
            .bind(name)
            .bind(organizer_id)
            .execute(&mut *tx)
            .await
            .map_err(|e| taken(e, NAME_TAKEN))?
            .last_insert_id(),
        Some(id) => {
            actor.covers(scope, &group_rights(&mut tx, id).await?)?;
            sqlx::query("UPDATE user_groups SET name = ? WHERE id = ?")
                .bind(name)
                .bind(id)
                .execute(&mut *tx)
                .await
                .map_err(|e| taken(e, NAME_TAKEN))?;
            id
        }
    };
    sqlx::query("DELETE FROM user_group_rights WHERE group_id = ?")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    for right in &rights {
        sqlx::query("INSERT INTO user_group_rights (group_id, right_name) VALUES (?, ?)")
            .bind(id)
            .bind(right)
            .execute(&mut *tx)
            .await?;
    }
    require_manager_left(&mut tx, actor).await?;
    tx.commit().await?;
    Ok(id)
}

pub async fn delete_group(db: &MySqlPool, actor: &Actor, id: u64) -> Result<()> {
    actor.require(USERS_MANAGE)?;
    let mut tx = db.begin().await?;
    lock(&mut tx).await?;
    let scope = scope_of(&mut tx, id).await?.ok_or(Error::NotFound)?;
    actor.covers(scope, &group_rights(&mut tx, id).await?)?;
    let done = sqlx::query("DELETE FROM user_groups WHERE id = ?")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    if done.rows_affected() == 0 {
        return Err(Error::NotFound);
    }
    require_manager_left(&mut tx, actor).await?;
    tx.commit().await?;
    Ok(())
}

/// Own access tokens; the secret is only returned by `create_token`.
pub async fn tokens(db: &MySqlPool, user_id: u64) -> Result<Vec<Token>> {
    crate::oauth::purge(db).await?;
    let rows = sqlx::query(
        "SELECT id, name, DATE_FORMAT(created_at, '%Y-%m-%dT%TZ'), DATE_FORMAT(last_used_at, '%Y-%m-%dT%TZ'), \
         EXISTS (SELECT 1 FROM oauth_grants g WHERE g.token_id = api_tokens.id) \
         FROM api_tokens WHERE user_id = ? ORDER BY id",
    )
    .bind(user_id)
    .fetch_all(db)
    .await?;
    rows.into_iter()
        .map(|r| {
            Ok(Token {
                id: r.try_get(0)?,
                name: r.try_get(1)?,
                created_at: r.try_get(2)?,
                last_used_at: r.try_get(3)?,
                connection: r.try_get::<i64, _>(4)? != 0,
            })
        })
        .collect()
}

/// A new access token; needs the person's own password.
pub async fn create_token(
    db: &MySqlPool,
    user_id: u64,
    name: &str,
    password: &str,
) -> Result<(u64, String)> {
    let name = clean_name(name, 64)?;
    check_password(db, user_id, password).await?;
    let token = format!("bx_{}", secret());
    let done = sqlx::query(
        "INSERT INTO api_tokens (user_id, name, token_hash, created_at) VALUES (?, ?, ?, UTC_TIMESTAMP())",
    )
    .bind(user_id)
    .bind(name)
    .bind(digest(&token))
    .execute(db)
    .await?;
    Ok((done.last_insert_id(), token))
}

pub async fn revoke_token(db: &MySqlPool, user_id: u64, id: u64) -> Result<()> {
    let done = sqlx::query("DELETE FROM api_tokens WHERE id = ? AND user_id = ?")
        .bind(id)
        .bind(user_id)
        .execute(db)
        .await?;
    if done.rows_affected() == 0 {
        Err(Error::NotFound)
    } else {
        Ok(())
    }
}
