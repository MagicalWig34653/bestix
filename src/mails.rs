//! Mails to buyers. A change queues its mail in the same transaction (the outbox), every replica may send what is
//! queued, and each mail is rendered when it is sent, in the organizer's wording if there is one.
//! A mail goes out at least once: if a replica dies between sending and noting it, another sends it again.

use crate::accounts::{Actor, EVENTS_MANAGE, EVENTS_VIEW};
use crate::config::Config;
use crate::crypto::DataKey;
use crate::einvoice;
use crate::error::{Error, Result};
use crate::events::venue_now;
use crate::invoices::{self, Invoice};
use crate::mail_text::{self, Frame, KINDS, Kind};
use crate::shop;
use lettre::message::header::ContentType;
use lettre::message::{Attachment, Mailbox, MultiPart, SinglePart};
use lettre::{AsyncTransport, Message};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{MySqlConnection, MySqlPool, Row};
use std::collections::{BTreeMap, BTreeSet};

/// Bound into the encryption, so a payload cannot be moved to another field.
const FIELD: &str = "mail";
/// The longest message an organizer can send.
const MESSAGE_MAX: usize = 2000;
const ATTEMPTS: u32 = 6;

fn once(kind: &str) -> bool {
    !mail_text::kind(kind).is_some_and(Kind::takes_message)
}

/// Queues a mail for an order, inside the transaction of the change it is about. A mail an order gets only once
/// is not queued twice.
pub(crate) async fn queue(
    c: &mut MySqlConnection,
    order: u64,
    kind: &str,
    payload: Option<Vec<u8>>,
) -> Result<()> {
    let once_key = once(kind).then(|| format!("{kind}:{order}"));
    sqlx::query(
        "INSERT INTO mails (organizer_id, order_id, kind, once_key, payload, next_at, created_at) \
         SELECT organizer_id, id, ?, ?, ?, UTC_TIMESTAMP(), UTC_TIMESTAMP() FROM orders WHERE id = ? \
         ON DUPLICATE KEY UPDATE once_key = once_key",
    )
    .bind(kind)
    .bind(once_key)
    .bind(payload)
    .bind(order)
    .execute(c)
    .await?;
    Ok(())
}

/// The order's confirmation, which alone can carry the link to the order: only its hash is stored elsewhere.
pub(crate) async fn queue_order(
    c: &mut MySqlConnection,
    key: &DataKey,
    organizer: u64,
    order: u64,
    token: &str,
) -> Result<()> {
    let payload = key.encrypt(organizer, FIELD, token)?;
    queue(c, order, "order", Some(payload)).await
}

/// Queues what is due by the clock: payment reminders three days before a reservation ends (not for orders
/// younger than two days), and the day-before mail from 09:00 venue time. Safe in every replica.
pub async fn queue_due(db: &MySqlPool) -> Result<()> {
    sqlx::query(
        "INSERT INTO mails (organizer_id, order_id, kind, once_key, next_at, created_at) \
         SELECT o.organizer_id, o.id, 'reminder', CONCAT('reminder:', o.id), UTC_TIMESTAMP(), UTC_TIMESTAMP() \
         FROM orders o WHERE o.status = 'reserved' AND o.reserved_until > UTC_TIMESTAMP() \
         AND o.reserved_until <= UTC_TIMESTAMP() + INTERVAL 3 DAY \
         AND o.created_at <= UTC_TIMESTAMP() - INTERVAL 2 DAY \
         AND NOT EXISTS (SELECT 1 FROM mails m WHERE m.once_key = CONCAT('reminder:', o.id)) \
         ON DUPLICATE KEY UPDATE mails.once_key = mails.once_key",
    )
    .execute(db)
    .await?;
    sqlx::query(concat!(
        "INSERT INTO mails (organizer_id, order_id, kind, once_key, next_at, created_at) \
         SELECT o.organizer_id, o.id, 'day_before', CONCAT('day_before:', o.id), UTC_TIMESTAMP(), UTC_TIMESTAMP() \
         FROM orders o JOIN events e ON e.id = o.event_id WHERE o.status = 'paid' AND e.status = 'published' \
         AND ",
        venue_now!(),
        " >= TIMESTAMP(DATE(e.starts_at)) - INTERVAL 15 HOUR AND ",
        venue_now!(),
        " < TIMESTAMP(DATE(e.starts_at)) \
         AND NOT EXISTS (SELECT 1 FROM mails m WHERE m.once_key = CONCAT('day_before:', o.id)) \
         ON DUPLICATE KEY UPDATE mails.once_key = mails.once_key"
    ))
    .execute(db)
    .await?;
    Ok(())
}

// ---- Wording -------------------------------------------------------------------------------------------------

#[derive(Serialize)]
pub struct Template {
    pub kind: &'static str,
    pub label: &'static str,
    pub when: &'static str,
    pub subject: String,
    pub body: String,
    /// Whether the organizer has their own wording.
    pub changed: bool,
    pub placeholders: Vec<&'static str>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Wording {
    pub subject: Option<String>,
    pub body: Option<String>,
}

/// The wording of an organizer's mails belongs to whoever manages all of its events.
async fn allowed(db: &MySqlPool, actor: &Actor, organizer: u64) -> Result<()> {
    actor.require_in(organizer, None, EVENTS_MANAGE)?;
    sqlx::query("SELECT id FROM organizers WHERE id = ?")
        .bind(organizer)
        .fetch_optional(db)
        .await?
        .ok_or(Error::NotFound)?;
    Ok(())
}

fn known(kind: &str) -> Result<&'static Kind> {
    mail_text::kind(kind).ok_or(Error::NotFound)
}

/// (subject, body, changed)
async fn wording(db: &MySqlPool, organizer: u64, kind: &Kind) -> Result<(String, String, bool)> {
    let own: Option<(String, String)> = sqlx::query_as(
        "SELECT subject, body FROM mail_templates WHERE organizer_id = ? AND kind = ?",
    )
    .bind(organizer)
    .bind(kind.id)
    .fetch_optional(db)
    .await?;
    Ok(match own {
        Some((subject, body)) => (subject, body, true),
        None => (kind.subject.into(), kind.body.into(), false),
    })
}

/// Every mail of an organizer, whether mails can be sent at all, and how many did not go out lately.
pub async fn read(
    db: &MySqlPool,
    actor: &Actor,
    organizer: u64,
    configured: bool,
) -> Result<Value> {
    allowed(db, actor, organizer).await?;
    let mut templates = Vec::new();
    for k in KINDS {
        let (subject, body, changed) = wording(db, organizer, k).await?;
        templates.push(Template {
            kind: k.id,
            label: k.label,
            when: k.when,
            subject,
            body,
            changed,
            placeholders: k.placeholders(),
        });
    }
    let failed: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM mails WHERE organizer_id = ? AND status = 'failed' \
         AND created_at > UTC_TIMESTAMP() - INTERVAL 7 DAY",
    )
    .bind(organizer)
    .fetch_one(db)
    .await?;
    Ok(json!({"configured": configured, "failed": failed, "templates": templates}))
}

fn clean(kind: &Kind, subject: &str, body: &str) -> Result<(String, String)> {
    let subject = subject.trim();
    let body = body.replace("\r\n", "\n").trim().to_string();
    if subject.is_empty() || subject.chars().count() > 150 || subject.chars().any(char::is_control)
    {
        return Err(
            Error::Invalid("Der Betreff braucht 1 bis 150 Zeichen in einer Zeile.").at("subject"),
        );
    }
    if body.is_empty()
        || body.chars().count() > 4000
        || body.chars().any(|c| c.is_control() && c != '\n')
    {
        return Err(Error::Invalid("Der Text braucht 1 bis 4000 Zeichen.").at("body"));
    }
    let placeholders = kind.placeholders();
    for (field, text) in [("subject", subject), ("body", body.as_str())] {
        if let Some(word) = mail_text::used(text).find(|w| !placeholders.contains(w)) {
            return Err(Error::InvalidText(format!(
                "Den Platzhalter {{{word}}} gibt es in dieser Mail nicht."
            ))
            .at(field));
        }
    }
    if kind.takes_message() && !mail_text::used(&body).any(|w| w == "nachricht") {
        return Err(Error::Invalid(
            "Der Text braucht {nachricht}: Dort steht, was Sie beim Senden schreiben.",
        )
        .at("body"));
    }
    Ok((subject.to_string(), body))
}

/// Stores the organizer's wording; the program's own wording is not stored, so it can improve.
pub async fn save(
    db: &MySqlPool,
    actor: &Actor,
    organizer: u64,
    kind: &str,
    new: &Wording,
) -> Result<()> {
    allowed(db, actor, organizer).await?;
    let kind = known(kind)?;
    let (subject, body, _) = wording(db, organizer, kind).await?;
    let (subject, body) = clean(
        kind,
        new.subject.as_deref().unwrap_or(&subject),
        new.body.as_deref().unwrap_or(&body),
    )?;
    if subject == kind.subject && body == kind.body {
        return reset(db, actor, organizer, kind.id).await;
    }
    sqlx::query(
        "INSERT INTO mail_templates (organizer_id, kind, subject, body) VALUES (?, ?, ?, ?) \
         ON DUPLICATE KEY UPDATE subject = VALUES(subject), body = VALUES(body)",
    )
    .bind(organizer)
    .bind(kind.id)
    .bind(subject)
    .bind(body)
    .execute(db)
    .await?;
    Ok(())
}

pub async fn reset(db: &MySqlPool, actor: &Actor, organizer: u64, kind: &str) -> Result<()> {
    allowed(db, actor, organizer).await?;
    let kind = known(kind)?;
    sqlx::query("DELETE FROM mail_templates WHERE organizer_id = ? AND kind = ?")
        .bind(organizer)
        .bind(kind.id)
        .execute(db)
        .await?;
    Ok(())
}

/// The mail with invented values, from the wording given or else the stored one.
pub async fn preview(
    db: &MySqlPool,
    actor: &Actor,
    organizer: u64,
    kind: &str,
    draft: &Wording,
) -> Result<Value> {
    allowed(db, actor, organizer).await?;
    let kind = known(kind)?;
    let (subject, body, _) = wording(db, organizer, kind).await?;
    let (subject, body) = clean(
        kind,
        draft.subject.as_deref().unwrap_or(&subject),
        draft.body.as_deref().unwrap_or(&body),
    )?;
    let sender = sender(db, organizer).await?;
    let latest: Option<(String, String, String, String)> = sqlx::query_as(
        "SELECT name, DATE_FORMAT(starts_at, '%Y-%m-%dT%H:%i'), location, paper FROM events \
         WHERE organizer_id = ? ORDER BY starts_at DESC LIMIT 1",
    )
    .bind(organizer)
    .fetch_optional(db)
    .await?;
    let (event, starts_at, location, paper) = latest.unwrap_or_else(|| {
        (
            "Beispielabend".into(),
            "2027-09-18T19:00".into(),
            "Stadthalle".into(),
            "mint".into(),
        )
    });
    let payment = "Bitte überweisen Sie 58,00 € bis zum 05.01.2027:\nEmpfänger: Beispiel\n\
                   IBAN: DE02 1203 0000 0000 2020 51\nVerwendungszweck: RE-2027-0001";
    let values = BTreeMap::from([
        ("name", "Robin Beispiel".to_string()),
        ("veranstaltung", event.clone()),
        ("termin", date_time(&starts_at)),
        ("ort", location),
        ("veranstalter", sender.name.clone()),
        ("bestellung", "2 × Teilnahmekarte: 58,00 €".to_string()),
        ("betrag", "58,00 €".to_string()),
        ("zahlung", payment.to_string()),
        ("rechnung", "RE-2027-0001".to_string()),
        ("link", "https://tickets.example.test/#/…".to_string()),
        (
            "nachricht",
            "Hier steht, was Sie beim Senden schreiben.".to_string(),
        ),
    ]);
    let text = mail_text::fill(&body, &values);
    Ok(json!({
        "subject": mail_text::fill(&subject, &values),
        "html": mail_text::html(&sender.frame(&event, &paper), &text),
        "text": text,
    }))
}

// ---- Messages to all participants ----------------------------------------------------------------------------

/// The organizer of a published event the actor may write to.
async fn event_for_message(db: &MySqlPool, actor: &Actor, event: u64) -> Result<u64> {
    let (organizer, status): (u64, String) =
        sqlx::query_as("SELECT organizer_id, status FROM events WHERE id = ?")
            .bind(event)
            .fetch_optional(db)
            .await?
            .ok_or(Error::NotFound)?;
    if !actor.may(organizer, Some(event), EVENTS_VIEW) {
        return Err(Error::NotFound);
    }
    actor.require_in(organizer, Some(event), EVENTS_MANAGE)?;
    if status != "published" {
        return Err(Error::Invalid(
            "Die Veranstaltung ist noch nicht veröffentlicht.",
        ));
    }
    Ok(organizer)
}

/// One order per address with a reserved or paid place.
async fn participants(db: &MySqlPool, event: u64) -> Result<Vec<u64>> {
    let orders: Vec<(u64, Vec<u8>)> = sqlx::query_as(
        "SELECT id, email_lookup FROM orders WHERE event_id = ? AND status IN ('reserved', 'paid') ORDER BY id DESC",
    )
    .bind(event)
    .fetch_all(db)
    .await?;
    let mut seen = BTreeSet::new();
    Ok(orders
        .into_iter()
        .filter_map(|(id, address)| seen.insert(address).then_some(id))
        .collect())
}

pub async fn audience(
    db: &MySqlPool,
    actor: &Actor,
    event: u64,
    configured: bool,
) -> Result<Value> {
    event_for_message(db, actor, event).await?;
    Ok(json!({"configured": configured, "recipients": participants(db, event).await?.len()}))
}

/// Queues one mail per participant and says how many.
pub async fn send_to_all(
    db: &MySqlPool,
    key: &DataKey,
    actor: &Actor,
    event: u64,
    kind: &str,
    message: &str,
    configured: bool,
) -> Result<usize> {
    let organizer = event_for_message(db, actor, event).await?;
    let kind = known(kind)?;
    if !kind.takes_message() {
        return Err(Error::Invalid("Diese Mail wird von selbst verschickt."));
    }
    let message = message.replace("\r\n", "\n").trim().to_string();
    if message.is_empty()
        || message.chars().count() > MESSAGE_MAX
        || message.chars().any(|c| c.is_control() && c != '\n')
    {
        return Err(Error::Invalid("Die Nachricht braucht 1 bis 2000 Zeichen.").at("message"));
    }
    if !configured {
        return Err(Error::Invalid(
            "Der Mailversand ist auf diesem Server noch nicht eingerichtet.",
        ));
    }
    let orders = participants(db, event).await?;
    if orders.is_empty() {
        return Err(Error::Invalid(
            "Es gibt noch niemanden, der eine Nachricht bekommen kann.",
        ));
    }
    let mut tx = db.begin().await?;
    for &order in &orders {
        let payload = key.encrypt(organizer, FIELD, &message)?;
        queue(&mut tx, order, kind.id, Some(payload)).await?;
    }
    tx.commit().await?;
    Ok(orders.len())
}

// ---- Sending -------------------------------------------------------------------------------------------------

struct Sender {
    name: String,
    contact_email: String,
    imprint_url: String,
    privacy_url: String,
    shop_domain: String,
}

impl Sender {
    fn frame<'a>(&'a self, event: &'a str, paper: &'a str) -> Frame<'a> {
        Frame {
            organizer: &self.name,
            event,
            paper,
            imprint_url: &self.imprint_url,
            privacy_url: &self.privacy_url,
        }
    }
}

async fn sender(db: &MySqlPool, organizer: u64) -> Result<Sender> {
    let (name, contact_email, imprint_url, privacy_url, shop_domain) = sqlx::query_as(
        "SELECT name, contact_email, imprint_url, privacy_url, COALESCE(shop_domain, '') FROM organizers \
         WHERE id = ?",
    )
    .bind(organizer)
    .fetch_one(db)
    .await?;
    Ok(Sender {
        name,
        contact_email,
        imprint_url,
        privacy_url,
        shop_domain,
    })
}

fn euro(cents: u64) -> String {
    let whole = (cents / 100).to_string();
    let mut grouped = String::new();
    for (i, digit) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i).is_multiple_of(3) {
            grouped.push('.');
        }
        grouped.push(digit);
    }
    format!("{grouped},{:02} €", cents % 100)
}

/// An IBAN in blocks of four, as people compare it.
pub(crate) fn grouped(iban: &str) -> String {
    let characters: Vec<char> = iban.chars().collect();
    let blocks: Vec<String> = characters.chunks(4).map(|c| c.iter().collect()).collect();
    blocks.join(" ")
}

/// "18.09.2027, 19:00 Uhr" from "2027-09-18T19:00".
pub(crate) fn date_time(value: &str) -> String {
    match (
        value.get(..4),
        value.get(5..7),
        value.get(8..10),
        value.get(11..16),
    ) {
        (Some(year), Some(month), Some(day), Some(time)) => {
            format!("{day}.{month}.{year}, {time} Uhr")
        }
        _ => value.to_string(),
    }
}

struct Due {
    id: u64,
    organizer: u64,
    order: u64,
    kind: String,
    payload: Option<Vec<u8>>,
    attempts: u32,
}

/// Takes the next mail for this replica; if it dies, another one takes it again after ten minutes.
async fn claim(db: &MySqlPool) -> Result<Option<Due>> {
    loop {
        let found = sqlx::query(
            "SELECT id, organizer_id, order_id, kind, payload, attempts FROM mails \
             WHERE status = 'queued' AND next_at <= UTC_TIMESTAMP() ORDER BY next_at, id LIMIT 1",
        )
        .fetch_optional(db)
        .await?;
        let Some(r) = found else {
            return Ok(None);
        };
        let due = Due {
            id: r.try_get(0)?,
            organizer: r.try_get(1)?,
            order: r.try_get(2)?,
            kind: r.try_get(3)?,
            payload: r.try_get(4)?,
            attempts: r.try_get(5)?,
        };
        let taken = sqlx::query(
            "UPDATE mails SET next_at = UTC_TIMESTAMP() + INTERVAL 10 MINUTE, attempts = attempts + 1 \
             WHERE id = ? AND status = 'queued' AND attempts = ?",
        )
        .bind(due.id)
        .bind(due.attempts)
        .execute(db)
        .await?;
        if taken.rows_affected() == 1 {
            return Ok(Some(due));
        }
    }
}

/// The finished message, or `None` when the order has moved on and the mail would be wrong now.
async fn compose(
    db: &MySqlPool,
    config: &Config,
    from: &Mailbox,
    due: &Due,
) -> Result<Option<Message>> {
    let order = sqlx::query(concat!(
        "SELECT o.status, o.total_cents, o.buyer_name, o.buyer_email, \
         DATE_FORMAT(o.reserved_until, '%d.%m.%Y'), e.name, DATE_FORMAT(e.starts_at, '%Y-%m-%dT%H:%i'), \
         e.location, e.paper, CAST(e.starts_at > ",
        venue_now!(),
        " AS SIGNED), o.buyer_person FROM orders o JOIN events e ON e.id = o.event_id WHERE o.id = ?"
    ))
    .bind(due.order)
    .fetch_one(db)
    .await?;
    let status: String = order.try_get(0)?;
    let coming = order.try_get::<i64, _>(9)? != 0;
    let active = matches!(status.as_str(), "reserved" | "paid");
    let still_true = match due.kind.as_str() {
        "paid" => status == "paid",
        "reminder" => status == "reserved",
        "day_before" => status == "paid" && coming,
        "order" | "cancelled" => true,
        _ => active,
    };
    if !still_true {
        return Ok(None);
    }
    let kind = known(&due.kind)?;
    let key = &config.data_key;
    let organizer = due.organizer;
    let total: u64 = order.try_get(1)?;
    let name = key.decrypt(organizer, "buyer_name", &order.try_get::<Vec<u8>, _>(2)?)?;
    let email = key.decrypt(organizer, "buyer_email", &order.try_get::<Vec<u8>, _>(3)?)?;
    let greeted = match order.try_get::<Option<Vec<u8>>, _>(10)? {
        Some(sealed) => key.decrypt(organizer, "buyer_person", &sealed)?,
        None => name.clone(),
    };
    let payable_until: String = order.try_get(4)?;
    let event: String = order.try_get(5)?;
    let payload = match &due.payload {
        Some(sealed) => key.decrypt(organizer, FIELD, sealed)?,
        None => String::new(),
    };
    let sender = sender(db, organizer).await?;
    let items: Vec<(String, u32, u64)> = sqlx::query_as(
        "SELECT name, quantity, unit_price_cents FROM order_items WHERE order_id = ? ORDER BY id",
    )
    .bind(due.order)
    .fetch_all(db)
    .await?;
    let items: Vec<String> = items
        .iter()
        .map(|(name, quantity, price)| {
            format!(
                "{quantity} × {name}: {}",
                euro(price * u64::from(*quantity))
            )
        })
        .collect();
    let invoices = invoices::read(&mut *db.acquire().await?, key, organizer, due.order).await?;
    let original = invoices.iter().find(|i| i.kind == "invoice");
    let attached: Option<&Invoice> = match due.kind.as_str() {
        "order" | "reminder" => original,
        "cancelled" => invoices.iter().find(|i| i.kind == "cancellation"),
        _ => None,
    };
    let payment = match original {
        _ if total == 0 => "Für Ihre Bestellung ist nichts zu bezahlen.".to_string(),
        Some(i) if status == "reserved" => {
            let s = &i.details.seller;
            format!(
                "Bitte überweisen Sie {} bis zum {payable_until}:\nEmpfänger: {}\nIBAN: {}\nVerwendungszweck: {}",
                euro(total),
                s.name,
                grouped(&s.iban),
                i.number
            )
        }
        _ if status == "paid" => "Die Bestellung ist bezahlt.".to_string(),
        _ => String::new(),
    };
    let link = if due.kind == "order" {
        let shop_url = shop::shop_url(&config.public_url, organizer, &sender.shop_domain);
        let hash = if shop_url.contains("#/") { "/" } else { "#/" };
        format!("{shop_url}{hash}order/{payload}")
    } else {
        String::new()
    };
    let (subject, body, _) = wording(db, organizer, kind).await?;
    let values = BTreeMap::from([
        ("name", greeted.replace(char::is_control, " ")),
        ("veranstaltung", event.clone()),
        ("termin", date_time(&order.try_get::<String, _>(6)?)),
        ("ort", order.try_get::<String, _>(7)?),
        ("veranstalter", sender.name.clone()),
        ("bestellung", items.join("\n")),
        ("betrag", euro(total)),
        ("zahlung", payment),
        (
            "rechnung",
            original.map(|i| i.number.clone()).unwrap_or_default(),
        ),
        ("link", link),
        ("nachricht", payload),
    ]);
    let text = mail_text::fill(&body, &values);
    let html = mail_text::html(
        &sender.frame(&event, &order.try_get::<String, _>(8)?),
        &text,
    );
    let unusable = || Error::Invalid("Aus diesen Angaben ließ sich keine Mail bauen.");
    let mut message = Message::builder()
        .from(Mailbox::new(Some(sender.name.clone()), from.email.clone()))
        .to(Mailbox::new(
            Some(name.replace(char::is_control, " ")),
            email.parse().map_err(|_| unusable())?,
        ))
        .subject(mail_text::fill(&subject, &values).replace(char::is_control, " "));
    if let Ok(reply_to) = sender.contact_email.parse() {
        message = message.reply_to(Mailbox::new(Some(sender.name.clone()), reply_to));
    }
    let content = MultiPart::alternative_plain_html(text, html);
    let content = match attached {
        Some(invoice) => {
            let number: String = invoice
                .number
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
                .collect();
            let pdf = ContentType::parse("application/pdf").map_err(|_| unusable())?;
            let file: SinglePart = Attachment::new(format!("Rechnung-{number}.pdf"))
                .body(einvoice::pdf(invoice)?, pdf);
            MultiPart::mixed().multipart(content).singlepart(file)
        }
        None => content,
    };
    message.multipart(content).map(Some).map_err(|_| unusable())
}

async fn finish(db: &MySqlPool, id: u64, status: &str) -> Result<()> {
    sqlx::query("UPDATE mails SET status = ?, payload = NULL WHERE id = ?")
        .bind(status)
        .bind(id)
        .execute(db)
        .await?;
    Ok(())
}

/// Sends what is queued. Does nothing without a mail server.
pub async fn send_queued(db: &MySqlPool, config: &Config) -> Result<()> {
    let Some(mail) = &config.mail else {
        return Ok(());
    };
    // News this old would only confuse, for example after the mail server was set up late.
    sqlx::query(
        "UPDATE mails SET status = 'skipped', payload = NULL \
         WHERE status = 'queued' AND created_at < UTC_TIMESTAMP() - INTERVAL 3 DAY",
    )
    .execute(db)
    .await?;
    while let Some(due) = claim(db).await? {
        let message = match compose(db, config, &mail.from, &due).await {
            Ok(Some(message)) => message,
            Ok(None) => {
                finish(db, due.id, "skipped").await?;
                continue;
            }
            // The database is away: the claim runs out and the mail is tried again.
            Err(e @ (Error::Database(_) | Error::Unavailable)) => return Err(e),
            Err(e) => {
                tracing::warn!(mail = due.id, error = e.message(), "mail not built");
                finish(db, due.id, "failed").await?;
                continue;
            }
        };
        match mail.transport.send(message).await {
            Ok(_) => finish(db, due.id, "sent").await?,
            // The server's answer may name the recipient, so only its code is logged.
            Err(e) => {
                let code = e.status().map(|c| c.to_string()).unwrap_or_default();
                tracing::warn!(mail = due.id, code, "mail not sent");
                if e.is_permanent() || due.attempts + 1 >= ATTEMPTS {
                    finish(db, due.id, "failed").await?;
                } else {
                    let minutes = [1, 5, 15, 60, 240][due.attempts.min(4) as usize];
                    sqlx::query(
                        "UPDATE mails SET next_at = UTC_TIMESTAMP() + INTERVAL ? MINUTE WHERE id = ?",
                    )
                    .bind(minutes)
                    .bind(due.id)
                    .execute(db)
                    .await?;
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn money_and_dates_are_written_the_german_way() {
        assert_eq!(
            grouped("DE02120300000000202051"),
            "DE02 1203 0000 0000 2020 51"
        );
        assert_eq!(euro(5), "0,05 €");
        assert_eq!(euro(123_456_789), "1.234.567,89 €");
        assert_eq!(date_time("2027-09-18T19:00"), "18.09.2027, 19:00 Uhr");
    }
}
