//! Money: payment by bank transfer, bank statements, refunds and reminders. The web interface and the assistant
//! both use these functions. The QR code on an invoice carries the lines of `giro_code` (EPC069-12,
//! "GiroCode"). Lock order: order, then bank transaction.

use crate::accounts::{Actor, ORDERS_VIEW, PAYMENTS_MANAGE};
use crate::crypto::DataKey;
use crate::error::{Error, Result};
use crate::events::venue_now;
use crate::statement::{self, Incoming};
use crate::{invoices, mails, orders};
use serde::{Deserialize, Serialize};
use sqlx::{MySqlConnection, MySqlPool, Row};
use std::collections::BTreeSet;

/// Bound into the encryption, so a stored booking cannot be moved to another field.
const FIELD: &str = "bank_transaction";

/// Days an order stays reserved at least after its payment was taken back.
const GRACE_DAYS: u32 = 3;

const SENT_BACK: &str =
    "Zu dieser Bestellung wurde schon Geld erstattet. Die Zahlung bleibt, wie sie ist.";

/// Text of a GiroCode. The reference is the invoice number.
pub fn giro_code(
    recipient: &str,
    iban: &str,
    bic: &str,
    cents: u64,
    reference: &str,
) -> Result<String> {
    let iban: String = iban.chars().filter(|c| !c.is_whitespace()).collect();
    let line = |value: &str, max: usize| -> String {
        value
            .chars()
            .filter(|c| !c.is_control())
            .take(max)
            .collect()
    };
    if recipient.trim().is_empty()
        || !(15..=34).contains(&iban.len())
        || !iban.bytes().all(|b| b.is_ascii_alphanumeric())
        || !(1..=99_999_999_999).contains(&cents)
    {
        return Err(Error::Invalid(
            "Für die Überweisung fehlen Empfänger, IBAN oder Betrag.",
        ));
    }
    Ok([
        "BCD",
        "002",
        "1",
        "SCT",
        &line(bic.trim(), 11),
        &line(recipient.trim(), 70),
        &iban,
        &format!("EUR{}.{:02}", cents / 100, cents % 100),
        "",
        "",
        &line(reference.trim(), 140),
    ]
    .join("\n"))
}

/// 1.234,50 €
pub fn euro(cents: i64) -> String {
    let sign = if cents < 0 { "-" } else { "" };
    let cents = cents.unsigned_abs();
    let whole = (cents / 100).to_string();
    let mut grouped = String::new();
    for (i, digit) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i).is_multiple_of(3) {
            grouped.push('.');
        }
        grouped.push(digit);
    }
    format!("{sign}{grouped},{:02} €", cents % 100)
}

// ---- Matching ------------------------------------------------------------------------------------------------

/// Whether the purpose names this invoice number. Spaces, dashes and case may differ, but the number must not
/// be part of a longer one.
fn contains_number(purpose: &str, number: &str) -> bool {
    let letters = |text: &str| -> Vec<char> {
        text.chars()
            .filter(|c| c.is_alphanumeric())
            .flat_map(char::to_lowercase)
            .collect()
    };
    let wanted = letters(number);
    if wanted.is_empty() {
        return false;
    }
    let text: Vec<char> = purpose.chars().flat_map(char::to_lowercase).collect();
    let digit = |i: usize| text.get(i).is_some_and(char::is_ascii_digit);
    (0..text.len()).any(|start| {
        if text[start] != wanted[0] || (start > 0 && digit(start - 1) && digit(start)) {
            return false;
        }
        let mut at = start;
        for &c in &wanted {
            while at < text.len() && !text[at].is_alphanumeric() {
                at += 1;
            }
            if text.get(at) != Some(&c) {
                return false;
            }
            at += 1;
        }
        !(digit(at - 1) && digit(at))
    })
}

/// A short plain number such as "7" also stands in "7 Karten": too weak to tick off an order by itself.
fn telling(number: &str) -> bool {
    number.chars().any(char::is_alphabetic)
        || number.chars().filter(char::is_ascii_digit).count() >= 6
}

/// The words of a name that say who it is.
fn name_words(name: &str) -> BTreeSet<String> {
    name.to_lowercase()
        .replace('ä', "ae")
        .replace('ö', "oe")
        .replace('ü', "ue")
        .replace('ß', "ss")
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| {
            w.len() >= 3 && !matches!(*w, "gmbh" | "mbh" | "und" | "herr" | "frau" | "prof")
        })
        .map(str::to_string)
        .collect()
}

/// What the matching knows about an order with an invoice.
struct Candidate {
    id: u64,
    number: String,
    name: String,
    status: String,
    total: i64,
}

#[derive(Serialize)]
pub struct Suggestion {
    pub order_id: u64,
    pub number: String,
    pub name: String,
    pub total_cents: i64,
    pub status: String,
}

fn suggestion(c: &Candidate) -> Suggestion {
    Suggestion {
        order_id: c.id,
        number: c.number.clone(),
        name: c.name.clone(),
        total_cents: c.total,
        status: c.status.clone(),
    }
}

/// Why a booking was not ticked off by itself: ("check" or "unmatched", sentence, orders it may belong to).
/// "unmatched" only if neither number, amount nor name point anywhere.
fn judge(
    payer: &str,
    purpose: &str,
    cents: i64,
    all: &[Candidate],
) -> (&'static str, String, Vec<Suggestion>) {
    let named: Vec<&Candidate> = all
        .iter()
        .filter(|c| contains_number(purpose, &c.number))
        .collect();
    if let [one] = named[..] {
        let reason = match one.status.as_str() {
            "paid" => format!("{} ist schon bezahlt.", one.number),
            "cancelled" => format!("{} ist storniert.", one.number),
            "expired" => format!("Die Reservierung zu {} ist abgelaufen.", one.number),
            _ if cents < one.total => format!(
                "{} ist {}. Es fehlen {}.",
                one.number,
                euro(one.total),
                euro(one.total - cents)
            ),
            _ if cents > one.total => format!(
                "{} ist {}. Es sind {} zu viel.",
                one.number,
                euro(one.total),
                euro(cents - one.total)
            ),
            _ => format!("Passt zu {}.", one.number),
        };
        return ("check", reason, vec![suggestion(one)]);
    }
    if !named.is_empty() {
        let numbers: Vec<&str> = named.iter().map(|c| c.number.as_str()).collect();
        return (
            "check",
            format!(
                "Der Verwendungszweck nennt mehrere Rechnungen: {}.",
                numbers.join(", ")
            ),
            named.iter().map(|c| suggestion(c)).collect(),
        );
    }
    let words = name_words(payer);
    let mut near: Vec<(u8, &Candidate)> = all
        .iter()
        .filter_map(|c| {
            let amount = c.total == cents;
            let name = !words.is_disjoint(&name_words(&c.name));
            // The running number alone, e.g. "Rechnung 0043".
            let digits = c
                .number
                .rsplit(|ch: char| !ch.is_ascii_digit())
                .next()
                .unwrap_or_default();
            let partial = digits.len() >= 3
                && purpose
                    .split(|ch: char| !ch.is_ascii_digit())
                    .any(|part| part == digits);
            let score = u8::from(amount) * 2 + u8::from(name) * 2 + u8::from(partial);
            (score > 0).then_some((score, c))
        })
        .collect();
    // Best fit first; of two equal ones the order still waiting for its money.
    let settled = |c: &Candidate| c.status != "reserved";
    near.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then(settled(a.1).cmp(&settled(b.1)))
            .then(a.1.id.cmp(&b.1.id))
    });
    near.truncate(5);
    if let Some((_, first)) = near.first() {
        let state = match first.status.as_str() {
            "paid" => " (schon bezahlt)",
            "cancelled" => " (storniert)",
            "expired" => " (abgelaufen)",
            _ => "",
        };
        let reason = format!(
            "Verwendungszweck ohne Rechnungsnummer. Passt vielleicht zu {}{state}.",
            first.number
        );
        return (
            "check",
            reason,
            near.iter().map(|(_, c)| suggestion(c)).collect(),
        );
    }
    (
        "unmatched",
        "Keine Rechnungsnummer, und weder Betrag noch Name passen zu einer Bestellung.".to_string(),
        Vec::new(),
    )
}

async fn candidates(
    c: &mut MySqlConnection,
    key: &DataKey,
    organizer: u64,
) -> Result<Vec<Candidate>> {
    sqlx::query(
        "SELECT o.id, i.number, o.buyer_name, o.status, CAST(o.total_cents AS SIGNED) FROM orders o \
         JOIN invoices i ON i.order_id = o.id AND i.kind = 'invoice' WHERE o.organizer_id = ? ORDER BY o.id",
    )
    .bind(organizer)
    .fetch_all(c)
    .await?
    .into_iter()
    .map(|r| {
        Ok(Candidate {
            id: r.try_get(0)?,
            number: r.try_get(1)?,
            name: key.decrypt(organizer, "buyer_name", &r.try_get::<Vec<u8>, _>(2)?)?,
            status: r.try_get(3)?,
            total: r.try_get(4)?,
        })
    })
    .collect()
}

// ---- Overview ------------------------------------------------------------------------------------------------

#[derive(Serialize)]
pub struct OrderRow {
    pub order_id: u64,
    pub number: String,
    pub name: String,
    pub event: String,
    pub status: String,
    pub total_cents: i64,
    /// What has come in and not gone back.
    pub received_cents: i64,
    /// What is to be transferred back.
    pub due_cents: i64,
    pub reserved_until: String,
    pub paid_at: Option<String>,
    pub reminded_at: Option<String>,
    /// Whether this person may change the money of this order.
    pub manage: bool,
}

#[derive(Serialize)]
pub struct Booking {
    pub id: u64,
    pub booked_on: String,
    pub amount_cents: i64,
    pub payer: String,
    pub purpose: String,
    /// "check" or "unmatched".
    pub kind: &'static str,
    pub reason: String,
    pub suggestions: Vec<Suggestion>,
}

#[derive(Serialize)]
pub struct Overview {
    pub open: Vec<OrderRow>,
    pub paid: Vec<OrderRow>,
    pub refunds: Vec<OrderRow>,
    pub review: Vec<Booking>,
    pub dismissed: Vec<Booking>,
    pub can_manage: bool,
    pub can_import: bool,
    /// Whether a mail server is set up: buyers then hear of their payment on their own.
    pub mails: bool,
}

/// Seeing needs a right somewhere within the organizer; each row is then filtered by its event.
fn within(actor: &Actor, organizer: u64, right: &str) -> Result<()> {
    if actor.rights_within(organizer).contains(&right) {
        Ok(())
    } else {
        actor.require_in(organizer, None, right)
    }
}

#[derive(Serialize, Deserialize)]
struct Stored {
    payer: String,
    iban: String,
    purpose: String,
}

pub async fn overview(
    db: &MySqlPool,
    key: &DataKey,
    actor: &Actor,
    organizer: u64,
    mails: bool,
) -> Result<Overview> {
    within(actor, organizer, ORDERS_VIEW)?;
    let can_import = actor.may(organizer, None, PAYMENTS_MANAGE);
    let mut c = db.acquire().await?;
    let mut out = Overview {
        open: Vec::new(),
        paid: Vec::new(),
        refunds: Vec::new(),
        review: Vec::new(),
        dismissed: Vec::new(),
        can_manage: actor.rights_within(organizer).contains(&PAYMENTS_MANAGE),
        can_import,
        mails,
    };
    let rows = sqlx::query(
        "SELECT o.id, o.event_id, i.number, o.buyer_name, e.name, o.status, CAST(o.total_cents AS SIGNED), \
         CAST(COALESCE((SELECT SUM(p.amount_cents) FROM payments p WHERE p.order_id = o.id), 0) AS SIGNED), \
         DATE_FORMAT(o.reserved_until, '%Y-%m-%dT%TZ'), DATE_FORMAT(o.paid_at, '%Y-%m-%dT%TZ'), \
         DATE_FORMAT(o.reminded_at, '%Y-%m-%dT%TZ') FROM orders o JOIN events e ON e.id = o.event_id \
         JOIN invoices i ON i.order_id = o.id AND i.kind = 'invoice' WHERE o.organizer_id = ? \
         ORDER BY o.reserved_until, o.id",
    )
    .bind(organizer)
    .fetch_all(&mut *c)
    .await?;
    for r in rows {
        let event: u64 = r.try_get(1)?;
        if !actor.may(organizer, Some(event), ORDERS_VIEW) {
            continue;
        }
        let status: String = r.try_get(5)?;
        let total: i64 = r.try_get(6)?;
        let received: i64 = r.try_get(7)?;
        let due = received - if status == "paid" { total } else { 0 };
        let row = || -> Result<OrderRow> {
            Ok(OrderRow {
                order_id: r.try_get(0)?,
                number: r.try_get(2)?,
                name: key.decrypt(organizer, "buyer_name", &r.try_get::<Vec<u8>, _>(3)?)?,
                event: r.try_get(4)?,
                status: status.clone(),
                total_cents: total,
                received_cents: received,
                due_cents: due.max(0),
                reserved_until: r.try_get(8)?,
                paid_at: r.try_get(9)?,
                reminded_at: r.try_get(10)?,
                manage: actor.may(organizer, Some(event), PAYMENTS_MANAGE),
            })
        };
        match status.as_str() {
            "reserved" => out.open.push(row()?),
            "paid" => out.paid.push(row()?),
            _ => {}
        }
        if due > 0 {
            out.refunds.push(row()?);
        }
    }
    // Latest payment first.
    out.paid
        .sort_by(|a, b| b.paid_at.cmp(&a.paid_at).then(b.order_id.cmp(&a.order_id)));
    if !can_import {
        return Ok(out);
    }
    let all = candidates(&mut c, key, organizer).await?;
    let rows = sqlx::query(
        "SELECT id, DATE_FORMAT(booked_on, '%Y-%m-%d'), amount_cents, details, status FROM bank_transactions \
         WHERE organizer_id = ? AND status IN ('open', 'dismissed') ORDER BY booked_on DESC, id",
    )
    .bind(organizer)
    .fetch_all(&mut *c)
    .await?;
    for r in rows {
        let data = key.decrypt(organizer, FIELD, &r.try_get::<Vec<u8>, _>(3)?)?;
        let stored: Stored = serde_json::from_str(&data)
            .map_err(|_| Error::Invalid("Eine Buchung ließ sich nicht lesen."))?;
        let cents: i64 = r.try_get(2)?;
        let (kind, reason, suggestions) = judge(&stored.payer, &stored.purpose, cents, &all);
        let booking = Booking {
            id: r.try_get(0)?,
            booked_on: r.try_get(1)?,
            amount_cents: cents,
            payer: stored.payer,
            purpose: stored.purpose,
            kind,
            reason,
            suggestions,
        };
        match r.try_get::<String, _>(4)?.as_str() {
            "open" => out.review.push(booking),
            _ => out.dismissed.push(booking),
        }
    }
    Ok(out)
}

// ---- Bank statements -----------------------------------------------------------------------------------------

#[derive(Serialize, Default)]
pub struct Imported {
    /// Orders ticked off.
    pub matched: u32,
    /// Bookings to check: something points to an order.
    pub review: u32,
    /// Bookings that fit no order.
    pub unmatched: u32,
    /// Bookings read before.
    pub duplicates: u32,
    /// Money going out, pending bookings and other currencies.
    pub ignored: u32,
}

fn shortened(text: &str, max: usize) -> String {
    text.chars()
        .filter(|c| !c.is_control() || *c == '\n')
        .take(max)
        .collect()
}

async fn add_payment(
    c: &mut MySqlConnection,
    actor: &Actor,
    order: u64,
    cents: i64,
    kind: &str,
    transaction: Option<u64>,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO payments (organizer_id, order_id, amount_cents, recorded_by, created_at, kind, transaction_id) \
         SELECT organizer_id, id, ?, ?, UTC_TIMESTAMP(), ?, ? FROM orders WHERE id = ?",
    )
    .bind(cents)
    .bind(actor.user_id)
    .bind(kind)
    .bind(transaction)
    .bind(order)
    .execute(c)
    .await?;
    Ok(())
}

/// Stores one booking and ticks off its order if number and amount leave no doubt. None: read before.
async fn take_in(
    db: &MySqlPool,
    key: &DataKey,
    actor: &Actor,
    organizer: u64,
    booking: &Incoming,
    fingerprint: [u8; 32],
    all: &[Candidate],
) -> Result<Option<bool>> {
    let data = serde_json::to_string(&Stored {
        payer: shortened(&booking.payer, 200),
        iban: shortened(&booking.iban, 40),
        purpose: shortened(&booking.purpose, 1000),
    })
    .map_err(|_| Error::Invalid("Eine Buchung ließ sich nicht speichern."))?;
    let named: Vec<&Candidate> = all
        .iter()
        .filter(|c| contains_number(&booking.purpose, &c.number))
        .collect();
    let sure = match named[..] {
        [one] if one.total == booking.cents && telling(&one.number) => Some(one),
        _ => None,
    };
    let mut c = orders::committed(db).await?;
    let mut tx = sqlx::Connection::begin(&mut *c).await?;
    let ticked = match sure {
        Some(order) => sqlx::query(
            "UPDATE orders SET status = 'paid', paid_at = UTC_TIMESTAMP() WHERE id = ? AND status = 'reserved'",
        )
        .bind(order.id)
        .execute(&mut *tx)
        .await?
        .rows_affected()
            == 1,
        None => false,
    };
    let matched = sure.filter(|_| ticked);
    let done = sqlx::query(
        "INSERT IGNORE INTO bank_transactions (organizer_id, fingerprint, booked_on, amount_cents, details, \
         status, order_id, imported_at) VALUES (?, ?, ?, ?, ?, ?, ?, UTC_TIMESTAMP())",
    )
    .bind(organizer)
    .bind(fingerprint.as_slice())
    .bind(&booking.booked_on)
    .bind(booking.cents)
    .bind(key.encrypt(organizer, FIELD, &data)?)
    .bind(if matched.is_some() { "matched" } else { "open" })
    .bind(matched.map(|o| o.id))
    .execute(&mut *tx)
    .await?;
    if done.rows_affected() == 0 {
        // Also takes back the tick.
        tx.rollback().await?;
        return Ok(None);
    }
    if let Some(order) = matched {
        add_payment(
            &mut tx,
            actor,
            order.id,
            booking.cents,
            "payment",
            Some(done.last_insert_id()),
        )
        .await?;
        mails::queue(&mut tx, order.id, "paid", None).await?;
    }
    tx.commit().await?;
    Ok(Some(matched.is_some()))
}

/// Reads a bank statement: ticks off what fits, keeps the rest for the person. Reading the same bookings again
/// changes nothing.
pub async fn import(
    db: &MySqlPool,
    key: &DataKey,
    actor: &Actor,
    organizer: u64,
    file: &[u8],
) -> Result<Imported> {
    actor.require_in(organizer, None, PAYMENTS_MANAGE)?;
    let statement = statement::read(file)?;
    let mut all = candidates(&mut *db.acquire().await?, key, organizer).await?;
    let mut out = Imported {
        ignored: statement.ignored,
        ..Default::default()
    };
    // Two equal bookings in one file are two payments.
    let mut seen = std::collections::HashMap::<String, u32>::new();
    for booking in &statement.incoming {
        let text = format!(
            "{}\u{1}{}\u{1}{}\u{1}{}\u{1}{}\u{1}{}",
            booking.booked_on,
            booking.cents,
            booking.payer,
            booking.iban,
            booking.purpose,
            booking.bank_reference
        );
        let n = seen.entry(text.clone()).or_default();
        *n += 1;
        let fingerprint = key.lookup(organizer, &format!("{text}\u{1}{n}"));
        match take_in(db, key, actor, organizer, booking, fingerprint, &all).await? {
            None => out.duplicates += 1,
            Some(false) => match judge(&booking.payer, &booking.purpose, booking.cents, &all).0 {
                "check" => out.review += 1,
                _ => out.unmatched += 1,
            },
            Some(true) => {
                out.matched += 1;
                for c in &mut all {
                    if contains_number(&booking.purpose, &c.number) {
                        c.status = "paid".to_string();
                    }
                }
            }
        }
    }
    Ok(out)
}

/// The order a booking is given to, named by id or by invoice number.
#[derive(Deserialize, Default)]
pub struct Target {
    pub order_id: Option<u64>,
    pub number: Option<String>,
}

/// (organizer, status) of a booking; who may not work with the organizer's money does not learn of it.
async fn booking_scope(c: &mut MySqlConnection, actor: &Actor, id: u64) -> Result<(u64, i64)> {
    let (organizer, cents): (u64, i64) =
        sqlx::query_as("SELECT organizer_id, amount_cents FROM bank_transactions WHERE id = ?")
            .bind(id)
            .fetch_optional(c)
            .await?
            .ok_or(Error::NotFound)?;
    if !actor.may(organizer, None, PAYMENTS_MANAGE) {
        return Err(Error::NotFound);
    }
    Ok((organizer, cents))
}

const NOT_ASSIGNED: &str = "Diese Buchung ist keiner Bestellung zugeordnet.";

const GONE: &str = "Diese Buchung ist schon erledigt. Bitte laden Sie die Seite neu.";

/// Gives a booking to an order. An open order is then paid; for any other the money is to be paid back.
pub async fn assign(
    db: &MySqlPool,
    key: &DataKey,
    actor: &Actor,
    id: u64,
    target: &Target,
) -> Result<()> {
    // Looked up on its own connection: the first statement would use up "read committed" below.
    let mut look = db.acquire().await?;
    let (organizer, cents) = booking_scope(&mut look, actor, id).await?;
    let order = match (&target.order_id, &target.number) {
        (Some(order), _) => Some(*order),
        (None, Some(number)) => {
            let wanted = number.trim().to_lowercase();
            candidates(&mut look, key, organizer)
                .await?
                .iter()
                .find(|c| c.number.to_lowercase() == wanted)
                .map(|c| c.id)
        }
        (None, None) => None,
    };
    let unknown = || Error::Invalid("Zu dieser Rechnungsnummer gibt es keine Bestellung.");
    let order = order.ok_or_else(unknown)?;
    let mut c = orders::committed(db).await?;
    let mut tx = sqlx::Connection::begin(&mut *c).await?;
    let (status, owner): (String, u64) =
        sqlx::query_as("SELECT status, organizer_id FROM orders WHERE id = ? FOR UPDATE")
            .bind(order)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or_else(unknown)?;
    if owner != organizer {
        return Err(unknown());
    }
    let done = sqlx::query(
        "UPDATE bank_transactions SET status = 'matched', order_id = ? WHERE id = ? AND status = 'open'",
    )
    .bind(order)
    .bind(id)
    .execute(&mut *tx)
    .await?;
    if done.rows_affected() == 0 {
        return Err(Error::Invalid(GONE));
    }
    if status == "reserved" {
        sqlx::query("UPDATE orders SET status = 'paid', paid_at = UTC_TIMESTAMP() WHERE id = ?")
            .bind(order)
            .execute(&mut *tx)
            .await?;
        mails::queue(&mut tx, order, "paid", None).await?;
    }
    add_payment(&mut tx, actor, order, cents, "payment", Some(id)).await?;
    tx.commit().await?;
    Ok(())
}

/// Puts a booking aside that concerns no order, or brings it back.
pub async fn set_aside(db: &MySqlPool, actor: &Actor, id: u64, aside: bool) -> Result<()> {
    let mut c = db.acquire().await?;
    booking_scope(&mut c, actor, id).await?;
    let (from, to) = if aside {
        ("open", "dismissed")
    } else {
        ("dismissed", "open")
    };
    let done = sqlx::query("UPDATE bank_transactions SET status = ? WHERE id = ? AND status = ?")
        .bind(to)
        .bind(id)
        .bind(from)
        .execute(&mut *c)
        .await?;
    if done.rows_affected() == 0 {
        return Err(Error::Invalid(GONE));
    }
    Ok(())
}

// ---- Ways back -----------------------------------------------------------------------------------------------

/// An order the actor may move money for, locked: (status, total, received, whether money went back).
async fn locked(
    tx: &mut MySqlConnection,
    actor: &Actor,
    order: u64,
) -> Result<(String, i64, i64, bool)> {
    let (organizer, event) = orders::scope(tx, actor, order).await?;
    actor.require_in(organizer, Some(event), PAYMENTS_MANAGE)?;
    let (status, total): (String, i64) = sqlx::query_as(
        "SELECT status, CAST(total_cents AS SIGNED) FROM orders WHERE id = ? FOR UPDATE",
    )
    .bind(order)
    .fetch_one(&mut *tx)
    .await?;
    let (received, refunds): (i64, i64) = sqlx::query_as(
        "SELECT CAST(COALESCE(SUM(amount_cents), 0) AS SIGNED), CAST(COALESCE(SUM(kind = 'refund'), 0) AS SIGNED) \
         FROM payments WHERE order_id = ?",
    )
    .bind(order)
    .fetch_one(tx)
    .await?;
    Ok((status, total, received, refunds > 0))
}

/// Takes back what was recorded as paid for an order, by hand or from a statement: the order is open again, the
/// bookings wait for the person again. Nothing is deleted from the history.
pub async fn take_back(db: &MySqlPool, actor: &Actor, order: u64) -> Result<()> {
    let mut c = orders::committed(db).await?;
    let mut tx = sqlx::Connection::begin(&mut *c).await?;
    let (status, total, received, refunded) = locked(&mut tx, actor, order).await?;
    if refunded {
        return Err(Error::Invalid(SENT_BACK));
    }
    let paid = status == "paid" && total > 0;
    if !paid && received <= 0 {
        return Err(Error::Invalid(
            "Zu dieser Bestellung ist keine Zahlung vermerkt.",
        ));
    }
    if received != 0 {
        add_payment(&mut tx, actor, order, -received, "reversal", None).await?;
    }
    if paid {
        reopen(&mut tx, order).await?;
    }
    sqlx::query(
        "UPDATE bank_transactions SET status = 'open', order_id = NULL WHERE order_id = ? AND status = 'matched'",
    )
    .bind(order)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

/// Takes one booking off the order it was given to; it waits for the person again. Money recorded for the order
/// otherwise stays, and the order is open again only if none is left.
pub async fn unassign(db: &MySqlPool, actor: &Actor, id: u64) -> Result<()> {
    // Looked up on its own connection: the first statement would use up "read committed" below.
    let cents;
    let order: Option<u64> = {
        let mut look = db.acquire().await?;
        cents = booking_scope(&mut look, actor, id).await?.1;
        sqlx::query_scalar(
            "SELECT order_id FROM bank_transactions WHERE id = ? AND status = 'matched'",
        )
        .bind(id)
        .fetch_optional(&mut *look)
        .await?
        .flatten()
    };
    let order = order.ok_or(Error::Invalid(NOT_ASSIGNED))?;
    let mut c = orders::committed(db).await?;
    let mut tx = sqlx::Connection::begin(&mut *c).await?;
    let (status, total, received, refunded) = locked(&mut tx, actor, order).await?;
    if refunded {
        return Err(Error::Invalid(SENT_BACK));
    }
    let done = sqlx::query(
        "UPDATE bank_transactions SET status = 'open', order_id = NULL \
         WHERE id = ? AND order_id = ? AND status = 'matched'",
    )
    .bind(id)
    .bind(order)
    .execute(&mut *tx)
    .await?;
    if done.rows_affected() == 0 {
        return Err(Error::Invalid(NOT_ASSIGNED));
    }
    add_payment(&mut tx, actor, order, -cents, "reversal", Some(id)).await?;
    if status == "paid" && total > 0 && received - cents <= 0 {
        reopen(&mut tx, order).await?;
    }
    tx.commit().await?;
    Ok(())
}

/// A paid order waits for its money again, reserved for a few days at least.
async fn reopen(tx: &mut MySqlConnection, order: u64) -> Result<()> {
    sqlx::query(
        "UPDATE orders SET status = 'reserved', paid_at = NULL, \
         reserved_until = GREATEST(reserved_until, UTC_TIMESTAMP() + INTERVAL ? DAY) WHERE id = ?",
    )
    .bind(GRACE_DAYS)
    .bind(order)
    .execute(tx)
    .await?;
    Ok(())
}

/// Notes that the person has transferred back what was due.
pub async fn refunded(db: &MySqlPool, actor: &Actor, order: u64) -> Result<()> {
    let mut c = orders::committed(db).await?;
    let mut tx = sqlx::Connection::begin(&mut *c).await?;
    let (status, total, received, _) = locked(&mut tx, actor, order).await?;
    let due = received - if status == "paid" { total } else { 0 };
    if due <= 0 {
        return Err(Error::Invalid(
            "Bei dieser Bestellung ist nichts zu erstatten.",
        ));
    }
    add_payment(&mut tx, actor, order, -due, "refund", None).await?;
    tx.commit().await?;
    Ok(())
}

// ---- Reminders -----------------------------------------------------------------------------------------------

/// A reminder for the person to send from their own mail program; this system sends no mail.
#[derive(Serialize)]
pub struct Reminder {
    pub to: String,
    pub subject: String,
    pub body: String,
}

const NOT_OPEN: &str = "Diese Bestellung ist nicht mehr offen.";

pub async fn reminder(
    db: &MySqlPool,
    key: &DataKey,
    actor: &Actor,
    order: u64,
) -> Result<Reminder> {
    let mut c = db.acquire().await?;
    let (organizer, event) = orders::scope(&mut c, actor, order).await?;
    actor.require_in(organizer, Some(event), PAYMENTS_MANAGE)?;
    let r = sqlx::query(concat!(
        "SELECT o.status, o.buyer_name, o.buyer_email, e.name, DATE_FORMAT(ADDTIME(o.reserved_until, TIMEDIFF(",
        venue_now!(),
        ", UTC_TIMESTAMP())), '%d.%m.%Y') FROM orders o JOIN events e ON e.id = o.event_id WHERE o.id = ?"
    ))
    .bind(order)
    .fetch_one(&mut *c)
    .await?;
    if r.try_get::<String, _>(0)? != "reserved" {
        return Err(Error::Invalid(NOT_OPEN));
    }
    let name = key.decrypt(organizer, "buyer_name", &r.try_get::<Vec<u8>, _>(1)?)?;
    let to = key.decrypt(organizer, "buyer_email", &r.try_get::<Vec<u8>, _>(2)?)?;
    let event: String = r.try_get(3)?;
    let until: String = r.try_get(4)?;
    let invoice = invoices::read(&mut c, key, organizer, order)
        .await?
        .into_iter()
        .find(|i| i.kind == "invoice")
        .ok_or(Error::Invalid(
            "Zu dieser Bestellung gibt es keine Rechnung.",
        ))?;
    let seller = &invoice.details.seller;
    let iban = seller
        .iban
        .chars()
        .collect::<Vec<_>>()
        .chunks(4)
        .map(|part| part.iter().collect::<String>())
        .collect::<Vec<_>>()
        .join(" ");
    let bic = if seller.bic.is_empty() {
        String::new()
    } else {
        format!("BIC: {}\n", seller.bic)
    };
    Ok(Reminder {
        to,
        subject: format!("Erinnerung: Rechnung {} für {event}", invoice.number),
        body: format!(
            "Guten Tag {name},\n\n\
             zu Ihrer Bestellung für „{event}“ ist noch keine Zahlung angekommen. \
             Bitte überweisen Sie {} bis zum {until}:\n\n\
             Empfänger: {}\nIBAN: {iban}\n{bic}Verwendungszweck: {}\n\n\
             Danach werden die reservierten Plätze wieder frei. Haben Sie schon überwiesen, ist diese Nachricht \
             erledigt.\n\nViele Grüße\n{}",
            euro(invoice.total_cents),
            seller.name,
            invoice.number,
            seller.name,
        ),
    })
}

/// Notes that a reminder went out, so nobody sends it twice.
pub async fn reminded(db: &MySqlPool, actor: &Actor, order: u64) -> Result<()> {
    let mut c = db.acquire().await?;
    let (organizer, event) = orders::scope(&mut c, actor, order).await?;
    actor.require_in(organizer, Some(event), PAYMENTS_MANAGE)?;
    let done = sqlx::query(
        "UPDATE orders SET reminded_at = UTC_TIMESTAMP() WHERE id = ? AND status = 'reserved'",
    )
    .bind(order)
    .execute(&mut *c)
    .await?;
    if done.rows_affected() == 0 {
        return Err(Error::Invalid(NOT_OPEN));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_is_found_however_it_is_typed_but_not_inside_a_longer_one() {
        for purpose in ["RE-2027-0001", "re 2027 0001 danke", "Rechnung:RE20270001."] {
            assert!(contains_number(purpose, "RE-2027-0001"), "{purpose}");
        }
        for purpose in ["RE-2027-00012", "RE-2027-001", "2027-0001"] {
            assert!(!contains_number(purpose, "RE-2027-0001"), "{purpose}");
        }
        assert!(!contains_number("112/2027", "12/2027"));
        assert!(!telling("7") && telling("RE-7") && telling("2027-0007"));
        assert_eq!(euro(-123_456_789), "-1.234.567,89 €");
    }
}
