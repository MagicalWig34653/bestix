//! Events with their ticket types and quotas. A draft needs a name, a date, a place and one ticket type with a
//! price; publishing makes it available for sale. Published events cannot be changed yet.

use crate::accounts::{Actor, EVENTS_MANAGE, EVENTS_VIEW};
use crate::auth;
use crate::error::{Error, Result};
use serde::{Deserialize, Serialize};
use sqlx::{MySqlConnection, MySqlPool, Row};

const MAX_PRICE_CENTS: u64 = 10_000_000;
const MAX_CAPACITY: u32 = 100_000;
/// Long enough that nobody guesses it, short enough for a letter.
const CODE_LENGTH: usize = 20;
const PUBLISHED: &str = "Eine veröffentlichte Veranstaltung kann noch nicht geändert werden.";

/// What the clocks at a venue show (Central European Time with summer time) at a time given in UTC, to compare
/// with `starts_at`. The argument is SQL: a column or an expression.
macro_rules! venue_time {
    ($utc:literal) => {
        concat!(
            "(",
            $utc,
            " + INTERVAL IF(",
            $utc,
            " >= TIMESTAMP(CONCAT(YEAR(",
            $utc,
            "), '-03-31')) - INTERVAL DAYOFWEEK(CONCAT(YEAR(",
            $utc,
            "), '-03-31')) - 1 DAY + INTERVAL 1 HOUR AND ",
            $utc,
            " < TIMESTAMP(CONCAT(YEAR(",
            $utc,
            "), '-10-31')) - INTERVAL DAYOFWEEK(CONCAT(YEAR(",
            $utc,
            "), '-10-31')) - 1 DAY + INTERVAL 1 HOUR, 2, 1) HOUR)"
        )
    };
}
pub(crate) use venue_time;

/// What the clocks at a venue show now.
macro_rules! venue_now {
    () => {
        $crate::events::venue_time!("UTC_TIMESTAMP()")
    };
}
pub(crate) use venue_now;

/// The price of a ticket type (`$t`) that counts today: the early one up to and including its last day.
macro_rules! early_open {
    ($t:literal) => {
        concat!(
            "(",
            $t,
            ".early_until >= DATE(",
            $crate::events::venue_now!(),
            "))"
        )
    };
}
pub(crate) use early_open;

/// Over: after the end, or without one after the day it started. List and single event say the same.
macro_rules! is_past {
    () => {
        concat!(
            "CAST(COALESCE(e.ends_at, DATE(e.starts_at) + INTERVAL 1 DAY) <= ",
            venue_now!(),
            " AS SIGNED)"
        )
    };
}

#[derive(Debug, Deserialize)]
pub struct EventInput {
    pub name: String,
    /// Local time at the venue, `YYYY-MM-DDTHH:MM`.
    pub starts_at: String,
    pub location: String,
    pub ticket_types: Vec<TicketTypeInput>,
    /// Most tickets in one order.
    #[serde(default)]
    pub max_per_order: Option<u32>,
    /// One sentence below the name.
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub description: String,
    /// Like `starts_at`; empty: no end given.
    #[serde(default)]
    pub ends_at: String,
    /// Street of the venue.
    #[serde(default)]
    pub address: String,
    /// One of `PAPERS`; empty keeps the event's paper, or takes the next one for a new event.
    #[serde(default)]
    pub paper: String,
    /// Like `paper`, one of `PUNCHES`.
    #[serde(default)]
    pub punch: String,
    /// Shown only to who has the link; not on the shop's start page.
    /// Left out, a change keeps it.
    #[serde(default)]
    pub secret: Option<bool>,
}

/// The ticket paper and the punch shapes, the same as in `frontend/src/lib/ticket/design.ts`.
pub const PAPERS: [&str; 4] = ["mint", "yellow", "rose", "blue"];
pub const PUNCHES: [&str; 6] = ["star", "moon", "leaf", "heart", "drop", "bolt"];

fn chosen(value: &str, allowed: &[&str], wrong: &'static str) -> Result<()> {
    if value.is_empty() || allowed.contains(&value) {
        Ok(())
    } else {
        Err(Error::Invalid(wrong))
    }
}

#[derive(Debug, Deserialize)]
pub struct TicketTypeInput {
    pub name: String,
    pub price_cents: u64,
    /// Number of places; none means unlimited.
    #[serde(default)]
    pub capacity: Option<u32>,
    /// Who the ticket is for or what it includes.
    #[serde(default)]
    pub description: String,
    /// A lower price up to and including `early_until` (`YYYY-MM-DD` at the venue). Both or neither.
    #[serde(default)]
    pub early_price_cents: Option<u64>,
    #[serde(default)]
    pub early_until: String,
    /// Only sold together with, or after, a normal ticket of the event; once per normal ticket.
    #[serde(default)]
    pub add_on: bool,
}

#[derive(Serialize)]
pub struct Summary {
    pub paper: String,
    pub punch: String,
    pub id: u64,
    pub name: String,
    pub starts_at: String,
    pub location: String,
    pub status: String,
    /// Over: after the end, or without one after the day it started.
    pub past: bool,
    pub secret: bool,
    /// Reserved and paid places.
    pub sold: i64,
    /// Places of all quotas; none if one of them is unlimited.
    pub capacity: Option<i64>,
}

#[derive(Serialize)]
pub struct Event {
    pub paper: String,
    pub punch: String,
    pub id: u64,
    pub organizer_id: u64,
    pub name: String,
    pub starts_at: String,
    pub location: String,
    pub status: String,
    /// As in the list: over events are no longer sold.
    pub past: bool,
    pub max_per_order: u32,
    pub summary: String,
    pub description: String,
    pub ends_at: String,
    pub address: String,
    pub secret: bool,
    pub ticket_types: Vec<TicketType>,
}

#[derive(Serialize)]
pub struct TicketType {
    pub id: u64,
    pub name: String,
    pub price_cents: u64,
    pub capacity: Option<u32>,
    pub sold: u32,
    pub description: String,
    pub early_price_cents: Option<u64>,
    /// Empty without an early price.
    pub early_until: String,
    pub add_on: bool,
}

/// A date and time that exists, as the database takes it.
fn start_time(value: &str) -> Result<String> {
    let wrong = || Error::Invalid("Bitte geben Sie Datum und Uhrzeit an.");
    let b = value.as_bytes();
    let shape = b.len() == 16
        && b.iter().enumerate().all(|(i, c)| match i {
            4 | 7 => *c == b'-',
            10 => *c == b'T',
            13 => *c == b':',
            _ => c.is_ascii_digit(),
        });
    if !shape {
        return Err(wrong());
    }
    let n = |from: usize, to: usize| value[from..to].parse::<u32>().map_err(|_| wrong());
    let (year, month, day) = (n(0, 4)?, n(5, 7)?, n(8, 10)?);
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return Err(wrong()),
    };
    if year < 2000 || day == 0 || day > days || n(11, 13)? > 23 || n(14, 16)? > 59 {
        return Err(wrong());
    }
    Ok(format!("{} {}:00", &value[..10], &value[11..]))
}

fn text<'a>(value: &'a str, max: usize, message: &'static str) -> Result<&'a str> {
    let value = value.trim();
    if value.is_empty() || value.chars().count() > max || value.chars().any(char::is_control) {
        return Err(Error::Invalid(message));
    }
    Ok(value)
}

/// A text that may be left out. `lines` allows line breaks.
fn optional_text(value: &str, max: usize, lines: bool, message: &'static str) -> Result<String> {
    let value = value.replace("\r\n", "\n").trim().to_string();
    if value.chars().count() > max
        || value
            .chars()
            .any(|c| c.is_control() && !(lines && c == '\n'))
    {
        return Err(Error::Invalid(message));
    }
    Ok(value)
}

struct Clean<'a> {
    name: &'a str,
    starts_at: String,
    location: &'a str,
    max_per_order: u32,
    summary: String,
    description: String,
    ends_at: Option<String>,
    address: String,
    ticket_types: Vec<CleanType<'a>>,
}

struct CleanType<'a> {
    name: &'a str,
    price_cents: u64,
    capacity: Option<u32>,
    description: String,
    early: Option<(u64, String)>,
    add_on: bool,
}

fn clean(input: &EventInput) -> Result<Clean<'_>> {
    let name = text(
        &input.name,
        150,
        "Bitte geben Sie der Veranstaltung einen Namen.",
    )?;
    chosen(&input.paper, &PAPERS, "Dieses Papier gibt es nicht.")?;
    chosen(&input.punch, &PUNCHES, "Diese Lochform gibt es nicht.")?;
    let starts_at = start_time(&input.starts_at)?;
    let location = text(&input.location, 200, "Bitte geben Sie den Ort an.")?;
    let max_per_order = input.max_per_order.unwrap_or(10);
    if !(1..=100).contains(&max_per_order) {
        return Err(Error::Invalid(
            "Die Höchstmenge je Bestellung liegt zwischen 1 und 100.",
        ));
    }
    let summary = optional_text(
        &input.summary,
        200,
        false,
        "Der Kurztext ist zu lang (höchstens 200 Zeichen).",
    )?;
    let description = optional_text(
        &input.description,
        2000,
        true,
        "Die Beschreibung ist zu lang (höchstens 2000 Zeichen).",
    )?;
    let address = optional_text(&input.address, 200, false, "Die Anschrift ist zu lang.")?;
    let ends_at = match input.ends_at.trim() {
        "" => None,
        value => Some(start_time(value)?),
    };
    // Both are `YYYY-MM-DD HH:MM:SS`, so the text order is the time order.
    if ends_at.as_ref().is_some_and(|end| *end <= starts_at) {
        return Err(Error::Invalid("Das Ende liegt nach dem Beginn."));
    }
    if input.ticket_types.is_empty() || input.ticket_types.len() > 20 {
        return Err(Error::Invalid(
            "Eine Veranstaltung braucht 1 bis 20 Kartenarten.",
        ));
    }
    let ticket_types = input
        .ticket_types
        .iter()
        .map(|t| {
            let name = text(&t.name, 100, "Jede Kartenart braucht einen Namen.")?;
            if t.price_cents > MAX_PRICE_CENTS {
                return Err(Error::Invalid("Der Preis ist höher als 100.000 €."));
            }
            if t.capacity.is_some_and(|c| c == 0 || c > MAX_CAPACITY) {
                return Err(Error::Invalid(
                    "Die Zahl der Plätze liegt zwischen 1 und 100.000. Ohne Grenze lassen Sie das Feld leer.",
                ));
            }
            let description = optional_text(
                &t.description,
                200,
                false,
                "Die Erklärung zur Kartenart ist zu lang (höchstens 200 Zeichen).",
            )?;
            let early = match (t.early_price_cents, t.early_until.trim()) {
                (None, "") => None,
                (Some(price), until) if price < t.price_cents && !until.is_empty() => {
                    let until = start_time(&format!("{until}T00:00"))
                        .map_err(|_| Error::Invalid("Bitte geben Sie an, bis wann der Frühbucherpreis gilt."))?;
                    if until[..10] > starts_at[..10] {
                        return Err(Error::Invalid(
                            "Der Frühbucherpreis endet spätestens am Tag der Veranstaltung.",
                        ));
                    }
                    Some((price, until[..10].to_string()))
                }
                _ => {
                    return Err(Error::Invalid(
                        "Zum Frühbucherpreis gehören ein Preis unter dem regulären und der letzte Tag.",
                    ))
                }
            };
            Ok(CleanType {
                name,
                price_cents: t.price_cents,
                capacity: t.capacity,
                description,
                early,
                add_on: t.add_on,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    if ticket_types.iter().all(|t| t.add_on) {
        return Err(Error::Invalid(
            "Eine Veranstaltung braucht mindestens eine normale Karte, zu der es Zusätze geben kann.",
        ));
    }
    // Buyers tell ticket types apart by their name, so case alone is no difference.
    let mut names = std::collections::HashMap::new();
    for (i, CleanType { name, .. }) in ticket_types.iter().enumerate() {
        if let Some(first) = names.insert(name.to_lowercase(), i) {
            return Err(Error::Field {
                field: format!("ticket_types.{i}.name").into(),
                organizer: None,
                message: format!(
                    "Die Kartenarten {} und {} heißen beide „{name}“. Bitte geben Sie jeder einen eigenen Namen.",
                    first + 1,
                    i + 1
                )
                .into(),
            });
        }
    }
    Ok(Clean {
        name,
        starts_at,
        location,
        max_per_order,
        summary,
        description,
        ends_at,
        address,
        ticket_types,
    })
}

/// (organizer, status) of an event the actor may see; otherwise it does not exist for them.
async fn head(
    c: &mut MySqlConnection,
    actor: &Actor,
    id: u64,
    lock: bool,
) -> Result<(u64, String)> {
    let sql = if lock {
        "SELECT organizer_id, status FROM events WHERE id = ? FOR UPDATE"
    } else {
        "SELECT organizer_id, status FROM events WHERE id = ?"
    };
    let row = sqlx::query(sql)
        .bind(id)
        .fetch_optional(c)
        .await?
        .ok_or(Error::NotFound)?;
    let organizer: u64 = row.try_get(0)?;
    if !actor.may(organizer, Some(id), EVENTS_VIEW) {
        return Err(Error::NotFound);
    }
    Ok((organizer, row.try_get(1)?))
}

/// Creates a draft in `organizer_id`, or changes the draft `id` (which keeps its organizer).
pub async fn save(
    db: &MySqlPool,
    actor: &Actor,
    organizer_id: u64,
    id: Option<u64>,
    input: &EventInput,
) -> Result<u64> {
    let mut tx = db.begin().await?;
    let id = match id {
        Some(id) => {
            let (organizer, status) = head(&mut tx, actor, id, true).await?;
            actor.require_in(organizer, Some(id), EVENTS_MANAGE)?;
            if status != "draft" {
                return Err(Error::Invalid(PUBLISHED));
            }
            let event = clean(input)?;
            sqlx::query(
                "UPDATE events SET name = ?, starts_at = ?, location = ?, max_per_order = ?, summary = ?, \
                 description = ?, ends_at = ?, address = ?, paper = COALESCE(NULLIF(?, ''), paper), \
                 punch = COALESCE(NULLIF(?, ''), punch), access_code = CASE ? WHEN TRUE THEN COALESCE(access_code, ?) WHEN FALSE THEN NULL ELSE access_code END \
                 WHERE id = ?",
            )
                .bind(event.name)
                .bind(&event.starts_at)
                .bind(event.location)
                .bind(event.max_per_order)
                .bind(&event.summary)
                .bind(&event.description)
                .bind(&event.ends_at)
                .bind(&event.address)
                .bind(&input.paper)
                .bind(&input.punch)
                .bind(input.secret)
                .bind(&auth::secret()[..CODE_LENGTH])
                .bind(id)
                .execute(&mut *tx)
                .await?;
            // Prices of customer groups stay with the ticket types that keep their name.
            let group_prices: Vec<(u64, String, u64)> = sqlx::query_as(
                "SELECT p.group_id, t.name, p.price_cents FROM group_prices p \
                 JOIN ticket_types t ON t.id = p.ticket_type_id WHERE t.event_id = ?",
            )
            .bind(id)
            .fetch_all(&mut *tx)
            .await?;
            // A draft has no orders, so its ticket types are simply written again.
            for sql in [
                "DELETE FROM ticket_types WHERE event_id = ?",
                "DELETE FROM quotas WHERE event_id = ?",
            ] {
                sqlx::query(sql).bind(id).execute(&mut *tx).await?;
            }
            write_ticket_types(&mut tx, id, &event).await?;
            for (group, name, price) in group_prices {
                sqlx::query(
                    "INSERT IGNORE INTO group_prices (group_id, ticket_type_id, price_cents) \
                     SELECT ?, id, ? FROM ticket_types WHERE event_id = ? AND name = ?",
                )
                .bind(group)
                .bind(price)
                .bind(id)
                .bind(name)
                .execute(&mut *tx)
                .await?;
            }
            id
        }
        None => {
            actor.require_in(organizer_id, None, EVENTS_MANAGE)?;
            let event = clean(input)?;
            let exists: Option<u64> = sqlx::query_scalar("SELECT id FROM organizers WHERE id = ?")
                .bind(organizer_id)
                .fetch_optional(&mut *tx)
                .await?;
            exists.ok_or(Error::NotFound)?;
            let before: i64 =
                sqlx::query_scalar("SELECT COUNT(*) FROM events WHERE organizer_id = ?")
                    .bind(organizer_id)
                    .fetch_one(&mut *tx)
                    .await?;
            let next = |value: &str, all: &[&'static str]| match value {
                "" => all[before as usize % all.len()].to_string(),
                v => v.to_string(),
            };
            let id = sqlx::query(
                "INSERT INTO events (organizer_id, name, starts_at, location, max_per_order, summary, \
                 description, ends_at, address, paper, punch, access_code) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            )
            .bind(organizer_id)
            .bind(event.name)
            .bind(&event.starts_at)
            .bind(event.location)
            .bind(event.max_per_order)
            .bind(&event.summary)
            .bind(&event.description)
            .bind(&event.ends_at)
            .bind(&event.address)
            .bind(next(&input.paper, &PAPERS))
            .bind(next(&input.punch, &PUNCHES))
            .bind(input.secret.unwrap_or(false).then(|| auth::secret()[..CODE_LENGTH].to_string()))
            .execute(&mut *tx)
            .await?
            .last_insert_id();
            write_ticket_types(&mut tx, id, &event).await?;
            id
        }
    };
    tx.commit().await?;
    Ok(id)
}

async fn write_ticket_types(c: &mut MySqlConnection, event: u64, input: &Clean<'_>) -> Result<()> {
    for (position, t) in input.ticket_types.iter().enumerate() {
        let quota = sqlx::query("INSERT INTO quotas (event_id, capacity) VALUES (?, ?)")
            .bind(event)
            .bind(t.capacity)
            .execute(&mut *c)
            .await?
            .last_insert_id();
        sqlx::query(
            "INSERT INTO ticket_types (event_id, quota_id, name, price_cents, position, description, \
             early_price_cents, early_until, add_on) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(event)
        .bind(quota)
        .bind(t.name)
        .bind(t.price_cents)
        .bind(position as u32)
        .bind(&t.description)
        .bind(t.early.as_ref().map(|(price, _)| price))
        .bind(t.early.as_ref().map(|(_, until)| until))
        .bind(t.add_on)
        .execute(&mut *c)
        .await?;
    }
    Ok(())
}

pub async fn publish(db: &MySqlPool, actor: &Actor, id: u64) -> Result<()> {
    let mut tx = db.begin().await?;
    let (organizer, status) = head(&mut tx, actor, id, true).await?;
    actor.require_in(organizer, Some(id), EVENTS_MANAGE)?;
    if status != "draft" {
        return Err(Error::Invalid(
            "Diese Veranstaltung ist schon veröffentlicht.",
        ));
    }
    let done = sqlx::query(concat!(
        "UPDATE events SET status = 'published', published_at = UTC_TIMESTAMP() \
             WHERE id = ? AND starts_at > ",
        venue_now!()
    ))
    .bind(id)
    .execute(&mut *tx)
    .await?;
    if done.rows_affected() == 0 {
        return Err(Error::Invalid(
            "Der Termin liegt in der Vergangenheit. Bitte ändern Sie das Datum.",
        ));
    }
    tx.commit().await?;
    Ok(())
}

/// The events of an organizer the actor may see: coming ones first (next one on top), then past ones (latest first).
pub async fn list(db: &MySqlPool, actor: &Actor, organizer_id: u64) -> Result<Vec<Summary>> {
    if actor.rights_within(organizer_id).is_empty() {
        return Err(Error::Forbidden(
            "Für diesen Veranstalter sind Sie nicht freigeschaltet.",
        ));
    }
    let rows = sqlx::query(concat!(
        "SELECT e.id, e.name, DATE_FORMAT(e.starts_at, '%Y-%m-%dT%H:%i'), e.location, e.status, \
         CAST(COALESCE(SUM(q.used), 0) AS SIGNED), \
         IF(COUNT(*) = COUNT(q.capacity), CAST(SUM(q.capacity) AS SIGNED), NULL), e.paper, e.punch, ",
        is_past!(),
        " AS past, e.access_code IS NOT NULL \
         FROM events e LEFT JOIN quotas q ON q.event_id = e.id \
         AND q.id NOT IN (SELECT quota_id FROM ticket_types WHERE add_on) WHERE e.organizer_id = ? \
         GROUP BY e.id ORDER BY past, IF(past, NULL, e.starts_at), e.starts_at DESC, e.id",
    ))
    .bind(organizer_id)
    .fetch_all(db)
    .await?;
    let mut out = Vec::new();
    for r in rows {
        let id: u64 = r.try_get(0)?;
        if !actor.may(organizer_id, Some(id), EVENTS_VIEW) {
            continue;
        }
        out.push(Summary {
            id,
            name: r.try_get(1)?,
            starts_at: r.try_get(2)?,
            location: r.try_get(3)?,
            status: r.try_get(4)?,
            sold: r.try_get(5)?,
            capacity: r.try_get(6)?,
            paper: r.try_get(7)?,
            punch: r.try_get(8)?,
            past: r.try_get::<i64, _>(9)? != 0,
            secret: r.try_get::<i64, _>(10)? != 0,
        });
    }
    Ok(out)
}

pub async fn get(db: &MySqlPool, actor: &Actor, id: u64) -> Result<Event> {
    let mut c = db.acquire().await?;
    let (organizer_id, status) = head(&mut c, actor, id, false).await?;
    let row = sqlx::query(concat!(
        "SELECT name, DATE_FORMAT(starts_at, '%Y-%m-%dT%H:%i'), location, max_per_order, summary, description, \
         COALESCE(DATE_FORMAT(ends_at, '%Y-%m-%dT%H:%i'), ''), address, paper, punch, ",
        is_past!(),
        ", access_code IS NOT NULL FROM events e WHERE id = ?",
    ))
    .bind(id)
    .fetch_one(&mut *c)
    .await?;
    let types = sqlx::query(
        "SELECT t.id, t.name, t.price_cents, q.capacity, q.used, t.description, t.early_price_cents, \
         COALESCE(DATE_FORMAT(t.early_until, '%Y-%m-%d'), ''), t.add_on FROM ticket_types t \
         JOIN quotas q ON q.id = t.quota_id WHERE t.event_id = ? ORDER BY t.position, t.id",
    )
    .bind(id)
    .fetch_all(&mut *c)
    .await?;
    Ok(Event {
        id,
        organizer_id,
        status,
        name: row.try_get(0)?,
        starts_at: row.try_get(1)?,
        location: row.try_get(2)?,
        max_per_order: row.try_get(3)?,
        summary: row.try_get(4)?,
        description: row.try_get(5)?,
        ends_at: row.try_get(6)?,
        address: row.try_get(7)?,
        paper: row.try_get(8)?,
        punch: row.try_get(9)?,
        past: row.try_get::<i64, _>(10)? != 0,
        secret: row.try_get::<i64, _>(11)? != 0,
        ticket_types: types
            .into_iter()
            .map(|r| {
                Ok(TicketType {
                    id: r.try_get(0)?,
                    name: r.try_get(1)?,
                    price_cents: r.try_get(2)?,
                    capacity: r.try_get(3)?,
                    sold: r.try_get(4)?,
                    description: r.try_get(5)?,
                    early_price_cents: r.try_get(6)?,
                    early_until: r.try_get(7)?,
                    add_on: r.try_get(8)?,
                })
            })
            .collect::<std::result::Result<_, sqlx::Error>>()?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_dates_that_exist_are_taken() {
        assert_eq!(
            start_time("2028-02-29T23:59").unwrap(),
            "2028-02-29 23:59:00"
        );
        for bad in [
            "2027-02-29T10:00",
            "2027-04-31T10:00",
            "2027-01-01T24:00",
            "2027-01-01 10:00",
            "1999-01-01T10:00",
            "2027-1-1T10:00",
            "äöüäöüäöü",
        ] {
            assert!(start_time(bad).is_err(), "{bad}");
        }
    }
}
