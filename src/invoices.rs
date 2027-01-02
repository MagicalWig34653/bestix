//! Invoices: numbered without gaps per organizer, written once, never changed. A cancellation is its own
//! invoice with the negated amount. The printed content is stored encrypted.

use crate::accounts::{Actor, ORDERS_VIEW, PAYMENTS_MANAGE};
use crate::crypto::DataKey;
use crate::documents;
use crate::error::{Error, Result};
use crate::events::{venue_now, venue_time};
use crate::orders;
use serde::{Deserialize, Serialize};
use sqlx::{MySqlConnection, MySqlPool, Row};

/// Bound into the encryption, so a snapshot cannot be moved to another field.
const FIELD: &str = "invoice";

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Seller {
    pub name: String,
    /// Street and number.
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

#[derive(Serialize, Deserialize)]
pub struct Line {
    pub name: String,
    pub quantity: u32,
    /// Including tax.
    pub unit_price_cents: u64,
    /// Basis points: 1900 is 19 %.
    pub tax_rate_bp: u32,
}

/// Everything printed on an invoice, as it was on the day of issue.
#[derive(Serialize, Deserialize)]
pub struct Details {
    pub seller: Seller,
    pub buyer_name: String,
    pub buyer_email: String,
    /// Street and number; may be empty.
    pub buyer_address: String,
    #[serde(default)]
    pub buyer_postal_code: String,
    #[serde(default)]
    pub buyer_city: String,
    /// What the buyer wants quoted, e.g. the routing id of an authority.
    #[serde(default)]
    pub buyer_reference: String,
    /// Latest day of payment (YYYY-MM-DD).
    #[serde(default)]
    pub due_date: String,
    pub event_name: String,
    pub event_starts_at: String,
    pub lines: Vec<Line>,
}

#[derive(Serialize)]
pub struct Invoice {
    pub number: String,
    pub kind: String,
    /// Negative for a cancellation.
    pub total_cents: i64,
    /// Number of the invoice a cancellation takes back.
    pub cancels: Option<String>,
    pub issued_at: String,
    /// The invoice date: the day of issue in Germany (YYYY-MM-DD).
    pub issued_on: String,
    /// The design it was issued with, as JSON.
    #[serde(skip)]
    pub design: Option<String>,
    pub details: Details,
}

/// The organizer's own data; an invoice is never issued with gaps in it, because it cannot be changed later.
pub(crate) async fn seller(c: &mut MySqlConnection, organizer: u64) -> Result<Seller> {
    let r = sqlx::query(
        "SELECT name, address, postal_code, city, tax_number, iban, bic, contact_name, contact_phone, \
         contact_email FROM organizers WHERE id = ?",
    )
    .bind(organizer)
    .fetch_one(c)
    .await?;
    let seller = Seller {
        name: r.try_get(0)?,
        address: r.try_get(1)?,
        postal_code: r.try_get(2)?,
        city: r.try_get(3)?,
        tax_number: r.try_get(4)?,
        iban: r.try_get(5)?,
        bic: r.try_get(6)?,
        contact_name: r.try_get(7)?,
        contact_phone: r.try_get(8)?,
        contact_email: r.try_get(9)?,
    };
    let needed = [
        &seller.address,
        &seller.postal_code,
        &seller.city,
        &seller.tax_number,
        &seller.iban,
        &seller.contact_name,
        &seller.contact_phone,
        &seller.contact_email,
    ];
    if needed.iter().any(|v| v.trim().is_empty()) {
        return Err(Error::Invalid(
            "Bezahlte Karten gibt es noch nicht: Beim Veranstalter fehlen Angaben für die Rechnung.",
        ));
    }
    Ok(seller)
}

/// `{year}` and `{number}` or `{number:4}` (at least four digits).
fn format_number(format: &str, year: u32, number: u64) -> String {
    let mut out = format.replace("{year}", &year.to_string());
    if let Some(start) = out.find("{number")
        && let Some(length) = out[start..].find('}')
    {
        let width: usize = out[start..start + length]
            .split_once(':')
            .and_then(|(_, w)| w.parse().ok())
            .unwrap_or(1);
        out.replace_range(start..=start + length, &format!("{number:0width$}"));
    } else {
        out.push_str(&number.to_string());
    }
    out
}

/// The next number. The counter row stays locked until the transaction ends, so a number is only used up
/// together with its invoice.
async fn next_number(c: &mut MySqlConnection, organizer: u64) -> Result<String> {
    // The year on the organizer's calendar; timestamps are stored in UTC.
    let (format, year): (String, i32) = sqlx::query_as(concat!(
        "SELECT invoice_format, YEAR(",
        venue_now!(),
        ") FROM organizers WHERE id = ?"
    ))
    .bind(organizer)
    .fetch_one(&mut *c)
    .await?;
    let year = year as u32;
    let counted = if format.contains("{year}") { year } else { 0 };
    sqlx::query(
        "INSERT INTO invoice_counters (organizer_id, year, last_number) VALUES (?, ?, 1) \
         ON DUPLICATE KEY UPDATE last_number = last_number + 1",
    )
    .bind(organizer)
    .bind(counted)
    .execute(&mut *c)
    .await?;
    let number: u64 = sqlx::query_scalar(
        "SELECT last_number FROM invoice_counters WHERE organizer_id = ? AND year = ?",
    )
    .bind(organizer)
    .bind(counted)
    .fetch_one(c)
    .await?;
    Ok(format_number(&format, year, number))
}

pub(crate) async fn issue(
    c: &mut MySqlConnection,
    key: &DataKey,
    organizer: u64,
    order: u64,
    total_cents: i64,
    details: &Details,
) -> Result<()> {
    let data = serde_json::to_string(details)
        .map_err(|_| Error::Invalid("Die Rechnung ließ sich nicht erstellen."))?;
    let data = key.encrypt(organizer, FIELD, &data)?;
    let design = documents::snapshot(c, organizer).await?;
    let number = next_number(c, organizer).await?;
    sqlx::query(
        "INSERT INTO invoices (organizer_id, order_id, kind, number, total_cents, data, design, issued_at) \
         VALUES (?, ?, 'invoice', ?, ?, ?, ?, UTC_TIMESTAMP())",
    )
    .bind(organizer)
    .bind(order)
    .bind(number)
    .bind(total_cents)
    .bind(data)
    .bind(design)
    .execute(c)
    .await?;
    Ok(())
}

/// Takes back the invoice of an order, if it has one.
pub(crate) async fn cancel(c: &mut MySqlConnection, order: u64) -> Result<()> {
    let found: Option<(u64, u64)> = sqlx::query_as(
        "SELECT id, organizer_id FROM invoices WHERE order_id = ? AND kind = 'invoice'",
    )
    .bind(order)
    .fetch_optional(&mut *c)
    .await?;
    let Some((original, organizer)) = found else {
        return Ok(());
    };
    let number = next_number(c, organizer).await?;
    sqlx::query(
        "INSERT INTO invoices (organizer_id, order_id, kind, number, cancels_id, total_cents, data, design, issued_at) \
         SELECT organizer_id, order_id, 'cancellation', ?, id, -total_cents, data, design, UTC_TIMESTAMP() \
         FROM invoices WHERE id = ?",
    )
    .bind(number)
    .bind(original)
    .execute(c)
    .await?;
    Ok(())
}

pub async fn of_order(
    db: &MySqlPool,
    key: &DataKey,
    actor: &Actor,
    order: u64,
) -> Result<Vec<Invoice>> {
    let mut c = db.acquire().await?;
    let (organizer, _) = orders::scope(&mut c, actor, order).await?;
    read(&mut c, key, organizer, order).await
}

/// The invoices of an order, for callers that have already decided who may see them.
pub(crate) async fn read(
    c: &mut MySqlConnection,
    key: &DataKey,
    organizer: u64,
    order: u64,
) -> Result<Vec<Invoice>> {
    let rows = sqlx::query(
        concat!(
            "SELECT i.number, i.kind, i.total_cents, o.number, DATE_FORMAT(i.issued_at, '%Y-%m-%dT%TZ'), i.data, i.design, \
             DATE_FORMAT(",
            venue_time!("i.issued_at"),
            ", '%Y-%m-%d') FROM invoices i LEFT JOIN invoices o ON o.id = i.cancels_id WHERE i.order_id = ? ORDER BY i.id"
        ),
    )
    .bind(order)
    .fetch_all(c)
    .await?;
    rows.into_iter()
        .map(|r| {
            let data = key.decrypt(organizer, FIELD, &r.try_get::<Vec<u8>, _>(5)?)?;
            Ok(Invoice {
                number: r.try_get(0)?,
                kind: r.try_get(1)?,
                total_cents: r.try_get(2)?,
                cancels: r.try_get(3)?,
                issued_at: r.try_get(4)?,
                design: r.try_get(6)?,
                issued_on: r.try_get(7)?,
                details: serde_json::from_str(&data)
                    .map_err(|_| Error::Invalid("Die Rechnung ließ sich nicht lesen."))?,
            })
        })
        .collect()
}

// ---- The list for the administration and its export --------------------------------------------------------

#[derive(Serialize)]
pub struct Entry {
    pub id: u64,
    pub order_id: u64,
    pub number: String,
    pub kind: String,
    pub total_cents: i64,
    /// Number of the invoice a cancellation takes back.
    pub cancels: Option<String>,
    pub issued_at: String,
    pub issued_on: String,
    pub buyer_name: String,
    pub event: String,
    pub order_status: String,
    #[serde(skip)]
    pub data: Vec<u8>,
}

/// The invoices of an organizer the actor holds `right` for, newest first.
async fn entries(
    db: &MySqlPool,
    key: &DataKey,
    actor: &Actor,
    organizer: u64,
    right: &str,
) -> Result<Vec<Entry>> {
    if !actor.rights_within(organizer).contains(&right) {
        actor.require_in(organizer, None, right)?;
    }
    let rows = sqlx::query(concat!(
        "SELECT i.id, i.order_id, i.number, i.kind, i.total_cents, c.number, \
         DATE_FORMAT(i.issued_at, '%Y-%m-%dT%TZ'), o.buyer_name, e.name, o.status, o.event_id, i.data, \
         DATE_FORMAT(",
        venue_time!("i.issued_at"),
        ", '%Y-%m-%d') FROM invoices i JOIN orders o ON o.id = i.order_id JOIN events e ON e.id = o.event_id \
         LEFT JOIN invoices c ON c.id = i.cancels_id WHERE i.organizer_id = ? ORDER BY i.id DESC"
    ))
    .bind(organizer)
    .fetch_all(db)
    .await?;
    let mut out = Vec::new();
    for r in rows {
        if !actor.may(organizer, Some(r.try_get(10)?), right) {
            continue;
        }
        out.push(Entry {
            id: r.try_get(0)?,
            order_id: r.try_get(1)?,
            number: r.try_get(2)?,
            kind: r.try_get(3)?,
            total_cents: r.try_get(4)?,
            cancels: r.try_get(5)?,
            issued_at: r.try_get(6)?,
            buyer_name: key.decrypt(organizer, "buyer_name", &r.try_get::<Vec<u8>, _>(7)?)?,
            event: r.try_get(8)?,
            order_status: r.try_get(9)?,
            data: r.try_get(11)?,
            issued_on: r.try_get(12)?,
        });
    }
    Ok(out)
}

pub async fn list(
    db: &MySqlPool,
    key: &DataKey,
    actor: &Actor,
    organizer: u64,
) -> Result<Vec<Entry>> {
    entries(db, key, actor, organizer, ORDERS_VIEW).await
}

/// One invoice as a PDF with its electronic data: (file name, content).
pub async fn download(
    db: &MySqlPool,
    key: &DataKey,
    actor: &Actor,
    id: u64,
) -> Result<(String, Vec<u8>)> {
    let (organizer, order, number): (u64, u64, String) =
        sqlx::query_as("SELECT organizer_id, order_id, number FROM invoices WHERE id = ?")
            .bind(id)
            .fetch_optional(db)
            .await?
            .ok_or(Error::NotFound)?;
    let invoice = of_order(db, key, actor, order)
        .await?
        .into_iter()
        .find(|i| i.number == number)
        .ok_or(Error::NotFound)?;
    crate::shop::invoice_file(db, organizer, &invoice).await
}

pub fn file_name(number: &str) -> String {
    let safe: String = number
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    format!("Rechnung-{safe}.pdf")
}

/// A text cell for a spreadsheet: quoted, and never read as a formula.
fn cell(text: &str) -> String {
    let guard = if text.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        "'"
    } else {
        ""
    };
    format!("\"{guard}{}\"", text.replace('"', "\"\""))
}

/// "-258,00"
fn amount(cents: i64) -> String {
    let sign = if cents < 0 { "-" } else { "" };
    let cents = cents.unsigned_abs();
    format!("{sign}{},{:02}", cents / 100, cents % 100)
}

/// "22.12.2026" of a date or timestamp.
fn day(date: &str) -> String {
    let part = |from, to| date.get(from..to).unwrap_or_default();
    format!("{}.{}.{}", part(8, 10), part(5, 7), part(0, 4))
}

fn kind_name(kind: &str) -> &'static str {
    if kind == "cancellation" {
        "Stornorechnung"
    } else {
        "Rechnung"
    }
}

/// All invoices as a CSV file for spreadsheets and bookkeeping (semicolons, decimal comma, UTF-8 with mark).
pub async fn export_csv(
    db: &MySqlPool,
    key: &DataKey,
    actor: &Actor,
    organizer: u64,
) -> Result<String> {
    let mut out = String::from(
        "\u{feff}\"Rechnungsnummer\";\"Art\";\"Datum\";\"Käufer\";\"Veranstaltung\";\"Netto\";\"Umsatzsteuer\";\
         \"Rundung\";\"Brutto\";\"Storniert Rechnung\";\"Bestellung\"\r\n",
    );
    for e in entries(db, key, actor, organizer, PAYMENTS_MANAGE)
        .await?
        .into_iter()
        .rev()
    {
        let data = key.decrypt(organizer, FIELD, &e.data)?;
        let invoice = Invoice {
            number: e.number,
            kind: e.kind,
            total_cents: e.total_cents,
            cancels: e.cancels,
            issued_at: e.issued_at,
            issued_on: e.issued_on,
            // The list only needs the sums.
            design: None,
            details: serde_json::from_str(&data)
                .map_err(|_| Error::Invalid("Die Rechnung ließ sich nicht lesen."))?,
        };
        let (net, tax, rounding) = crate::einvoice::sums(&invoice);
        let status = match e.order_status.as_str() {
            "paid" => "bezahlt",
            "reserved" => "offen",
            "expired" => "abgelaufen",
            _ => "storniert",
        };
        let row = [
            cell(&invoice.number),
            cell(kind_name(&invoice.kind)),
            day(&invoice.issued_on),
            cell(&e.buyer_name),
            cell(&e.event),
            amount(net),
            amount(tax),
            amount(rounding),
            amount(invoice.total_cents),
            cell(invoice.cancels.as_deref().unwrap_or_default()),
            cell(status),
        ];
        out.push_str(&row.join(";"));
        out.push_str("\r\n");
    }
    Ok(out)
}

/// The same list as a PDF to file or print.
pub async fn export_pdf(
    db: &MySqlPool,
    key: &DataKey,
    actor: &Actor,
    organizer: u64,
) -> Result<Vec<u8>> {
    let entries = entries(db, key, actor, organizer, PAYMENTS_MANAGE).await?;
    let name: String = sqlx::query_scalar("SELECT name FROM organizers WHERE id = ?")
        .bind(organizer)
        .fetch_one(db)
        .await?;
    let total: i64 = entries.iter().map(|e| e.total_cents).sum();
    let rows: Vec<[String; 4]> = entries
        .iter()
        .rev()
        .map(|e| {
            [
                e.number.clone(),
                day(&e.issued_on),
                e.buyer_name.clone(),
                crate::payments::euro(e.total_cents),
            ]
        })
        .collect();
    crate::einvoice::table_pdf(
        &format!("Rechnungen – {name}"),
        ["Rechnung", "Datum", "Käufer", "Betrag"],
        &rows,
        &crate::payments::euro(total),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_follow_the_organizers_format() {
        assert_eq!(
            format_number("RE-{year}-{number:4}", 2027, 7),
            "RE-2027-0007"
        );
        assert_eq!(format_number("{number}/{year}", 2027, 12), "12/2027");
        assert_eq!(format_number("A{number:2}", 2027, 1234), "A1234");
        assert_eq!(format_number("RE-", 2027, 3), "RE-3");
    }
}
