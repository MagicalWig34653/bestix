//! Events with their ticket types and quotas. A draft needs a name, a date, a place and one ticket type with a
//! price; publishing makes it available for sale. Published events cannot be changed yet.

use crate::accounts::{Actor, EVENTS_MANAGE, EVENTS_VIEW};
use crate::error::{Error, Result};
use serde::{Deserialize, Serialize};
use sqlx::{MySqlConnection, MySqlPool, Row};

const MAX_PRICE_CENTS: u64 = 10_000_000;
const MAX_CAPACITY: u32 = 100_000;
const PUBLISHED: &str = "Eine veröffentlichte Veranstaltung kann noch nicht geändert werden.";

/// What the clocks at a venue show now (Central European Time with summer time), to compare with `starts_at`.
macro_rules! venue_now {
    () => {
        "(UTC_TIMESTAMP() + INTERVAL IF(\
    UTC_TIMESTAMP() >= TIMESTAMP(CONCAT(YEAR(UTC_TIMESTAMP()), '-03-31')) \
    - INTERVAL DAYOFWEEK(CONCAT(YEAR(UTC_TIMESTAMP()), '-03-31')) - 1 DAY + INTERVAL 1 HOUR \
    AND UTC_TIMESTAMP() < TIMESTAMP(CONCAT(YEAR(UTC_TIMESTAMP()), '-10-31')) \
    - INTERVAL DAYOFWEEK(CONCAT(YEAR(UTC_TIMESTAMP()), '-10-31')) - 1 DAY + INTERVAL 1 HOUR, \
    2, 1) HOUR)"
    };
}
pub(crate) use venue_now;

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
}

#[derive(Debug, Deserialize)]
pub struct TicketTypeInput {
    pub name: String,
    pub price_cents: u64,
    /// Number of places; none means unlimited.
    #[serde(default)]
    pub capacity: Option<u32>,
}

#[derive(Serialize)]
pub struct Summary {
    pub id: u64,
    pub name: String,
    pub starts_at: String,
    pub location: String,
    pub status: String,
    /// Reserved and paid places.
    pub sold: i64,
    /// Places of all quotas; none if one of them is unlimited.
    pub capacity: Option<i64>,
}

#[derive(Serialize)]
pub struct Event {
    pub id: u64,
    pub organizer_id: u64,
    pub name: String,
    pub starts_at: String,
    pub location: String,
    pub status: String,
    pub max_per_order: u32,
    pub ticket_types: Vec<TicketType>,
}

#[derive(Serialize)]
pub struct TicketType {
    pub id: u64,
    pub name: String,
    pub price_cents: u64,
    pub capacity: Option<u32>,
    pub sold: u32,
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

struct Clean<'a> {
    name: &'a str,
    starts_at: String,
    location: &'a str,
    max_per_order: u32,
    ticket_types: Vec<(&'a str, u64, Option<u32>)>,
}

fn clean(input: &EventInput) -> Result<Clean<'_>> {
    let name = text(
        &input.name,
        150,
        "Bitte geben Sie der Veranstaltung einen Namen.",
    )?;
    let starts_at = start_time(&input.starts_at)?;
    let location = text(&input.location, 200, "Bitte geben Sie den Ort an.")?;
    let max_per_order = input.max_per_order.unwrap_or(10);
    if !(1..=100).contains(&max_per_order) {
        return Err(Error::Invalid(
            "Die Höchstmenge je Bestellung liegt zwischen 1 und 100.",
        ));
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
            Ok((name, t.price_cents, t.capacity))
        })
        .collect::<Result<_>>()?;
    Ok(Clean {
        name,
        starts_at,
        location,
        max_per_order,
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
            sqlx::query("UPDATE events SET name = ?, starts_at = ?, location = ?, max_per_order = ? WHERE id = ?")
                .bind(event.name)
                .bind(&event.starts_at)
                .bind(event.location)
                .bind(event.max_per_order)
                .bind(id)
                .execute(&mut *tx)
                .await?;
            // A draft has no orders, so its ticket types are simply written again.
            for sql in [
                "DELETE FROM ticket_types WHERE event_id = ?",
                "DELETE FROM quotas WHERE event_id = ?",
            ] {
                sqlx::query(sql).bind(id).execute(&mut *tx).await?;
            }
            write_ticket_types(&mut tx, id, &event).await?;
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
            let id = sqlx::query(
                "INSERT INTO events (organizer_id, name, starts_at, location, max_per_order) \
                 VALUES (?, ?, ?, ?, ?)",
            )
            .bind(organizer_id)
            .bind(event.name)
            .bind(&event.starts_at)
            .bind(event.location)
            .bind(event.max_per_order)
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
    for (position, (name, price, capacity)) in input.ticket_types.iter().enumerate() {
        let quota = sqlx::query("INSERT INTO quotas (event_id, capacity) VALUES (?, ?)")
            .bind(event)
            .bind(capacity)
            .execute(&mut *c)
            .await?
            .last_insert_id();
        sqlx::query(
            "INSERT INTO ticket_types (event_id, quota_id, name, price_cents, position) VALUES (?, ?, ?, ?, ?)",
        )
        .bind(event)
        .bind(quota)
        .bind(name)
        .bind(price)
        .bind(position as u32)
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

/// The events of an organizer the actor may see, next ones first.
pub async fn list(db: &MySqlPool, actor: &Actor, organizer_id: u64) -> Result<Vec<Summary>> {
    if actor.rights_within(organizer_id).is_empty() {
        return Err(Error::Forbidden(
            "Für diesen Veranstalter sind Sie nicht freigeschaltet.",
        ));
    }
    let rows = sqlx::query(
        "SELECT e.id, e.name, DATE_FORMAT(e.starts_at, '%Y-%m-%dT%H:%i'), e.location, e.status, \
         CAST(COALESCE(SUM(q.used), 0) AS SIGNED), \
         IF(COUNT(*) = COUNT(q.capacity), CAST(SUM(q.capacity) AS SIGNED), NULL) \
         FROM events e LEFT JOIN quotas q ON q.event_id = e.id WHERE e.organizer_id = ? \
         GROUP BY e.id ORDER BY e.starts_at, e.id",
    )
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
        });
    }
    Ok(out)
}

pub async fn get(db: &MySqlPool, actor: &Actor, id: u64) -> Result<Event> {
    let mut c = db.acquire().await?;
    let (organizer_id, status) = head(&mut c, actor, id, false).await?;
    let row = sqlx::query(
        "SELECT name, DATE_FORMAT(starts_at, '%Y-%m-%dT%H:%i'), location, max_per_order FROM events WHERE id = ?",
    )
    .bind(id)
    .fetch_one(&mut *c)
    .await?;
    let types = sqlx::query(
        "SELECT t.id, t.name, t.price_cents, q.capacity, q.used FROM ticket_types t \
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
        ticket_types: types
            .into_iter()
            .map(|r| {
                Ok(TicketType {
                    id: r.try_get(0)?,
                    name: r.try_get(1)?,
                    price_cents: r.try_get(2)?,
                    capacity: r.try_get(3)?,
                    sold: r.try_get(4)?,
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
