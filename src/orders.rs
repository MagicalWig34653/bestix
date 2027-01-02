//! Orders. A place is taken together with the order and freed exactly once, when the order expires or is
//! cancelled. All of that is decided by single statements in the database, so any number of replicas can work
//! on the same data. Lock order everywhere: order, then quotas (by id), then the invoice counter.

use crate::accounts::{Actor, ORDERS_VIEW, PAYMENTS_MANAGE};
use crate::auth;
use crate::crypto::DataKey;
use crate::error::{Error, Result};
use crate::events::{early_open, venue_now, venue_time};
use crate::invoices::{self, Details, Line, Seller};
use crate::mails;
use crate::shop::price_due;
use serde::Serialize;
use sqlx::pool::PoolConnection;
use sqlx::{Connection, MySql, MySqlConnection, MySqlPool, Row};
use std::collections::BTreeMap;

/// Days a place is held without payment.
const RESERVATION_DAYS: u32 = 14;

#[derive(Debug, Clone)]
pub struct NewOrder {
    pub event_id: u64,
    pub name: String,
    /// Empty for a private buyer; the invoice then names the person.
    pub company: String,
    pub email: String,
    /// The postal address is optional; authorities also give a reference (routing id).
    pub street: String,
    pub postal_code: String,
    pub city: String,
    pub buyer_reference: String,
    pub newsletter: bool,
    /// The signed-in buyer, decided by the service: their group's prices apply.
    pub account: Option<Account>,
    /// Code of the campaign link the buyer came through; empty or unknown ones are not counted.
    pub campaign: String,
    /// Link or secret of an earlier order, to buy an add-on afterwards; empty without.
    pub earlier_order: String,
    /// (ticket type, quantity)
    pub items: Vec<(u64, u32)>,
}

#[derive(Debug, Clone, Copy)]
pub struct Account {
    pub customer_id: u64,
    pub company_id: Option<u64>,
}

pub struct Placed {
    pub id: u64,
    /// Secret for the buyer's order link; only its hash is stored.
    pub token: String,
    pub total_cents: u64,
}

#[derive(Serialize)]
pub struct Order {
    pub id: u64,
    pub event_id: u64,
    pub status: String,
    pub buyer_name: String,
    pub buyer_email: String,
    pub buyer_address: String,
    pub total_cents: u64,
    pub reserved_until: String,
}

fn field<'a>(value: &'a str, max: usize, required: bool, message: &'static str) -> Result<&'a str> {
    let value = value.trim();
    if (required && value.is_empty())
        || value.chars().count() > max
        || value.chars().any(|c| c.is_control() && c != '\n')
    {
        return Err(Error::Invalid(message));
    }
    Ok(value)
}

/// An address that can receive the invoice and the tickets, without surrounding spaces.
pub(crate) fn mail_address(email: &str) -> Result<&str> {
    let email = email.trim();
    if email.len() > 254
        || email.chars().any(|c| c.is_whitespace() || c.is_control())
        || !email.split_once('@').is_some_and(|(local, domain)| {
            // A domain without a dot or with a one letter ending cannot receive mail.
            !local.is_empty()
                && domain.split('.').all(|label| !label.is_empty())
                && domain
                    .rsplit_once('.')
                    .is_some_and(|(_, last)| last.len() >= 2)
        })
    {
        return Err(Error::Invalid(
            "Die E-Mail-Adresse sieht nicht richtig aus.",
        ));
    }
    Ok(email)
}

/// A connection whose next transaction sees what others have committed. With the default isolation level,
/// MariaDB refuses to change a row that another order changed in the meantime.
pub(crate) async fn committed(db: &MySqlPool) -> Result<PoolConnection<MySql>> {
    let mut c = db.acquire().await?;
    sqlx::raw_sql("SET TRANSACTION ISOLATION LEVEL READ COMMITTED")
        .execute(&mut *c)
        .await?;
    Ok(c)
}

fn deadlock(e: &Error) -> bool {
    matches!(e, Error::Database(sqlx::Error::Database(d)) if d.code().as_deref() == Some("40001"))
}

/// An add-on comes once per normal ticket: one of this order, or one of an earlier order of the same address. That
/// the address is the buyer's own shows their account or the link of one of those orders.
async fn allow_add_ons(
    c: &mut MySqlConnection,
    new: &NewOrder,
    organizer: u64,
    lookup: &[u8; 32],
    normals: u64,
    add_ons: &[(u64, String, u64)],
) -> Result<()> {
    let link = new.earlier_order.trim();
    let token = link.rsplit('/').next().unwrap_or_default();
    // Locked, so two purchases for the same tickets wait for each other.
    let proven: Option<u64> = sqlx::query_scalar(
        "SELECT id FROM orders WHERE event_id = ? AND email_lookup = ? AND status IN ('reserved', 'paid') \
         AND (token_hash = ? OR email_lookup = (SELECT email_lookup FROM customers WHERE id = ? AND organizer_id = ?)) \
         ORDER BY id LIMIT 1 FOR UPDATE",
    )
    .bind(new.event_id)
    .bind(lookup.as_slice())
    .bind(auth::digest(token))
    .bind(new.account.map_or(0, |a| a.customer_id))
    .bind(organizer)
    .fetch_optional(&mut *c)
    .await?;
    if proven.is_none() && !link.is_empty() {
        return Err(Error::Invalid(
            "Zu diesem Link gibt es keine gültige Bestellung mit Ihrer E-Mail-Adresse für diese Veranstaltung.",
        ));
    }
    for (ticket, name, quantity) in add_ons {
        let (mut tickets, mut taken) = (normals, *quantity);
        if proven.is_some() {
            let (earlier, before): (i64, i64) = sqlx::query_as(
                "SELECT CAST(COALESCE(SUM(IF(t.add_on, 0, i.quantity)), 0) AS SIGNED), \
                 CAST(COALESCE(SUM(IF(t.id = ?, i.quantity, 0)), 0) AS SIGNED) FROM orders o \
                 JOIN order_items i ON i.order_id = o.id JOIN ticket_types t ON t.id = i.ticket_type_id \
                 WHERE o.event_id = ? AND o.email_lookup = ? AND o.status IN ('reserved', 'paid')",
            )
            .bind(ticket)
            .bind(new.event_id)
            .bind(lookup.as_slice())
            .fetch_one(&mut *c)
            .await?;
            tickets += earlier.unsigned_abs();
            taken += before.unsigned_abs();
        }
        if taken > tickets {
            return Err(Error::InvalidText(format!(
                "„{name}“ gibt es nur zusammen mit einer normalen Karte, je Karte einmal. Haben Sie die Karte schon früher gekauft, geben Sie den Link jener Bestellung an und dieselbe E-Mail-Adresse."
            )));
        }
    }
    Ok(())
}

/// Places an order: takes the places, stores the encrypted buyer and issues the invoice, all or nothing.
pub async fn place(db: &MySqlPool, key: &DataKey, new: NewOrder) -> Result<Placed> {
    for _ in 0..4 {
        match try_place(db, key, &new).await {
            Err(e) if deadlock(&e) => continue,
            other => return other,
        }
    }
    try_place(db, key, &new).await
}

async fn try_place(db: &MySqlPool, key: &DataKey, new: &NewOrder) -> Result<Placed> {
    let person = field(&new.name, 100, true, "Bitte geben Sie Ihren Namen an.")?;
    let company = field(&new.company, 100, false, "Der Firmenname ist zu lang.")?;
    let name = match company {
        "" => person.to_string(),
        company => format!("{company} ({person})"),
    };
    let name = name.as_str();
    let email = mail_address(&new.email)?;
    let street = field(&new.street, 200, false, "Die Anschrift ist zu lang.")?;
    let postal_code = field(&new.postal_code, 12, false, "Die Postleitzahl ist zu lang.")?;
    let city = field(&new.city, 100, false, "Der Ort ist zu lang.")?;
    let reference = field(
        &new.buyer_reference,
        100,
        false,
        "Die Referenz ist zu lang.",
    )?;
    let address = format!("{street}\n{postal_code} {city}");
    let address = address.trim();
    let mut wanted: BTreeMap<u64, u64> = BTreeMap::new();
    for (ticket, quantity) in &new.items {
        if *quantity == 0 {
            return Err(Error::Invalid("Bitte wählen Sie mindestens eine Karte."));
        }
        *wanted.entry(*ticket).or_default() += u64::from(*quantity);
    }
    if wanted.is_empty() {
        return Err(Error::Invalid("Bitte wählen Sie mindestens eine Karte."));
    }

    let mut c = committed(db).await?;
    let mut tx = c.begin().await?;
    let event = sqlx::query(
        concat!(
            "SELECT organizer_id, name, DATE_FORMAT(starts_at, '%Y-%m-%dT%H:%i'), max_per_order FROM events \
             WHERE id = ? AND status = 'published' AND starts_at > ",
            venue_now!(),
            " LOCK IN SHARE MODE"
        ),
    )
    .bind(new.event_id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(Error::Invalid(
        "Für diese Veranstaltung gibt es gerade keine Karten.",
    ))?;
    let organizer: u64 = event.try_get(0)?;
    let max: u32 = event.try_get(3)?;
    if wanted.values().sum::<u64>() > u64::from(max) {
        return Err(Error::Invalid(
            "So viele Karten auf einmal sind nicht möglich.",
        ));
    }

    let mut lines = Vec::new();
    let mut ids = Vec::new();
    // Normal tickets in this order, and the add-ons wanted: (ticket type, name, quantity).
    let mut normals = 0;
    let mut add_ons = Vec::new();
    let mut places: BTreeMap<u64, u64> = BTreeMap::new();
    for (&ticket, &quantity) in &wanted {
        let row = sqlx::query(concat!(
            "SELECT t.quota_id, t.name, ",
            price_due!(),
            ", t.tax_rate_bp, t.add_on FROM ticket_types t \
             LEFT JOIN group_prices p ON p.ticket_type_id = t.id \
             AND p.group_id = (SELECT group_id FROM customers WHERE id = ? AND organizer_id = ?) \
             WHERE t.id = ? AND t.event_id = ?",
        ))
        .bind(new.account.map_or(0, |a| a.customer_id))
        .bind(organizer)
        .bind(ticket)
        .bind(new.event_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Error::Invalid("Diese Karte gibt es nicht (mehr)."))?;
        let quota: u64 = row.try_get(0)?;
        *places.entry(quota).or_default() += quantity;
        ids.push((ticket, quota));
        if row.try_get(4)? {
            add_ons.push((ticket, row.try_get::<String, _>(1)?, quantity));
        } else {
            normals += quantity;
        }
        lines.push(Line {
            name: row.try_get(1)?,
            quantity: quantity as u32,
            unit_price_cents: row.try_get(2)?,
            tax_rate_bp: row.try_get(3)?,
        });
    }
    if !add_ons.is_empty() {
        let lookup = key.lookup(organizer, email);
        allow_add_ons(&mut tx, new, organizer, &lookup, normals, &add_ons).await?;
    }
    // Ascending quota ids, so two orders never wait for each other.
    for (quota, quantity) in &places {
        let done = sqlx::query(
            "UPDATE quotas SET used = used + ? WHERE id = ? AND (capacity IS NULL OR used + ? <= capacity)",
        )
        .bind(quantity)
        .bind(quota)
        .bind(quantity)
        .execute(&mut *tx)
        .await?;
        if done.rows_affected() == 0 {
            return Err(Error::Invalid(
                "So viele Plätze sind nicht mehr frei (ausverkauft).",
            ));
        }
    }
    let total: u64 = lines
        .iter()
        .map(|l| l.unit_price_cents * u64::from(l.quantity))
        .sum();
    let token = auth::secret();
    // Free tickets need neither payment nor invoice. The reservation ends the day before the event at the latest.
    let status = if total == 0 { "paid" } else { "reserved" };
    let id = sqlx::query(
        concat!("INSERT INTO orders (organizer_id, event_id, token_hash, status, buyer_name, buyer_email, buyer_address, \
         email_lookup, total_cents, newsletter, created_at, reserved_until, paid_at) \
         SELECT ?, id, ?, ?, ?, ?, ?, ?, ?, ?, UTC_TIMESTAMP(), \
         GREATEST(UTC_TIMESTAMP() + INTERVAL 1 HOUR, \
                  LEAST(UTC_TIMESTAMP() + INTERVAL ? DAY, \
                        SUBTIME(starts_at - INTERVAL 1 DAY, TIMEDIFF(", venue_now!(), ", UTC_TIMESTAMP())))), \
         IF(? = 'paid', UTC_TIMESTAMP(), NULL) FROM events WHERE id = ?"),
    )
    .bind(organizer)
    .bind(auth::digest(&token))
    .bind(status)
    .bind(key.encrypt(organizer, "buyer_name", name)?)
    .bind(key.encrypt(organizer, "buyer_email", email)?)
    .bind(key.encrypt(organizer, "buyer_address", address)?)
    .bind(key.lookup(organizer, email).as_slice())
    .bind(total)
    .bind(new.newsletter)
    .bind(RESERVATION_DAYS)
    .bind(status)
    .bind(new.event_id)
    .execute(&mut *tx)
    .await?
    .last_insert_id();
    if !company.is_empty() {
        sqlx::query("UPDATE orders SET buyer_person = ? WHERE id = ?")
            .bind(key.encrypt(organizer, "buyer_person", person)?)
            .bind(id)
            .execute(&mut *tx)
            .await?;
    }
    if let Some(company) = new.account.and_then(|a| a.company_id) {
        sqlx::query("UPDATE orders SET company_id = ? WHERE id = ?")
            .bind(company)
            .bind(id)
            .execute(&mut *tx)
            .await?;
    }
    if !new.campaign.is_empty() {
        sqlx::query(
            "UPDATE orders SET campaign_id = (SELECT id FROM campaign_links WHERE code = ? AND event_id = ?) \
             WHERE id = ?",
        )
        .bind(&new.campaign)
        .bind(new.event_id)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    }
    for ((ticket, quota), line) in ids.iter().zip(&lines) {
        sqlx::query(
            "INSERT INTO order_items (order_id, ticket_type_id, quota_id, name, quantity, unit_price_cents, \
             tax_rate_bp) VALUES (?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(id)
        .bind(ticket)
        .bind(quota)
        .bind(&line.name)
        .bind(line.quantity)
        .bind(line.unit_price_cents)
        .bind(line.tax_rate_bp)
        .execute(&mut *tx)
        .await?;
    }
    if total > 0 {
        let seller: Seller = invoices::seller(&mut tx, organizer).await?;
        // The day on the organizer's calendar, as the order page shows it.
        let due_date: String = sqlx::query_scalar(concat!(
            "SELECT DATE_FORMAT(",
            venue_time!("reserved_until"),
            ", '%Y-%m-%d') FROM orders WHERE id = ?"
        ))
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
        let details = Details {
            seller,
            buyer_name: name.to_string(),
            buyer_email: email.to_string(),
            buyer_address: street.to_string(),
            buyer_postal_code: postal_code.to_string(),
            buyer_city: city.to_string(),
            buyer_reference: reference.to_string(),
            due_date,
            event_name: event.try_get(1)?,
            event_starts_at: event.try_get(2)?,
            lines,
        };
        invoices::issue(&mut tx, key, organizer, id, total as i64, &details).await?;
    }
    mails::queue_order(&mut tx, key, organizer, id, &token).await?;
    tx.commit().await?;
    Ok(Placed {
        id,
        token,
        total_cents: total,
    })
}

/// Frees the places of an order whose status has just left "reserved" or "paid", and cancels its invoice.
async fn release(c: &mut MySqlConnection, order: u64) -> Result<()> {
    let places: Vec<(u64, i64)> = sqlx::query_as(
        "SELECT quota_id, CAST(SUM(quantity) AS SIGNED) FROM order_items WHERE order_id = ? \
         GROUP BY quota_id ORDER BY quota_id",
    )
    .bind(order)
    .fetch_all(&mut *c)
    .await?;
    for (quota, quantity) in places {
        sqlx::query("UPDATE quotas SET used = used - ? WHERE id = ?")
            .bind(quantity)
            .bind(quota)
            .execute(&mut *c)
            .await?;
    }
    invoices::cancel(c, order).await?;
    mails::queue(c, order, "cancelled", None).await
}

/// Ends reservations past their deadline. Every replica may call this at any time.
pub async fn expire_due(db: &MySqlPool) -> Result<u64> {
    let due: Vec<u64> = sqlx::query_scalar(
        "SELECT id FROM orders WHERE status = 'reserved' AND reserved_until < UTC_TIMESTAMP() ORDER BY id LIMIT 500",
    )
    .fetch_all(db)
    .await?;
    let mut expired = 0;
    let mut failed = None;
    for id in due {
        match expire(db, id).await {
            Ok(true) => expired += 1,
            Ok(false) => {}
            // Picked up again in the next run.
            Err(e) if deadlock(&e) => {}
            // One broken order must not keep the places of all later ones.
            Err(e) => failed = failed.or(Some(e)),
        }
    }
    match failed {
        Some(e) => Err(e),
        None => Ok(expired),
    }
}

async fn expire(db: &MySqlPool, id: u64) -> Result<bool> {
    let mut c = committed(db).await?;
    let mut tx = c.begin().await?;
    let done = sqlx::query(
        "UPDATE orders SET status = 'expired', closed_at = UTC_TIMESTAMP() \
         WHERE id = ? AND status = 'reserved' AND reserved_until < UTC_TIMESTAMP()",
    )
    .bind(id)
    .execute(&mut *tx)
    .await?;
    if done.rows_affected() == 0 {
        return Ok(false);
    }
    release(&mut tx, id).await?;
    tx.commit().await?;
    Ok(true)
}

/// (organizer, event) of an order the actor may see; otherwise it does not exist for them.
pub(crate) async fn scope(c: &mut MySqlConnection, actor: &Actor, id: u64) -> Result<(u64, u64)> {
    let (organizer, event): (u64, u64) =
        sqlx::query_as("SELECT organizer_id, event_id FROM orders WHERE id = ?")
            .bind(id)
            .fetch_optional(c)
            .await?
            .ok_or(Error::NotFound)?;
    if !actor.may(organizer, Some(event), ORDERS_VIEW) {
        return Err(Error::NotFound);
    }
    Ok((organizer, event))
}

/// Records the payment of the full amount.
pub async fn mark_paid(db: &MySqlPool, actor: &Actor, id: u64) -> Result<()> {
    let mut c = committed(db).await?;
    let mut tx = c.begin().await?;
    let (organizer, event) = scope(&mut tx, actor, id).await?;
    actor.require_in(organizer, Some(event), PAYMENTS_MANAGE)?;
    let done = sqlx::query(
        "UPDATE orders SET status = 'paid', paid_at = UTC_TIMESTAMP() WHERE id = ? AND status = 'reserved'",
    )
    .bind(id)
    .execute(&mut *tx)
    .await?;
    if done.rows_affected() == 0 {
        return Err(Error::Invalid("Diese Bestellung ist nicht mehr offen."));
    }
    sqlx::query(
        "INSERT INTO payments (organizer_id, order_id, amount_cents, recorded_by, created_at) \
         SELECT organizer_id, id, total_cents, ?, UTC_TIMESTAMP() FROM orders WHERE id = ?",
    )
    .bind(actor.user_id)
    .bind(id)
    .execute(&mut *tx)
    .await?;
    mails::queue(&mut tx, id, "paid", None).await?;
    tx.commit().await?;
    Ok(())
}

/// Cancels an open or paid order. A refund is transferred by hand.
pub async fn cancel(db: &MySqlPool, actor: &Actor, id: u64) -> Result<()> {
    let mut c = committed(db).await?;
    let mut tx = c.begin().await?;
    let (organizer, event) = scope(&mut tx, actor, id).await?;
    actor.require_in(organizer, Some(event), PAYMENTS_MANAGE)?;
    let done = sqlx::query(
        "UPDATE orders SET status = 'cancelled', closed_at = UTC_TIMESTAMP() \
         WHERE id = ? AND status IN ('reserved', 'paid')",
    )
    .bind(id)
    .execute(&mut *tx)
    .await?;
    if done.rows_affected() == 0 {
        return Err(Error::Invalid("Diese Bestellung ist schon beendet."));
    }
    release(&mut tx, id).await?;
    tx.commit().await?;
    Ok(())
}

async fn read(c: &mut MySqlConnection, key: &DataKey, organizer: u64, id: u64) -> Result<Order> {
    let r = sqlx::query(
        "SELECT event_id, status, buyer_name, buyer_email, buyer_address, total_cents, \
         DATE_FORMAT(reserved_until, '%Y-%m-%dT%TZ') FROM orders WHERE id = ?",
    )
    .bind(id)
    .fetch_one(c)
    .await?;
    Ok(Order {
        id,
        event_id: r.try_get(0)?,
        status: r.try_get(1)?,
        buyer_name: key.decrypt(organizer, "buyer_name", &r.try_get::<Vec<u8>, _>(2)?)?,
        buyer_email: key.decrypt(organizer, "buyer_email", &r.try_get::<Vec<u8>, _>(3)?)?,
        buyer_address: key.decrypt(organizer, "buyer_address", &r.try_get::<Vec<u8>, _>(4)?)?,
        total_cents: r.try_get(5)?,
        reserved_until: r.try_get(6)?,
    })
}

pub async fn get(db: &MySqlPool, key: &DataKey, actor: &Actor, id: u64) -> Result<Order> {
    let mut c = db.acquire().await?;
    let (organizer, _) = scope(&mut c, actor, id).await?;
    read(&mut c, key, organizer, id).await
}

/// The orders of one exactly named address; every call is logged. There is no listing or partial search.
pub async fn by_email(
    db: &MySqlPool,
    key: &DataKey,
    actor: &Actor,
    organizer: u64,
    email: &str,
) -> Result<Vec<Order>> {
    actor.require_in(organizer, None, ORDERS_VIEW)?;
    let lookup = key.lookup(organizer, email);
    let mut c = db.acquire().await?;
    sqlx::query(
        "INSERT INTO data_access_log (organizer_id, user_id, email_lookup, at) VALUES (?, ?, ?, UTC_TIMESTAMP())",
    )
    .bind(organizer)
    .bind(actor.user_id)
    .bind(lookup.as_slice())
    .execute(&mut *c)
    .await?;
    let ids: Vec<u64> = sqlx::query_scalar(
        "SELECT id FROM orders WHERE organizer_id = ? AND email_lookup = ? ORDER BY id",
    )
    .bind(organizer)
    .bind(lookup.as_slice())
    .fetch_all(&mut *c)
    .await?;
    let mut out = Vec::new();
    for id in ids {
        out.push(read(&mut c, key, organizer, id).await?);
    }
    Ok(out)
}
