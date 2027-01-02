//! The designer for invoice, ticket and certificate: one design per organizer and document, and own fonts. An
//! invoice keeps the design it was issued with; tickets and certificates are not issued yet and only previewed.

use crate::accounts::{Actor, DESIGN_MANAGE, clean_name};
use crate::error::{Error, Result};
use crate::invoices::{self, Details, Invoice, Line, Seller};
use crate::layout::{self, Align, INK, Item, MUTED, Page, Type};
use crate::{einvoice, render};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{MySqlConnection, MySqlPool, Row};

/// The documents with the name people know them by.
pub const KINDS: [(&str, &str); 3] = [
    ("invoice", "Rechnung"),
    ("ticket", "Karte"),
    ("certificate", "Bescheinigung"),
];

pub const MAX_FONT_BYTES: usize = 2 * 1024 * 1024;
const MAX_FONTS: i64 = 10;
/// What a font must be able to write to be of use here.
const NEEDED: &str =
    "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789ÄÖÜäöüß .,:;!?()%&+-/×€„“";

/// What a text may name in braces. An invoice states neither place nor ticket type on its own.
fn placeholders(kind: &str) -> &'static [&'static str] {
    const ALL: [&str; 7] = [
        "name",
        "veranstaltung",
        "datum",
        "veranstalter",
        "nummer",
        "ort",
        "kartenart",
    ];
    if kind == "invoice" { &ALL[..5] } else { &ALL }
}

const NO_FONT: &str = "Diese Schrift gibt es nicht (mehr).";

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
pub struct Design {
    /// Tickets: "a4_fold" (A4 to fold) or "a6" (small); the others are "a4".
    pub format: String,
    /// 0: the built-in font.
    pub font_id: u64,
    /// `#rrggbb` of the headings.
    pub color: String,
    /// Heading of ticket and certificate; an invoice is always headed "Rechnung".
    pub title: String,
    pub text: String,
    pub footer: String,
    /// Invoices: print the code banking apps read.
    pub payment_code: bool,
}

impl Design {
    pub fn standard(kind: &str) -> Self {
        let (format, title, text) = match kind {
            "ticket" => (
                "a4_fold",
                "Eintrittskarte",
                "Bitte bringen Sie diese Karte ausgedruckt oder auf dem Telefon mit.",
            ),
            "certificate" => (
                "a4",
                "Teilnahmebescheinigung",
                "hat am {datum} an der Veranstaltung „{veranstaltung}“ in {ort} teilgenommen.",
            ),
            _ => ("a4", "", ""),
        };
        Design {
            format: format.into(),
            font_id: 0,
            color: "#1f6f50".into(),
            title: title.into(),
            text: text.into(),
            footer: String::new(),
            payment_code: kind == "invoice",
        }
    }

    /// How invoices looked before they could be designed.
    pub fn plain() -> Self {
        Design {
            color: INK.into(),
            payment_code: false,
            ..Design::standard("invoice")
        }
    }
}

fn known(kind: &str) -> Result<&'static str> {
    KINDS
        .iter()
        .map(|k| k.0)
        .find(|k| *k == kind)
        .ok_or(Error::NotFound)
}

fn invalid(field: &'static str, message: impl Into<String>) -> Error {
    Error::InvalidText(message.into()).at(field)
}

/// Contrast of `#rrggbb` against white paper (WCAG).
fn contrast_on_white(color: &str) -> f32 {
    let (r, g, b) = render::channels(color);
    let linear = |v: u8| {
        let v = f32::from(v) / 255.0;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    1.05 / (0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b) + 0.05)
}

fn clean_text(kind: &str, value: &str, field: &'static str, max: usize) -> Result<String> {
    let value = value.replace("\r\n", "\n").trim().to_string();
    if value.chars().count() > max {
        return Err(invalid(field, format!("Höchstens {max} Zeichen.")));
    }
    if value.chars().any(|c| c.is_control() && c != '\n') {
        return Err(invalid(field, "Bitte ohne Steuerzeichen."));
    }
    let mut rest = value.as_str();
    while let Some(start) = rest.find('{') {
        let after = &rest[start + 1..];
        let end = after.find('}');
        let name = &after[..end.unwrap_or(0)];
        if end.is_none() || !placeholders(kind).contains(&name) {
            let shown: String = rest[start..]
                .chars()
                .take(name.chars().count() + 2)
                .collect();
            return Err(invalid(
                field,
                format!("Den Platzhalter {shown} gibt es hier nicht."),
            ));
        }
        rest = after;
    }
    Ok(value)
}

fn clean(kind: &str, input: &Design) -> Result<Design> {
    let formats: &[&str] = if kind == "ticket" {
        &["a4_fold", "a6"]
    } else {
        &["a4"]
    };
    if !formats.contains(&input.format.as_str()) {
        return Err(invalid("format", "Dieses Format gibt es nicht."));
    }
    let color = input.color.trim().to_ascii_lowercase();
    if color.len() != 7
        || !color.starts_with('#')
        || !color[1..].bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Err(invalid("color", "Bitte eine Farbe wie #1f6f50 angeben."));
    }
    if contrast_on_white(&color) < 3.0 {
        return Err(invalid(
            "color",
            "Diese Farbe ist auf weißem Papier zu hell.",
        ));
    }
    let title = if kind == "invoice" {
        String::new()
    } else {
        clean_text(kind, &input.title, "title", 60)?
    };
    Ok(Design {
        format: input.format.clone(),
        font_id: input.font_id,
        color,
        title,
        text: clean_text(kind, &input.text, "text", 600)?,
        footer: clean_text(kind, &input.footer, "footer", 300)?,
        payment_code: kind == "invoice" && input.payment_code,
    })
}

// ---- Storage ----

async fn stored(c: &mut MySqlConnection, organizer: u64, kind: &str) -> Result<Design> {
    let found: Option<String> = sqlx::query_scalar(
        "SELECT design FROM document_designs WHERE organizer_id = ? AND kind = ?",
    )
    .bind(organizer)
    .bind(kind)
    .fetch_optional(c)
    .await?;
    Ok(found
        .and_then(|d| serde_json::from_str(&d).ok())
        .unwrap_or_else(|| Design::standard(kind)))
}

/// The invoice design as it is now, to be kept with a new invoice.
pub(crate) async fn snapshot(c: &mut MySqlConnection, organizer: u64) -> Result<String> {
    Ok(json!(stored(c, organizer, "invoice").await?).to_string())
}

async fn font_data(c: &mut MySqlConnection, organizer: u64, id: u64) -> Result<Option<Vec<u8>>> {
    Ok(
        sqlx::query_scalar("SELECT data FROM document_fonts WHERE id = ? AND organizer_id = ?")
            .bind(id)
            .bind(organizer)
            .fetch_optional(c)
            .await?,
    )
}

/// The font a design names, if it is one of the organizer's listed ones.
async fn listed_font(c: &mut MySqlConnection, organizer: u64, id: u64) -> Result<Option<Vec<u8>>> {
    if id == 0 {
        return Ok(None);
    }
    let found: Option<Vec<u8>> = sqlx::query_scalar(
        "SELECT data FROM document_fonts WHERE id = ? AND organizer_id = ? AND NOT removed",
    )
    .bind(id)
    .bind(organizer)
    .fetch_optional(c)
    .await?;
    found.map(Some).ok_or_else(|| invalid("font_id", NO_FONT))
}

pub async fn read(db: &MySqlPool, actor: &Actor, organizer: u64) -> Result<Value> {
    actor.require_in(organizer, None, DESIGN_MANAGE)?;
    let mut c = db.acquire().await?;
    let mut designs = serde_json::Map::new();
    for (kind, _) in KINDS {
        designs.insert(kind.into(), json!(stored(&mut c, organizer, kind).await?));
    }
    let fonts: Vec<(u64, String)> = sqlx::query_as(
        "SELECT id, name FROM document_fonts WHERE organizer_id = ? AND NOT removed ORDER BY name, id",
    )
    .bind(organizer)
    .fetch_all(&mut *c)
    .await?;
    let fonts: Vec<Value> = fonts
        .into_iter()
        .map(|(id, name)| json!({"id": id, "name": name}))
        .collect();
    let allowed: serde_json::Map<String, Value> = KINDS
        .iter()
        .map(|(kind, _)| (kind.to_string(), json!(placeholders(kind))))
        .collect();
    Ok(json!({"designs": designs, "fonts": fonts, "placeholders": allowed}))
}

pub async fn save(
    db: &MySqlPool,
    actor: &Actor,
    organizer: u64,
    kind: &str,
    input: &Design,
) -> Result<()> {
    actor.require_in(organizer, None, DESIGN_MANAGE)?;
    let kind = known(kind)?;
    let design = clean(kind, input)?;
    let mut tx = db.begin().await?;
    // Locked so that the chosen font cannot be removed in between.
    sqlx::query("SELECT id FROM organizers WHERE id = ? FOR UPDATE")
        .bind(organizer)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Error::NotFound)?;
    let font = listed_font(&mut tx, organizer, design.font_id).await?;
    // Judged with an invented event, so that only the design's own words can be too much.
    let sample = sample(&mut tx, organizer, false).await?;
    let (_, overflow) = pages(kind, &design, font.as_deref(), &sample);
    if overflow {
        return Err(invalid(
            "text",
            "Der Text passt nicht auf das Blatt. Bitte kürzen Sie ihn.",
        ));
    }
    sqlx::query("REPLACE INTO document_designs (organizer_id, kind, design) VALUES (?, ?, ?)")
        .bind(organizer)
        .bind(kind)
        .bind(json!(design).to_string())
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

/// The pages of a design that need not be saved yet, and the font they are set in.
async fn draft(
    db: &MySqlPool,
    actor: &Actor,
    organizer: u64,
    kind: &str,
    input: &Design,
) -> Result<(Vec<Page>, Option<Vec<u8>>, &'static str)> {
    actor.require_in(organizer, None, DESIGN_MANAGE)?;
    let kind = known(kind)?;
    let design = clean(kind, input)?;
    let mut c = db.acquire().await?;
    let font = listed_font(&mut c, organizer, design.font_id).await?;
    let sample = sample(&mut c, organizer, true).await?;
    let (pages, _) = pages(kind, &design, font.as_deref(), &sample);
    Ok((pages, font, kind))
}

pub async fn preview(
    db: &MySqlPool,
    actor: &Actor,
    organizer: u64,
    kind: &str,
    input: &Design,
) -> Result<Vec<Page>> {
    Ok(draft(db, actor, organizer, kind, input).await?.0)
}

/// The preview as a PDF: (file name, content).
pub async fn preview_pdf(
    db: &MySqlPool,
    actor: &Actor,
    organizer: u64,
    kind: &str,
    input: &Design,
) -> Result<(String, Vec<u8>)> {
    let (pages, font, kind) = draft(db, actor, organizer, kind, input).await?;
    let name = KINDS.iter().find(|k| k.0 == kind).map_or("", |k| k.1);
    let pdf = plain_pdf(&pages, font.as_deref())
        .ok_or(Error::Invalid("Das PDF ließ sich nicht erstellen."))?;
    Ok((format!("Muster-{name}.pdf"), pdf))
}

fn plain_pdf(pages: &[Page], font: Option<&[u8]>) -> Option<Vec<u8>> {
    let fonts = render::Fonts::new(font)?;
    let mut document = krilla::Document::new();
    render::draw(&mut document, pages, &fonts)?;
    document.finish().ok()
}

// ---- Fonts ----

/// Whether the file is a font that can be printed, also into the archive format of invoices.
fn check_font(data: &[u8]) -> Result<()> {
    const UNREADABLE: &str = "Diese Schriftdatei lässt sich nicht lesen.";
    if data.len() > MAX_FONT_BYTES {
        return Err(Error::Invalid("Die Schriftdatei darf höchstens 2 MB groß sein.").at("data"));
    }
    if ![&[0, 1, 0, 0][..], b"OTTO", b"true"]
        .iter()
        .any(|magic| data.starts_with(magic))
    {
        return Err(
            Error::Invalid("Bitte eine Schriftdatei im Format TTF oder OTF wählen.").at("data"),
        );
    }
    // The parsers are handed a file from outside: a panic in them is a refusal, not a crash.
    let checked = std::panic::catch_unwind(|| {
        let ty = Type { own: Some(data) };
        if !layout::covers(data, NEEDED) {
            let missing: String = NEEDED
                .chars()
                .filter(|c| !layout::covers(data, &c.to_string()))
                .take(8)
                .collect();
            return Err(if missing.chars().count() == 8 {
                invalid("data", UNREADABLE)
            } else {
                invalid("data", format!("Der Schrift fehlen Zeichen: {missing}"))
            });
        }
        let mut page = Page::new(595.0, 842.0);
        ty.put(&mut page, 40.0, 60.0, NEEDED, 6.0, false, INK, Align::Left);
        einvoice::archive_check(&[page], data).ok_or_else(|| invalid("data", UNREADABLE))
    });
    checked.unwrap_or_else(|_| Err(invalid("data", UNREADABLE)))
}

pub async fn add_font(
    db: &MySqlPool,
    actor: &Actor,
    organizer: u64,
    name: &str,
    data: &str,
) -> Result<u64> {
    use base64::Engine;
    actor.require_in(organizer, None, DESIGN_MANAGE)?;
    let name = clean_name(name, 100).map_err(|e| e.at("name"))?;
    let data = base64::engine::general_purpose::STANDARD
        .decode(data)
        .map_err(|_| Error::Invalid("Die Datei kam nicht vollständig an.").at("data"))?;
    check_font(&data)?;
    let mut tx = db.begin().await?;
    sqlx::query("SELECT id FROM organizers WHERE id = ? FOR UPDATE")
        .bind(organizer)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Error::NotFound)?;
    let count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM document_fonts WHERE organizer_id = ? AND NOT removed",
    )
    .bind(organizer)
    .fetch_one(&mut *tx)
    .await?;
    if count >= MAX_FONTS {
        return Err(Error::Invalid(
            "Mehr als 10 Schriften gehen nicht. Bitte entfernen Sie erst eine.",
        ));
    }
    let id = sqlx::query("INSERT INTO document_fonts (organizer_id, name, data) VALUES (?, ?, ?)")
        .bind(organizer)
        .bind(name)
        .bind(data)
        .execute(&mut *tx)
        .await?
        .last_insert_id();
    tx.commit().await?;
    Ok(id)
}

/// The file of a listed font, for the preview in the browser.
pub async fn font_file(db: &MySqlPool, actor: &Actor, organizer: u64, id: u64) -> Result<Vec<u8>> {
    actor.require_in(organizer, None, DESIGN_MANAGE)?;
    font_data(&mut *db.acquire().await?, organizer, id)
        .await?
        .ok_or(Error::NotFound)
}

pub async fn remove_font(db: &MySqlPool, actor: &Actor, organizer: u64, id: u64) -> Result<()> {
    actor.require_in(organizer, None, DESIGN_MANAGE)?;
    // 0 stands for the built-in font.
    if id == 0 {
        return Err(Error::NotFound);
    }
    let mut tx = db.begin().await?;
    sqlx::query("SELECT id FROM organizers WHERE id = ? FOR UPDATE")
        .bind(organizer)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Error::NotFound)?;
    let mut used = Vec::new();
    for (kind, name) in KINDS {
        if stored(&mut tx, organizer, kind).await?.font_id == id {
            used.push(name);
        }
    }
    if !used.is_empty() {
        return Err(Error::InvalidText(format!(
            "Diese Schrift wird noch verwendet für: {}. Wählen Sie dort erst eine andere und speichern Sie.",
            used.join(", ")
        )));
    }
    let printed: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM invoices WHERE organizer_id = ? AND JSON_VALUE(design, '$.font_id') = ?)",
    )
    .bind(organizer)
    .bind(id)
    .fetch_one(&mut *tx)
    .await?;
    let sql = if printed {
        "UPDATE document_fonts SET removed = TRUE WHERE id = ? AND organizer_id = ? AND NOT removed"
    } else {
        "DELETE FROM document_fonts WHERE id = ? AND organizer_id = ? AND NOT removed"
    };
    let done = sqlx::query(sql)
        .bind(id)
        .bind(organizer)
        .execute(&mut *tx)
        .await?;
    if done.rows_affected() == 0 {
        return Err(Error::NotFound);
    }
    tx.commit().await?;
    Ok(())
}

/// The design and font an issued invoice is printed with.
pub(crate) async fn of_invoice(
    db: &MySqlPool,
    organizer: u64,
    invoice: &Invoice,
) -> Result<(Design, Option<Vec<u8>>)> {
    let design: Design = invoice
        .design
        .as_deref()
        .and_then(|d| serde_json::from_str(d).ok())
        .unwrap_or_else(Design::plain);
    let font = match design.font_id {
        0 => None,
        id => font_data(&mut *db.acquire().await?, organizer, id).await?,
    };
    Ok((design, font))
}

// ---- What the pages show ----

/// The values a preview is filled with: the organizer's next event, or an invented one.
struct Sample {
    organizer: String,
    seller: Seller,
    event: String,
    starts_at: String,
    location: String,
    ticket_type: String,
    paper: String,
}

async fn sample(c: &mut MySqlConnection, organizer: u64, next_event: bool) -> Result<Sample> {
    let name: String = sqlx::query_scalar("SELECT name FROM organizers WHERE id = ?")
        .bind(organizer)
        .fetch_optional(&mut *c)
        .await?
        .ok_or(Error::NotFound)?;
    let seller = invoices::seller(&mut *c, organizer)
        .await
        .unwrap_or_else(|_| Seller {
            name: name.clone(),
            address: "Musterstraße 1".into(),
            postal_code: "12345".into(),
            city: "Beispielstadt".into(),
            tax_number: "000/000/00000".into(),
            iban: "DE02120300000000202051".into(),
            bic: String::new(),
            contact_name: "Kim Muster".into(),
            contact_phone: "01234 567890".into(),
            contact_email: "kontakt@example.test".into(),
        });
    let event = sqlx::query(
        "SELECT e.name, DATE_FORMAT(e.starts_at, '%Y-%m-%dT%H:%i'), e.location, e.paper, \
         COALESCE((SELECT t.name FROM ticket_types t WHERE t.event_id = e.id ORDER BY t.id LIMIT 1), '') \
         FROM events e WHERE e.organizer_id = ? \
         ORDER BY e.starts_at < UTC_TIMESTAMP(), e.starts_at LIMIT 1",
    )
    .bind(organizer)
    .fetch_optional(&mut *c)
    .await?;
    let mut sample = Sample {
        organizer: name,
        seller,
        event: "Fachtag Frühjahr 2027".into(),
        starts_at: "2027-03-13T09:00".into(),
        location: "Stadthalle Beispielstadt".into(),
        ticket_type: "Teilnahmekarte".into(),
        paper: "mint".into(),
    };
    if let Some(row) = event.filter(|_| next_event) {
        sample.event = row.try_get(0)?;
        sample.starts_at = row.try_get(1)?;
        sample.location = row.try_get(2)?;
        sample.paper = row.try_get(3)?;
        sample.ticket_type = row.try_get(4)?;
    }
    Ok(sample)
}

/// The ticket paper of an event, as in `frontend/src/app.css`.
fn paper_color(paper: &str) -> &'static str {
    match paper {
        "yellow" => "#f1e2b6",
        "rose" => "#eccfc4",
        "blue" => "#cddde1",
        _ => "#cbe0c8",
    }
}

/// Fills the placeholders of a text.
pub(crate) fn fill(text: &str, values: &[(&str, &str)]) -> String {
    // In one pass: a value that looks like a placeholder stays what it is.
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find('{') {
        out.push_str(&rest[..start]);
        rest = &rest[start..];
        let found = values.iter().find(|(name, _)| {
            rest[1..]
                .strip_prefix(*name)
                .is_some_and(|after| after.starts_with('}'))
        });
        match found {
            Some((name, value)) => {
                out.push_str(value);
                rest = &rest[name.len() + 2..];
            }
            None => {
                out.push('{');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

const BUYER: &str = "Robin Muster";
const NUMBER: &str = "MUSTER-0001";

/// The pages of a document with sample values, and whether something did not fit.
fn pages(kind: &str, design: &Design, font: Option<&[u8]>, sample: &Sample) -> (Vec<Page>, bool) {
    if kind == "invoice" {
        return (
            einvoice::pages(&sample_invoice(sample), design, font),
            false,
        );
    }
    let date = einvoice::german_date(&sample.starts_at);
    let values = [
        ("name", BUYER),
        ("veranstaltung", sample.event.as_str()),
        ("datum", date.as_str()),
        ("ort", sample.location.as_str()),
        ("veranstalter", sample.organizer.as_str()),
        ("nummer", NUMBER),
        ("kartenart", sample.ticket_type.as_str()),
    ];
    let ty = Type { own: font };
    if kind == "ticket" {
        ticket(&ty, design, sample, &values)
    } else {
        certificate(&ty, design, sample, &values)
    }
}

fn sample_invoice(sample: &Sample) -> Invoice {
    Invoice {
        number: NUMBER.into(),
        kind: "invoice".into(),
        total_cents: 12900,
        cancels: None,
        issued_at: "2027-01-05T09:00:00Z".into(),
        issued_on: "2027-01-05".into(),
        design: None,
        details: Details {
            seller: Seller {
                name: sample.seller.name.clone(),
                address: sample.seller.address.clone(),
                postal_code: sample.seller.postal_code.clone(),
                city: sample.seller.city.clone(),
                tax_number: sample.seller.tax_number.clone(),
                iban: sample.seller.iban.clone(),
                bic: sample.seller.bic.clone(),
                contact_name: sample.seller.contact_name.clone(),
                contact_phone: sample.seller.contact_phone.clone(),
                contact_email: sample.seller.contact_email.clone(),
            },
            buyer_name: BUYER.into(),
            buyer_email: "robin@example.test".into(),
            buyer_address: "Musterstraße 4".into(),
            buyer_postal_code: "12345".into(),
            buyer_city: "Beispielstadt".into(),
            buyer_reference: String::new(),
            due_date: "2027-01-19".into(),
            event_name: sample.event.clone(),
            event_starts_at: sample.starts_at.clone(),
            lines: vec![Line {
                name: sample.ticket_type.clone(),
                quantity: 1,
                unit_price_cents: 12900,
                tax_rate_bp: 1900,
            }],
        },
    }
}

/// Small format: A6. To fold: an A4 sheet folded twice, with the same front on its top left quarter.
fn ticket(
    ty: &Type,
    design: &Design,
    sample: &Sample,
    values: &[(&str, &str)],
) -> (Vec<Page>, bool) {
    const W: f32 = 297.5;
    const H: f32 = 420.0;
    let folded = design.format == "a4_fold";
    let mut page = if folded {
        Page::new(595.0, 842.0)
    } else {
        Page::new(W, H)
    };
    let (left, width, ink) = (20.0, W - 40.0, design.color.as_str());

    // The front: head on the paper of the event, then when, where and who, the code below.
    let head = ty.wrap(&sample.event, 17.0, true, width);
    let band = 52.0 + head.len() as f32 * 23.8;
    page.items.push(Item::Rect {
        x: 0.0,
        y: 0.0,
        w: W,
        h: band,
        color: paper_color(&sample.paper).into(),
    });
    ty.put(
        &mut page,
        left,
        24.0,
        &sample.organizer,
        9.0,
        false,
        INK,
        Align::Left,
    );
    let mut y = 48.0;
    for line in head {
        ty.put(&mut page, left, y, &line, 17.0, true, INK, Align::Left);
        y += 23.8;
    }
    let mut y = band + 24.0;
    let title = fill(&design.title, values);
    y = ty.block(
        &mut page,
        left,
        y,
        width,
        &title,
        13.0,
        true,
        ink,
        Align::Left,
    );
    let time = sample.starts_at.get(11..16).unwrap_or_default();
    let when = format!("{}, {time} Uhr", einvoice::german_date(&sample.starts_at));
    let who = format!("{BUYER} · {}", sample.ticket_type);
    for text in [when.as_str(), &sample.location, &who, NUMBER] {
        y = ty.block(
            &mut page,
            left,
            y,
            width,
            text,
            10.0,
            false,
            INK,
            Align::Left,
        );
    }
    const CODE: f32 = 92.0;
    let code_top = if folded { H - CODE - 34.0 } else { y };
    page.items.extend(layout::code(
        (W - CODE) / 2.0,
        code_top,
        CODE,
        "BESTIX-MUSTER",
    ));
    ty.put(
        &mut page,
        W / 2.0,
        code_top + CODE + 12.0,
        "Muster, noch kein Einlasscode",
        7.5,
        false,
        MUTED,
        Align::Center,
    );
    let mut overflow = code_top + CODE + 12.0 > H - 8.0 || y > code_top + 2.0;

    let text = fill(&design.text, values);
    let footer = fill(&design.footer, values);
    if folded {
        page.items.push(Item::Line {
            x1: W,
            y1: 0.0,
            x2: W,
            y2: 842.0,
        });
        page.items.push(Item::Line {
            x1: 0.0,
            y1: 421.0,
            x2: 595.0,
            y2: 421.0,
        });
        ty.put(
            &mut page,
            W + left,
            36.0,
            "Gut zu wissen",
            13.0,
            true,
            ink,
            Align::Left,
        );
        let end = ty.block(
            &mut page,
            W + left,
            58.0,
            width,
            &text,
            10.0,
            false,
            INK,
            Align::Left,
        );
        let below = ty.block(
            &mut page,
            left,
            447.0,
            width,
            &footer,
            9.0,
            false,
            MUTED,
            Align::Left,
        );
        ty.put(
            &mut page,
            W + left,
            822.0,
            "Zweimal falten: an den gestrichelten Linien.",
            8.0,
            false,
            MUTED,
            Align::Left,
        );
        overflow |= end > H || below > 842.0;
    } else {
        let top = code_top + CODE + 28.0;
        let mut small = Page::new(W, H);
        let mut end = ty.block(
            &mut small,
            left,
            0.0,
            width,
            &text,
            8.0,
            false,
            INK,
            Align::Left,
        );
        end = ty.block(
            &mut small,
            left,
            end,
            width,
            &footer,
            7.0,
            false,
            MUTED,
            Align::Left,
        );
        // Text and footer stand at the foot of the card if there is room, else they do not fit.
        overflow |= !(text.is_empty() && footer.is_empty()) && top + end > H;
        for item in small.items {
            if let Item::Text {
                x,
                y,
                size,
                value,
                font,
                color,
            } = item
            {
                page.items.push(Item::Text {
                    x,
                    y: y + top,
                    size,
                    value,
                    font,
                    color,
                });
            }
        }
    }
    (vec![page], overflow)
}

fn certificate(
    ty: &Type,
    design: &Design,
    sample: &Sample,
    values: &[(&str, &str)],
) -> (Vec<Page>, bool) {
    let mut page = Page::new(595.0, 842.0);
    let (middle, width, color) = (297.5, 455.0, design.color.as_str());
    page.items.push(Item::Rect {
        x: 70.0,
        y: 58.0,
        w: 455.0,
        h: 4.0,
        color: color.into(),
    });
    let mut y = ty.block(
        &mut page,
        middle,
        100.0,
        width,
        &sample.organizer,
        13.0,
        false,
        INK,
        Align::Center,
    );
    let title = fill(&design.title, values);
    y = ty.block(
        &mut page,
        middle,
        y + 90.0,
        width,
        &title,
        28.0,
        true,
        color,
        Align::Center,
    );
    y = ty.block(
        &mut page,
        middle,
        y + 46.0,
        width,
        BUYER,
        22.0,
        true,
        INK,
        Align::Center,
    );
    let text = fill(&design.text, values);
    y = ty.block(
        &mut page,
        middle,
        y + 26.0,
        width,
        &text,
        13.0,
        false,
        INK,
        Align::Center,
    );
    let overflow = y > 660.0;
    page.items.push(Item::Line {
        x1: 70.0,
        y1: 710.0,
        x2: 300.0,
        y2: 710.0,
    });
    ty.put(
        &mut page,
        70.0,
        724.0,
        "Ort, Datum, Unterschrift",
        8.0,
        false,
        MUTED,
        Align::Left,
    );
    let footer = fill(&design.footer, values);
    let end = ty.block(
        &mut page,
        70.0,
        748.0,
        width,
        &footer,
        10.0,
        false,
        INK,
        Align::Left,
    );
    (vec![page], overflow || end > 830.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placeholders_are_filled_once() {
        let values = [("name", "{ort}"), ("ort", "Halle")];
        assert_eq!(fill("{name} in {ort} {x}", &values), "{ort} in Halle {x}");
    }

    #[test]
    fn standard_designs_are_accepted() {
        for (kind, _) in KINDS {
            assert!(clean(kind, &Design::standard(kind)).is_ok(), "{kind}");
        }
    }
}
