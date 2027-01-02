//! The public shop of an organizer: what is on sale, guest orders behind the bot protection, the buyer's order
//! page, and the organizer's shop settings (own domain, legal links, what an invoice has to state).

use crate::accounts::{Actor, SETTINGS_MANAGE};
use crate::auth::{self, brake};
use crate::crypto::DataKey;
use crate::customers;
use crate::error::{Error, Result};
use crate::events::early_open;
use crate::events::venue_now;
use crate::invoices::{self, Invoice};
use crate::orders::{self, NewOrder};
use crate::payments;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{MySqlConnection, MySqlExecutor, MySqlPool, Row};
use std::collections::BTreeSet;
use std::net::IpAddr;
use std::time::Duration;
use verification::{ChallengeSpec, SigningKey};

/// Leading zero bits a buyer's browser has to find: about a second on a phone.
const BITS: u8 = 15;
/// Orders one address may place in a quarter of an hour.
const ORDERS_PER_WINDOW: i64 = 10;
/// Above this total an invoice needs the buyer's address (German small amount invoices end at 250 €).
const ADDRESS_FROM_CENTS: u64 = 25_000;

const CHECK_FAILED: &str =
    "Die Sicherheitsprüfung ist abgelaufen. Bitte senden Sie die Bestellung noch einmal.";

// ---- Settings of an organizer's shop -------------------------------------------------------------------------

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct Settings {
    /// Empty: the shop only answers on the system address.
    pub shop_domain: String,
    pub imprint_url: String,
    pub privacy_url: String,
    pub address: String,
    pub postal_code: String,
    pub city: String,
    pub tax_number: String,
    pub iban: String,
    pub bic: String,
    pub contact_name: String,
    pub contact_phone: String,
    pub contact_email: String,
}

/// Scheme and port of the system address; shop domains are reached the same way.
fn scheme_and_port(public_url: &str) -> (&str, Option<&str>) {
    let (scheme, rest) = public_url
        .split_once("://")
        .unwrap_or(("https", public_url));
    let authority = rest.split('/').next().unwrap_or_default();
    let port = authority
        .rsplit_once(':')
        .filter(|(_, p)| !p.contains(']'))
        .map(|(_, p)| p);
    (scheme, port)
}

/// The host of a `Host` header or address, lower case, without port and trailing dot.
pub fn host_name(host: &str) -> String {
    let host = host.trim().to_ascii_lowercase();
    let host = host.rsplit_once(':').map_or(host.as_str(), |(name, port)| {
        if port.bytes().all(|b| b.is_ascii_digit()) {
            name
        } else {
            host.as_str()
        }
    });
    host.trim_end_matches('.').to_string()
}

fn url_host(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    host_name(rest.split('/').next().unwrap_or_default())
}

/// What this buyer pays today: the group's price or the early one, whichever is lower.
macro_rules! price_due {
    () => {
        concat!(
            "LEAST(COALESCE(p.price_cents, t.price_cents), IF(",
            early_open!("t"),
            ", t.early_price_cents, COALESCE(p.price_cents, t.price_cents)))"
        )
    };
}
pub(crate) use price_due;

/// Where the shop shows an event; for a secret one the only way in.
pub async fn event_link(db: &MySqlPool, public_url: &str, event: u64) -> Result<String> {
    let (organizer, domain, code): (u64, String, Option<String>) = sqlx::query_as(
        "SELECT o.id, COALESCE(o.shop_domain, ''), e.access_code FROM events e \
         JOIN organizers o ON o.id = e.organizer_id WHERE e.id = ?",
    )
    .bind(event)
    .fetch_one(db)
    .await?;
    let shop = shop_url(public_url, organizer, &domain);
    let hash = if shop.contains("#/") { "/" } else { "#/" };
    let code = code.map(|c| format!("?code={c}")).unwrap_or_default();
    Ok(format!("{shop}{hash}event/{event}{code}"))
}

/// An event as the administration and assistants read it.
pub async fn event_view(db: &MySqlPool, public_url: &str, actor: &Actor, id: u64) -> Result<Value> {
    let mut event = json!(crate::events::get(db, actor, id).await?);
    event["shop_link"] = json!(event_link(db, public_url, id).await?);
    Ok(event)
}

pub fn shop_url(public_url: &str, organizer: u64, domain: &str) -> String {
    if domain.is_empty() {
        return format!("{public_url}/#/shop/{organizer}");
    }
    let (scheme, port) = scheme_and_port(public_url);
    let port = port.map(|p| format!(":{p}")).unwrap_or_default();
    format!("{scheme}://{domain}{port}/")
}

fn domain(value: &str, public_url: &str) -> Result<String> {
    let mut v = value.trim().to_ascii_lowercase();
    for scheme in ["https://", "http://"] {
        if let Some(rest) = v.strip_prefix(scheme) {
            v = rest.to_string();
        }
    }
    let v = v.trim_end_matches('/').trim_end_matches('.').to_string();
    if v.is_empty() {
        return Ok(v);
    }
    let label = |l: &str| {
        !l.is_empty()
            && l.len() <= 63
            && !l.starts_with('-')
            && !l.ends_with('-')
            && l.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
    };
    let last_is_number = v
        .rsplit('.')
        .next()
        .is_some_and(|l| l.bytes().all(|c| c.is_ascii_digit()));
    if v.len() > 253 || !v.contains('.') || !v.split('.').all(label) || last_is_number {
        return Err(Error::Invalid(
            "Bitte nur den Namen der Domain eintragen, zum Beispiel tickets.example.de.",
        ));
    }
    if v == url_host(public_url) {
        return Err(Error::Invalid(
            "Das ist die Adresse der Verwaltung. Der Shop braucht eine eigene Domain.",
        ));
    }
    Ok(v)
}

fn line(value: &str, max: usize) -> Result<String> {
    let value = value.trim();
    if value.chars().count() > max || value.chars().any(char::is_control) {
        return Err(Error::Invalid("Eine Angabe ist zu lang."));
    }
    Ok(value.to_string())
}

fn link(value: &str) -> Result<String> {
    let value = line(value, 500)?;
    if !value.is_empty() && !value.starts_with("https://") && !value.starts_with("http://") {
        return Err(Error::Invalid(
            "Ein Link beginnt mit https://, zum Beispiel https://www.example.de/impressum.",
        ));
    }
    Ok(value)
}

/// Checksum of an IBAN (ISO 13616): a mistyped account would send the buyers' money nowhere.
fn iban(value: &str) -> Result<String> {
    let v: String = value
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect::<String>()
        .to_ascii_uppercase();
    if v.is_empty() {
        return Ok(v);
    }
    let shape = (15..=34).contains(&v.len()) && v.bytes().all(|b| b.is_ascii_alphanumeric());
    let valid = shape
        && v.bytes()
            .cycle()
            .skip(4)
            .take(v.len())
            .try_fold(0u32, |rest, b| {
                let digit = (b as char).to_digit(36)?;
                Some((rest * if digit < 10 { 10 } else { 100 } + digit) % 97)
            })
            == Some(1);
    if !valid {
        return Err(Error::Invalid(
            "Die IBAN stimmt nicht. Bitte prüfen Sie die Ziffern.",
        ));
    }
    Ok(v)
}

async fn read_settings(db: impl MySqlExecutor<'_>, id: u64) -> Result<Settings> {
    let r = sqlx::query(
        "SELECT COALESCE(shop_domain, ''), imprint_url, privacy_url, address, postal_code, city, tax_number, \
         iban, bic, contact_name, contact_phone, contact_email FROM organizers WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(db)
    .await?
    .ok_or(Error::NotFound)?;
    Ok(Settings {
        shop_domain: r.try_get(0)?,
        imprint_url: r.try_get(1)?,
        privacy_url: r.try_get(2)?,
        address: r.try_get(3)?,
        postal_code: r.try_get(4)?,
        city: r.try_get(5)?,
        tax_number: r.try_get(6)?,
        iban: r.try_get(7)?,
        bic: r.try_get(8)?,
        contact_name: r.try_get(9)?,
        contact_phone: r.try_get(10)?,
        contact_email: r.try_get(11)?,
    })
}

pub async fn settings(db: &MySqlPool, actor: &Actor, id: u64) -> Result<Settings> {
    actor.require(SETTINGS_MANAGE)?;
    read_settings(db, id).await
}

/// What the organizer's shop still misses, in words for the organizer. `paid`: whether paid tickets are concerned.
async fn warnings(db: &MySqlPool, id: u64, paid: bool) -> Result<Vec<String>> {
    let s = read_settings(db, id).await?;
    let mut out = Vec::new();
    if paid && !takes_payment(db, id).await? {
        out.push(
            "Bezahlte Karten können noch nicht bestellt werden. Dafür fehlen in den Einstellungen beim Shop die \
             Angaben auf der Rechnung: Anschrift, Steuernummer, IBAN und Ansprechperson."
                .to_string(),
        );
    }
    let links = match (s.imprint_url.is_empty(), s.privacy_url.is_empty()) {
        (true, true) => "fehlen die Links zum Impressum und zur Datenschutzerklärung",
        (true, false) => "fehlt der Link zum Impressum",
        (false, true) => "fehlt der Link zur Datenschutzerklärung",
        (false, false) => "",
    };
    if !links.is_empty() {
        out.push(format!(
            "Im Shop {links}. Beides muss für Käufer erreichbar sein, bevor Sie verkaufen."
        ));
    }
    Ok(out)
}

/// The warnings for someone about to publish an event; they need no right to change the settings.
pub async fn publish_warnings(
    db: &MySqlPool,
    actor: &Actor,
    id: u64,
    paid: bool,
) -> Result<Vec<String>> {
    if actor.rights_within(id).is_empty() {
        return Err(Error::Forbidden(
            "Für diesen Veranstalter sind Sie nicht freigeschaltet.",
        ));
    }
    warnings(db, id, paid).await
}

/// The same for a stored event.
pub async fn event_warnings(db: &MySqlPool, actor: &Actor, event: u64) -> Result<Vec<String>> {
    let event = crate::events::get(db, actor, event).await?;
    let paid = event.ticket_types.iter().any(|t| t.price_cents > 0);
    publish_warnings(db, actor, event.organizer_id, paid).await
}

/// Settings plus where the shop is and what is still missing.
pub async fn settings_view(
    db: &MySqlPool,
    actor: &Actor,
    id: u64,
    public_url: &str,
) -> Result<Value> {
    let s = settings(db, actor, id).await?;
    let ready = takes_payment(db, id).await?;
    let url = shop_url(public_url, id, &s.shop_domain);
    let mut view = json!(s);
    view["shop_url"] = json!(url);
    view["ready_for_paid"] = json!(ready);
    view["warnings"] = json!(warnings(db, id, true).await?);
    Ok(view)
}

pub async fn save_settings(
    db: &mut MySqlConnection,
    actor: &Actor,
    id: u64,
    public_url: &str,
    new: &Settings,
) -> Result<()> {
    actor.require(SETTINGS_MANAGE)?;
    read_settings(&mut *db, id).await?;
    let shop_domain = domain(&new.shop_domain, public_url).map_err(|e| e.at("shop_domain"))?;
    let bic = line(&new.bic, 11)
        .map_err(|e| e.at("bic"))?
        .to_ascii_uppercase();
    if !bic.is_empty() && !matches!(bic.len(), 8 | 11) {
        return Err(Error::Invalid("Die BIC hat 8 oder 11 Zeichen.").at("bic"));
    }
    sqlx::query(
        "UPDATE organizers SET shop_domain = NULLIF(?, ''), imprint_url = ?, privacy_url = ?, address = ?, \
         postal_code = ?, city = ?, tax_number = ?, iban = ?, bic = ?, contact_name = ?, contact_phone = ?, \
         contact_email = ? WHERE id = ?",
    )
    .bind(shop_domain)
    .bind(link(&new.imprint_url).map_err(|e| e.at("imprint_url"))?)
    .bind(link(&new.privacy_url).map_err(|e| e.at("privacy_url"))?)
    .bind(line(&new.address, 200).map_err(|e| e.at("address"))?)
    .bind(line(&new.postal_code, 12).map_err(|e| e.at("postal_code"))?)
    .bind(line(&new.city, 100).map_err(|e| e.at("city"))?)
    .bind(line(&new.tax_number, 64).map_err(|e| e.at("tax_number"))?)
    .bind(iban(&new.iban).map_err(|e| e.at("iban"))?)
    .bind(bic)
    .bind(line(&new.contact_name, 100).map_err(|e| e.at("contact_name"))?)
    .bind(line(&new.contact_phone, 40).map_err(|e| e.at("contact_phone"))?)
    .bind(line(&new.contact_email, 254).map_err(|e| e.at("contact_email"))?)
    .bind(id)
    .execute(&mut *db)
    .await
    .map_err(|e| match e.as_database_error() {
        Some(d) if d.is_unique_violation() => {
            Error::Invalid("Diese Domain gehört schon zu einem anderen Veranstalter.")
                .at("shop_domain")
        }
        _ => e.into(),
    })?;
    Ok(())
}

// ---- Domain check --------------------------------------------------------------------------------------------

fn finding(ok: bool, message: impl Into<String>) -> Value {
    json!({"ok": ok, "message": message.into()})
}

fn mentions_certificate(e: &(dyn std::error::Error + 'static)) -> bool {
    std::iter::successors(Some(e), |e| e.source())
        .any(|e| e.to_string().to_ascii_lowercase().contains("certificate"))
}

/// Looks at the organizer's domain as the service sees it: does the name resolve, is the certificate valid, and
/// does the address answer with this organizer's shop.
pub async fn check_domain(
    db: &MySqlPool,
    actor: &Actor,
    id: u64,
    public_url: &str,
) -> Result<Value> {
    let domain = settings(db, actor, id).await?.shop_domain;
    if domain.is_empty() {
        return Err(Error::Invalid(
            "Bitte tragen Sie zuerst eine Domain ein und speichern Sie.",
        ));
    }
    let (scheme, port) = scheme_and_port(public_url);
    let https = scheme == "https";
    let port: u16 = port
        .and_then(|p| p.parse().ok())
        .unwrap_or(if https { 443 } else { 80 });
    let addresses: BTreeSet<IpAddr> = tokio::time::timeout(
        Duration::from_secs(5),
        tokio::net::lookup_host((domain.as_str(), port)),
    )
    .await
    .ok()
    .and_then(|r| r.ok())
    .map(|a| a.map(|a| a.ip()).collect())
    .unwrap_or_default();
    let no_certificate = if https {
        "Noch nicht geprüft."
    } else {
        "Diese Installation läuft ohne https; ein Zertifikat gibt es erst mit https."
    };
    if addresses.is_empty() {
        return Ok(json!({
            "domain": domain,
            "dns": finding(false, "Der Name ist noch nicht eingerichtet (kein DNS-Eintrag)."),
            "certificate": finding(false, "Noch nicht geprüft."),
            "reachable": finding(false, "Ohne DNS-Eintrag ist der Shop nicht erreichbar."),
        }));
    }
    let list: Vec<String> = addresses.iter().map(IpAddr::to_string).collect();
    let dns = finding(true, format!("Der Name zeigt auf {}.", list.join(", ")));
    let url = format!("{}api/shop", shop_url(public_url, id, &domain));
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(8))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| Error::Unavailable)?;
    let (certificate, reachable) = match client.get(url).send().await {
        Ok(answer) => {
            let certificate = if https {
                finding(true, "Das Zertifikat ist gültig.")
            } else {
                finding(false, no_certificate)
            };
            let body: Value = answer.json().await.unwrap_or(Value::Null);
            let reachable = if body["organizer"]["id"].as_u64() == Some(id) {
                finding(true, "Unter dieser Domain erscheint Ihr Shop.")
            } else {
                finding(
                    false,
                    "Unter dieser Domain antwortet etwas anderes als Ihr Shop. Prüfen Sie die Weiterleitung.",
                )
            };
            (certificate, reachable)
        }
        Err(e) => {
            let certificate = if https && mentions_certificate(&e) {
                finding(
                    false,
                    "Das Zertifikat fehlt, ist abgelaufen oder gehört zu einem anderen Namen.",
                )
            } else {
                finding(false, no_certificate)
            };
            (
                certificate,
                finding(
                    false,
                    "Unter dieser Domain antwortet niemand. Prüfen Sie Weiterleitung und Zertifikat.",
                ),
            )
        }
    };
    Ok(json!({"domain": domain, "dns": dns, "certificate": certificate, "reachable": reachable}))
}

// ---- What buyers see -----------------------------------------------------------------------------------------

/// The organizer whose own domain the request came in on.
pub async fn of_host(db: &MySqlPool, host: &str) -> Result<Option<u64>> {
    Ok(
        sqlx::query_scalar("SELECT id FROM organizers WHERE shop_domain = ?")
            .bind(host_name(host))
            .fetch_optional(db)
            .await?,
    )
}

async fn organizer(db: &MySqlPool, id: u64) -> Result<Value> {
    let r = sqlx::query("SELECT name, imprint_url, privacy_url FROM organizers WHERE id = ?")
        .bind(id)
        .fetch_optional(db)
        .await?
        .ok_or(Error::NotFound)?;
    Ok(json!({
        "id": id,
        "name": r.try_get::<String, _>(0)?,
        "imprint_url": r.try_get::<String, _>(1)?,
        "privacy_url": r.try_get::<String, _>(2)?,
    }))
}

struct Ticket {
    id: u64,
    name: String,
    /// What this buyer pays.
    price_cents: u64,
    /// What a guest pays.
    regular_cents: u64,
    /// None: no limit.
    remaining: Option<u64>,
    description: String,
    /// Set while the price is the early one: its last day.
    early_until: Option<String>,
    add_on: bool,
}

/// `customer`: the signed-in buyer, whose group's prices apply.
async fn tickets(db: &MySqlPool, event: u64, customer: Option<u64>) -> Result<Vec<Ticket>> {
    sqlx::query(concat!(
        "SELECT t.id, t.name, ", price_due!(), ", q.capacity, q.used, t.description, \
         t.price_cents, IF(", early_open!("t"), " AND t.early_price_cents = ", price_due!(),
         ", DATE_FORMAT(t.early_until, '%Y-%m-%d'), NULL), t.add_on FROM ticket_types t JOIN quotas q ON q.id = t.quota_id \
         LEFT JOIN group_prices p ON p.ticket_type_id = t.id \
         AND p.group_id = (SELECT group_id FROM customers WHERE id = ?) \
         WHERE t.event_id = ? ORDER BY t.position, t.id",
    ))
    .bind(customer.unwrap_or_default())
    .bind(event)
    .fetch_all(db)
    .await?
    .into_iter()
    .map(|r| {
        let capacity: Option<u32> = r.try_get(3)?;
        let used: u32 = r.try_get(4)?;
        Ok(Ticket {
            id: r.try_get(0)?,
            name: r.try_get(1)?,
            price_cents: r.try_get(2)?,
            remaining: capacity.map(|c| u64::from(c.saturating_sub(used))),
            description: r.try_get(5)?,
            regular_cents: r.try_get(6)?,
            early_until: r.try_get(7)?,
            add_on: r.try_get(8)?,
        })
    })
    .collect()
}

/// A published event that has not started yet, reached with its code if it is secret; anything else does not
/// exist for buyers.
struct OnSale {
    organizer: u64,
    name: String,
    starts_at: String,
    location: String,
    max_per_order: u32,
    summary: String,
    description: String,
    ends_at: String,
    address: String,
    paper: String,
    punch: String,
}

async fn on_sale(db: &MySqlPool, id: u64, only: Option<u64>, code: &str) -> Result<OnSale> {
    let r = sqlx::query(concat!(
        "SELECT organizer_id, name, DATE_FORMAT(starts_at, '%Y-%m-%dT%H:%i'), location, max_per_order, summary, \
         description, COALESCE(DATE_FORMAT(ends_at, '%Y-%m-%dT%H:%i'), ''), address, paper, punch FROM events WHERE id = ? AND (access_code IS NULL OR access_code = BINARY ?) AND status = 'published' \
         AND starts_at > ",
        venue_now!()
    ))
    .bind(id)
    .bind(code)
    .fetch_optional(db)
    .await?
    .ok_or(Error::NotFound)?;
    let organizer: u64 = r.try_get(0)?;
    if only.is_some_and(|o| o != organizer) {
        return Err(Error::NotFound);
    }
    Ok(OnSale {
        organizer,
        name: r.try_get(1)?,
        starts_at: r.try_get(2)?,
        location: r.try_get(3)?,
        max_per_order: r.try_get(4)?,
        summary: r.try_get(5)?,
        description: r.try_get(6)?,
        ends_at: r.try_get(7)?,
        address: r.try_get(8)?,
        paper: r.try_get(9)?,
        punch: r.try_get(10)?,
    })
}

/// Whether paid tickets can be ordered: an invoice needs the organizer's data.
async fn takes_payment(db: &MySqlPool, organizer: u64) -> Result<bool> {
    let mut c = db.acquire().await?;
    match invoices::seller(&mut c, organizer).await {
        Ok(_) => Ok(true),
        Err(Error::Invalid(_)) => Ok(false),
        Err(e) => Err(e),
    }
}

/// The shop's start page: the organizer and what is on sale.
pub async fn front(db: &MySqlPool, id: u64, customer: Option<u64>) -> Result<Value> {
    let organizer = organizer(db, id).await?;
    let rows = sqlx::query(concat!(
        "SELECT id, name, DATE_FORMAT(starts_at, '%Y-%m-%dT%H:%i'), location, paper, punch FROM events \
         WHERE organizer_id = ? AND access_code IS NULL AND status = 'published' AND starts_at > ",
        venue_now!(),
        " ORDER BY starts_at, id"
    ))
    .bind(id)
    .fetch_all(db)
    .await?;
    let mut events = Vec::new();
    for r in rows {
        let event: u64 = r.try_get(0)?;
        let tickets = tickets(db, event, customer).await?;
        events.push(json!({
            "id": event,
            "name": r.try_get::<String, _>(1)?,
            "starts_at": r.try_get::<String, _>(2)?,
            "location": r.try_get::<String, _>(3)?,
            "paper": r.try_get::<String, _>(4)?,
            "punch": r.try_get::<String, _>(5)?,
            "from_cents": tickets.iter().filter(|t| !t.add_on).map(|t| t.price_cents).min(),
            "sold_out": tickets.iter().filter(|t| !t.add_on).all(|t| t.remaining == Some(0)),
        }));
    }
    Ok(json!({"organizer": organizer, "events": events}))
}

/// The organizer of an event on sale, to know whose account applies.
pub async fn organizer_of(
    db: &MySqlPool,
    event: u64,
    only: Option<u64>,
    code: &str,
) -> Result<u64> {
    Ok(on_sale(db, event, only, code).await?.organizer)
}

pub async fn event(
    db: &MySqlPool,
    id: u64,
    only: Option<u64>,
    customer: Option<u64>,
    code: &str,
) -> Result<Value> {
    let e = on_sale(db, id, only, code).await?;
    let tickets = tickets(db, id, customer).await?;
    let paid = tickets.iter().any(|t| t.price_cents > 0);
    Ok(json!({
        "id": id,
        "name": e.name,
        "starts_at": e.starts_at,
        "location": e.location,
        "summary": e.summary,
        "description": e.description,
        "ends_at": e.ends_at,
        "address": e.address,
        "paper": e.paper,
        "punch": e.punch,
        "max_per_order": e.max_per_order,
        "open": !paid || takes_payment(db, e.organizer).await?,
        "address_from_cents": ADDRESS_FROM_CENTS,
        "organizer": organizer(db, e.organizer).await?,
        "ticket_types": tickets.iter().map(|t| json!({
            "id": t.id, "name": t.name, "price_cents": t.price_cents, "regular_cents": t.regular_cents,
            "remaining": t.remaining,
            "description": t.description,
            "early_until": t.early_until,
            "add_on": t.add_on,
        })).collect::<Vec<_>>(),
    }))
}

// ---- Bot protection ------------------------------------------------------------------------------------------

fn signing_key(key: &DataKey) -> Result<SigningKey> {
    SigningKey::new(&key.derived("shop challenge")).ok_or(Error::Unavailable)
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// A new task for the buyer's browser.
pub fn challenge(key: &DataKey) -> Result<Value> {
    let mut random = [0u8; 16];
    rand::rng().fill_bytes(&mut random);
    let spec = ChallengeSpec {
        sitekey: "shop",
        action: "order",
        host: "",
        bits: BITS,
        min_age_ms: 0,
    };
    Ok(json!({
        "challenge": signing_key(key)?.challenge(&spec, random, now_ms()),
        "bits": BITS,
    }))
}

/// Takes a solved task: it counts once, and one address only so often. Returns its id.
async fn take(
    db: &MySqlPool,
    key: &DataKey,
    ip: &str,
    challenge: &str,
    nonce: u64,
) -> Result<String> {
    signing_key(key)?
        .solve(challenge, nonce, now_ms())
        .map_err(|_| Error::Invalid(CHECK_FAILED))?;
    sqlx::query("DELETE FROM shop_challenges WHERE used_at < UTC_TIMESTAMP() - INTERVAL 15 MINUTE")
        .execute(db)
        .await?;
    let client = auth::digest(&brake::network(ip));
    let id = auth::digest(challenge);
    sqlx::query("INSERT INTO shop_challenges (id, client, used_at) VALUES (?, ?, UTC_TIMESTAMP())")
        .bind(&id)
        .bind(&client)
        .execute(db)
        .await
        .map_err(|e| match e.as_database_error() {
            Some(d) if d.is_unique_violation() => Error::Invalid(CHECK_FAILED),
            _ => e.into(),
        })?;
    // Counted after the entry is written, like the login brake: every order sees the ones placed beside it.
    let placed: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM shop_challenges WHERE client = ?")
        .bind(&client)
        .fetch_one(db)
        .await?;
    if placed > ORDERS_PER_WINDOW {
        give_back(db, &id).await?;
        return Err(Error::TooManyAttempts);
    }
    Ok(id)
}

/// An order that was not placed neither counts nor uses up its solved task.
async fn give_back(db: &MySqlPool, task: &str) -> Result<()> {
    sqlx::query("DELETE FROM shop_challenges WHERE id = ?")
        .bind(task)
        .execute(db)
        .await?;
    Ok(())
}

// ---- Ordering ------------------------------------------------------------------------------------------------

#[derive(Deserialize)]
pub struct Item {
    pub ticket_type_id: u64,
    pub quantity: u32,
}

#[derive(Deserialize)]
pub struct Purchase {
    pub event_id: u64,
    pub items: Vec<Item>,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub email: String,
    #[serde(default)]
    pub company: String,
    #[serde(default)]
    pub street: String,
    #[serde(default)]
    pub postal_code: String,
    #[serde(default)]
    pub city: String,
    #[serde(default)]
    pub newsletter: bool,
    /// The buyer expects to order with their account and its prices.
    #[serde(default)]
    pub signed_in: bool,
    /// Ordered for this company of the account, billed to its address.
    #[serde(default)]
    pub company_id: Option<u64>,
    /// From a campaign link.
    #[serde(default)]
    pub campaign: String,
    /// Of the link to a secret event.
    #[serde(default)]
    pub code: String,
    /// The link of an earlier order with a normal ticket, to buy an add-on afterwards.
    #[serde(default)]
    pub earlier_order: String,
    #[serde(default)]
    pub challenge: String,
    #[serde(default)]
    pub nonce: u64,
}

/// An order of a guest, or of the signed-in buyer `account`. Returns the secret of the order page.
pub async fn order(
    db: &MySqlPool,
    key: &DataKey,
    ip: &str,
    only: Option<u64>,
    account: Option<&customers::Session>,
    mut p: Purchase,
) -> Result<String> {
    on_sale(db, p.event_id, only, &p.code)
        .await
        .map_err(|e| match e {
            Error::NotFound => {
                Error::Invalid("Für diese Veranstaltung gibt es gerade keine Karten.")
            }
            e => e,
        })?;
    // The account decides the address the order goes to, and a company its billing address.
    let company_id = match account {
        Some(account) => {
            p.email = account.email.clone();
            if let Some(company) = p.company_id {
                let address = customers::billing(db, key, account, company).await?;
                (p.company, p.street, p.postal_code, p.city) = (
                    address.name,
                    address.street,
                    address.postal_code,
                    address.city,
                );
                if p.name.trim().is_empty() {
                    p.name = customers::profile(db, key, account).await?.name;
                }
            }
            p.company_id
        }
        None => None,
    };
    let tickets = tickets(db, p.event_id, account.map(|a| a.id)).await?;
    let total: u64 = p
        .items
        .iter()
        .filter_map(|i| {
            let t = tickets.iter().find(|t| t.id == i.ticket_type_id)?;
            Some(t.price_cents.saturating_mul(u64::from(i.quantity)))
        })
        .fold(0, u64::saturating_add);
    let needs_address = total > 0 && (total > ADDRESS_FROM_CENTS || !p.company.trim().is_empty());
    let task = take(db, key, ip, &p.challenge, p.nonce).await?;
    let given = customers::Address {
        name: p.name.clone(),
        street: if company_id.is_none() {
            p.street.clone()
        } else {
            String::new()
        },
        postal_code: if company_id.is_none() {
            p.postal_code.clone()
        } else {
            String::new()
        },
        city: if company_id.is_none() {
            p.city.clone()
        } else {
            String::new()
        },
    };
    let newsletter = p.newsletter;
    let placed = async {
        if needs_address
            && [&p.street, &p.postal_code, &p.city]
                .iter()
                .any(|v| v.trim().is_empty())
        {
            return Err(Error::Invalid(
                "Für die Rechnung brauchen wir Ihre Anschrift: Straße, Postleitzahl und Ort.",
            ));
        }
        orders::place(
            db,
            key,
            NewOrder {
                event_id: p.event_id,
                name: p.name,
                company: p.company,
                email: p.email,
                street: p.street,
                postal_code: p.postal_code,
                city: p.city,
                buyer_reference: String::new(),
                newsletter: p.newsletter,
                account: account.map(|a| orders::Account {
                    customer_id: a.id,
                    company_id,
                }),
                campaign: p.campaign,
                earlier_order: p.earlier_order,
                items: p
                    .items
                    .iter()
                    .map(|i| (i.ticket_type_id, i.quantity))
                    .collect(),
            },
        )
        .await
    }
    .await;
    match placed {
        Ok(placed) => {
            if let Some(account) = account {
                customers::ordered(db, key, account, &given, newsletter).await?;
            }
            Ok(placed.token)
        }
        Err(e) => {
            give_back(db, &task).await?;
            Err(e)
        }
    }
}

struct Found {
    id: u64,
    organizer: u64,
    event: u64,
}

async fn by_token(db: &MySqlPool, token: &str) -> Result<Found> {
    let (id, organizer, event): (u64, u64, u64) =
        sqlx::query_as("SELECT id, organizer_id, event_id FROM orders WHERE token_hash = ?")
            .bind(auth::digest(token))
            .fetch_optional(db)
            .await?
            .ok_or(Error::NotFound)?;
    Ok(Found {
        id,
        organizer,
        event,
    })
}

async fn invoice(db: &MySqlPool, key: &DataKey, found: &Found) -> Result<Option<Invoice>> {
    let mut c = db.acquire().await?;
    Ok(invoices::read(&mut c, key, found.organizer, found.id)
        .await?
        .into_iter()
        .find(|i| i.kind == "invoice"))
}

fn qr_svg(text: &str) -> Option<String> {
    let code =
        qrcode::QrCode::with_error_correction_level(text.as_bytes(), qrcode::EcLevel::M).ok()?;
    Some(
        code.render::<qrcode::render::svg::Color>()
            .min_dimensions(200, 200)
            .build(),
    )
}

/// How to pay an open invoice by bank transfer.
pub(crate) fn payment(invoice: &Invoice, total: u64) -> Value {
    let s = &invoice.details.seller;
    let qr = payments::giro_code(&s.name, &s.iban, &s.bic, total, &invoice.number)
        .ok()
        .and_then(|text| qr_svg(&text));
    json!({
        "recipient": s.name, "iban": s.iban, "bic": s.bic, "reference": invoice.number, "qr_svg": qr,
    })
}

/// The buyer's order page: what was ordered and how to pay.
pub async fn confirmation(db: &MySqlPool, key: &DataKey, token: &str) -> Result<Value> {
    let found = by_token(db, token).await?;
    let r = sqlx::query(
        "SELECT status, total_cents, DATE_FORMAT(reserved_until, '%Y-%m-%dT%TZ'), buyer_email \
         FROM orders WHERE id = ?",
    )
    .bind(found.id)
    .fetch_one(db)
    .await?;
    let status: String = r.try_get(0)?;
    let total: u64 = r.try_get(1)?;
    let email = key.decrypt(found.organizer, "buyer_email", &r.try_get::<Vec<u8>, _>(3)?)?;
    let items: Vec<Value> = sqlx::query(
        "SELECT name, quantity, unit_price_cents FROM order_items WHERE order_id = ? ORDER BY id",
    )
    .bind(found.id)
    .fetch_all(db)
    .await?
    .into_iter()
    .map(|r| {
        Ok(json!({
            "name": r.try_get::<String, _>(0)?,
            "quantity": r.try_get::<u32, _>(1)?,
            "unit_price_cents": r.try_get::<u64, _>(2)?,
        }))
    })
    .collect::<std::result::Result<_, sqlx::Error>>()?;
    let e = sqlx::query(
        "SELECT name, DATE_FORMAT(starts_at, '%Y-%m-%dT%H:%i'), location, paper, punch FROM events WHERE id = ?",
    )
    .bind(found.event)
    .fetch_one(db)
    .await?;
    let invoice = invoice(db, key, &found).await?;
    let payment = match &invoice {
        Some(i) if status == "reserved" => payment(i, total),
        _ => Value::Null,
    };
    Ok(json!({
        "status": status,
        "total_cents": total,
        "reserved_until": r.try_get::<String, _>(2)?,
        "email": email,
        "items": items,
        "event": {
            "id": found.event,
            "name": e.try_get::<String, _>(0)?,
            "starts_at": e.try_get::<String, _>(1)?,
            "location": e.try_get::<String, _>(2)?,
            "paper": e.try_get::<String, _>(3)?,
            "punch": e.try_get::<String, _>(4)?,
        },
        "organizer": organizer(db, found.organizer).await?,
        "has_invoice": invoice.is_some(),
        "payment": payment,
    }))
}

/// The invoice of an order as a PDF with its electronic data (ZUGFeRD): (file name, content).
pub async fn invoice_pdf(db: &MySqlPool, key: &DataKey, token: &str) -> Result<(String, Vec<u8>)> {
    let found = by_token(db, token).await?;
    let invoice = invoice(db, key, &found).await?.ok_or(Error::NotFound)?;
    invoice_file(db, found.organizer, &invoice).await
}

/// An issued invoice as a PDF in the design it was written with: (file name, content).
pub(crate) async fn invoice_file(
    db: &MySqlPool,
    organizer: u64,
    invoice: &Invoice,
) -> Result<(String, Vec<u8>)> {
    let (design, font) = crate::documents::of_invoice(db, organizer, invoice).await?;
    let pdf = crate::einvoice::pdf_in(invoice, &design, font.as_deref())?;
    Ok((invoices::file_name(&invoice.number), pdf))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn domains_and_accounts_are_checked() {
        let system = "https://admin.example.test";
        assert_eq!(
            domain(" https://Tickets.Example.test/ ", system).unwrap(),
            "tickets.example.test"
        );
        for bad in [
            "localhost",
            "a b.test",
            "example.test/path",
            "10.0.0.1",
            "admin.example.test",
        ] {
            assert!(domain(bad, system).is_err(), "{bad}");
        }
        assert_eq!(
            iban("de02 1203 0000 0000 2020 51").unwrap(),
            "DE02120300000000202051"
        );
        assert!(iban("DE02120300000000202052").is_err());
        assert_eq!(host_name("Shop.Example.test.:8443"), "shop.example.test");
        assert_eq!(
            shop_url("http://localhost:8080", 1, "shop.localhost"),
            "http://shop.localhost:8080/"
        );
        assert_eq!(
            shop_url("https://a.example.test", 2, ""),
            "https://a.example.test/#/shop/2"
        );
    }
}
