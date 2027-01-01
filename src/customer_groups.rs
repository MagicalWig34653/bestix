//! Customer groups of an organizer: who is in them and what their tickets cost. Used by the interface and the
//! assistant. Members are named by email address; the group applies once that address has been proven.

use crate::accounts::{Actor, CUSTOMERS_MANAGE, clean_name};
use crate::crypto::DataKey;
use crate::customers;
use crate::error::{Error, Result};
use crate::events::venue_now;
use crate::orders;
use serde_json::{Value, json};
use sqlx::{MySqlPool, Row};

const MAX_PRICE_CENTS: u64 = 10_000_000;
const NAME_TAKEN: &str = "Eine Kundengruppe mit diesem Namen gibt es schon.";

fn require(actor: &Actor, organizer: u64) -> Result<()> {
    actor.require_in(organizer, None, CUSTOMERS_MANAGE)
}

/// The organizer of a group the person may manage; a group of a foreign organizer does not exist for them.
async fn organizer_of(db: &MySqlPool, actor: &Actor, group: u64) -> Result<u64> {
    let organizer: u64 =
        sqlx::query_scalar("SELECT organizer_id FROM customer_groups WHERE id = ?")
            .bind(group)
            .fetch_optional(db)
            .await?
            .ok_or(Error::NotFound)?;
    if actor.rights_within(organizer).is_empty() {
        return Err(Error::NotFound);
    }
    require(actor, organizer)?;
    Ok(organizer)
}

/// Every group with members and prices, and the events a price can be set for. Reading addresses is logged.
pub async fn list(db: &MySqlPool, key: &DataKey, actor: &Actor, organizer: u64) -> Result<Value> {
    require(actor, organizer)?;
    let mut groups = Vec::new();
    let rows =
        sqlx::query("SELECT id, name FROM customer_groups WHERE organizer_id = ? ORDER BY name")
            .bind(organizer)
            .fetch_all(db)
            .await?;
    for r in rows {
        let id: u64 = r.try_get(0)?;
        let people: Vec<(Vec<u8>, Vec<u8>, bool)> = sqlx::query_as(
            "SELECT email, email_lookup, verified_at IS NOT NULL FROM customers WHERE group_id = ? ORDER BY id",
        )
        .bind(id)
        .fetch_all(db)
        .await?;
        let mut members = Vec::new();
        for (email, lookup, registered) in people {
            sqlx::query(
                "INSERT INTO data_access_log (organizer_id, user_id, email_lookup, at) \
                 VALUES (?, ?, ?, UTC_TIMESTAMP())",
            )
            .bind(organizer)
            .bind(actor.user_id)
            .bind(lookup)
            .execute(db)
            .await?;
            members.push(json!({
                "email": key.decrypt(organizer, "customer_email", &email)?,
                "registered": registered,
            }));
        }
        let prices: Vec<Value> = sqlx::query_as::<_, (u64, u64)>(
            "SELECT ticket_type_id, price_cents FROM group_prices WHERE group_id = ? ORDER BY ticket_type_id",
        )
        .bind(id)
        .fetch_all(db)
        .await?
        .into_iter()
        .map(|(ticket, price)| json!({"ticket_type_id": ticket, "price_cents": price}))
        .collect();
        groups.push(json!({
            "id": id, "name": r.try_get::<String, _>(1)?, "members": members, "prices": prices,
        }));
    }
    let tickets = sqlx::query(concat!(
        "SELECT e.id, e.name, DATE_FORMAT(e.starts_at, '%Y-%m-%dT%H:%i'), t.id, t.name, t.price_cents \
         FROM events e JOIN ticket_types t ON t.event_id = e.id WHERE e.organizer_id = ? AND e.starts_at > ",
        venue_now!(),
        " ORDER BY e.starts_at, e.id, t.position, t.id"
    ))
    .bind(organizer)
    .fetch_all(db)
    .await?;
    let mut events: Vec<Value> = Vec::new();
    for r in tickets {
        let event: u64 = r.try_get(0)?;
        if events.last().is_none_or(|e| e["id"] != event) {
            events.push(json!({
                "id": event,
                "name": r.try_get::<String, _>(1)?,
                "starts_at": r.try_get::<String, _>(2)?,
                "ticket_types": [],
            }));
        }
        let ticket = json!({
            "id": r.try_get::<u64, _>(3)?,
            "name": r.try_get::<String, _>(4)?,
            "price_cents": r.try_get::<u64, _>(5)?,
        });
        if let Some(list) = events
            .last_mut()
            .and_then(|e| e["ticket_types"].as_array_mut())
        {
            list.push(ticket);
        }
    }
    Ok(json!({"groups": groups, "events": events}))
}

/// Creates a group, or renames the group `id` (which keeps its organizer).
pub async fn save(
    db: &MySqlPool,
    actor: &Actor,
    organizer: u64,
    id: Option<u64>,
    name: &str,
) -> Result<u64> {
    let organizer = match id {
        Some(id) => organizer_of(db, actor, id).await?,
        None => {
            require(actor, organizer)?;
            sqlx::query("SELECT id FROM organizers WHERE id = ?")
                .bind(organizer)
                .fetch_optional(db)
                .await?
                .ok_or(Error::NotFound)?;
            organizer
        }
    };
    let name = clean_name(name, 64).map_err(|e| e.at("name"))?;
    let taken = |e: sqlx::Error| match e.as_database_error() {
        Some(d) if d.is_unique_violation() => Error::Invalid(NAME_TAKEN).at("name"),
        _ => e.into(),
    };
    match id {
        Some(id) => {
            sqlx::query("UPDATE customer_groups SET name = ? WHERE id = ?")
                .bind(name)
                .bind(id)
                .execute(db)
                .await
                .map_err(taken)?;
            Ok(id)
        }
        None => Ok(
            sqlx::query("INSERT INTO customer_groups (organizer_id, name) VALUES (?, ?)")
                .bind(organizer)
                .bind(name)
                .execute(db)
                .await
                .map_err(taken)?
                .last_insert_id(),
        ),
    }
}

/// Members pay the regular price again.
pub async fn delete(db: &MySqlPool, actor: &Actor, id: u64) -> Result<()> {
    organizer_of(db, actor, id).await?;
    let members: Vec<u64> = sqlx::query_scalar("SELECT id FROM customers WHERE group_id = ?")
        .bind(id)
        .fetch_all(db)
        .await?;
    sqlx::query("DELETE FROM customer_groups WHERE id = ?")
        .bind(id)
        .execute(db)
        .await?;
    let mut c = db.acquire().await?;
    for member in members {
        customers::forget_unused(&mut c, member).await?;
    }
    Ok(())
}

/// The group's price of a ticket type; `None` takes it away. Orders already placed keep their price.
pub async fn set_price(
    db: &MySqlPool,
    actor: &Actor,
    group: u64,
    ticket_type: u64,
    price_cents: Option<u64>,
) -> Result<()> {
    let organizer = organizer_of(db, actor, group).await?;
    sqlx::query(
        "SELECT t.id FROM ticket_types t JOIN events e ON e.id = t.event_id WHERE t.id = ? AND e.organizer_id = ?",
    )
    .bind(ticket_type)
    .bind(organizer)
    .fetch_optional(db)
    .await?
    .ok_or(Error::NotFound)?;
    match price_cents {
        Some(price) if price > MAX_PRICE_CENTS => {
            return Err(Error::Invalid("Der Preis ist höher als 100.000 €."));
        }
        Some(price) => {
            sqlx::query(
                "INSERT INTO group_prices (group_id, ticket_type_id, price_cents) VALUES (?, ?, ?) \
                 ON DUPLICATE KEY UPDATE price_cents = VALUES(price_cents)",
            )
            .bind(group)
            .bind(ticket_type)
            .bind(price)
            .execute(db)
            .await?;
        }
        None => {
            sqlx::query("DELETE FROM group_prices WHERE group_id = ? AND ticket_type_id = ?")
                .bind(group)
                .bind(ticket_type)
                .execute(db)
                .await?;
        }
    }
    Ok(())
}

/// Puts the buyer with this address into a group of the organizer, or out of any with `None`. An address without
/// an account is remembered, so the group applies from the first sign-in.
pub async fn assign(
    db: &MySqlPool,
    key: &DataKey,
    actor: &Actor,
    organizer: u64,
    email: &str,
    group: Option<u64>,
) -> Result<()> {
    require(actor, organizer)?;
    if let Some(group) = group {
        sqlx::query("SELECT id FROM customer_groups WHERE id = ? AND organizer_id = ?")
            .bind(group)
            .bind(organizer)
            .fetch_optional(db)
            .await?
            .ok_or(Error::NotFound)?;
    }
    let email = orders::mail_address(email).map_err(|e| e.at("email"))?;
    let mut tx = db.begin().await?;
    let customer = customers::named(&mut tx, key, organizer, email).await?;
    sqlx::query("UPDATE customers SET group_id = ? WHERE id = ?")
        .bind(group)
        .bind(customer)
        .execute(&mut *tx)
        .await?;
    customers::forget_unused(&mut tx, customer).await?;
    tx.commit().await?;
    Ok(())
}
