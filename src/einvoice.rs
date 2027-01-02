//! Electronic invoices from the stored invoice data: the XML of EN 16931 (UN/CEFACT CII), as XRechnung for
//! authorities, and ZUGFeRD / Factur-X, which is that XML inside a PDF/A-3 people can read.
//! `scripts/einvoice-check.sh` validates the results against the official rules.

use crate::documents::{self, Design};
use crate::error::{Error, Result};
use crate::invoices::{Invoice, Line};
use crate::layout::{self, Align, INK, MUTED, Page, Type, printable};
use crate::{payments, render};
use krilla::Document;
use krilla::SerializeSettings;
use krilla::configure::{Archival, ConfigurationBuilder};
use krilla::embed::{AssociationKind, EmbeddedFile, MimeType};
use krilla::geom::Point;
use krilla::metadata::{DateTime, Metadata};
use krilla::page::PageSettings;
use krilla::text::{Font, TextDirection};
use skrifa::FontRef;
use std::collections::BTreeMap;

#[derive(Clone, Copy, PartialEq)]
pub enum Profile {
    /// EN 16931 as used inside ZUGFeRD.
    Zugferd,
    /// The German rules for invoices to public bodies, with the buyer's routing id.
    XRechnung,
}

const FAILED: Error = Error::Invalid("Die elektronische Rechnung ließ sich nicht erstellen.");

/// One line with the amounts EN 16931 wants: without tax. Prices are stored with tax.
struct Position<'a> {
    line: &'a Line,
    quantity: i64,
    net_cents: i64,
}

struct Amounts<'a> {
    positions: Vec<Position<'a>>,
    /// Tax rate (basis points) to (net, tax).
    taxes: BTreeMap<u32, (i64, i64)>,
    net: i64,
    tax: i64,
    /// What makes net plus tax equal the price people saw.
    rounding: i64,
    due: i64,
}

/// Division rounded half away from zero.
fn divide(value: i64, by: i64) -> i64 {
    (value + value.signum() * (by / 2)) / by
}

fn amounts(invoice: &Invoice) -> Amounts<'_> {
    let sign = if invoice.kind == "cancellation" {
        -1
    } else {
        1
    };
    let positions: Vec<Position> = invoice
        .details
        .lines
        .iter()
        .map(|line| {
            let quantity = sign * i64::from(line.quantity);
            let gross = quantity * line.unit_price_cents as i64;
            let net_cents = divide(gross * 10_000, 10_000 + i64::from(line.tax_rate_bp));
            Position {
                line,
                quantity,
                net_cents,
            }
        })
        .collect();
    let mut taxes: BTreeMap<u32, (i64, i64)> = BTreeMap::new();
    for p in &positions {
        taxes.entry(p.line.tax_rate_bp).or_default().0 += p.net_cents;
    }
    for (rate, (net, tax)) in &mut taxes {
        *tax = divide(*net * i64::from(*rate), 10_000);
    }
    let net = taxes.values().map(|t| t.0).sum();
    let tax = taxes.values().map(|t| t.1).sum();
    Amounts {
        positions,
        taxes,
        net,
        tax,
        rounding: invoice.total_cents - net - tax,
        due: invoice.total_cents,
    }
}

/// "-387.00"
fn money(cents: i64) -> String {
    let sign = if cents < 0 { "-" } else { "" };
    let cents = cents.unsigned_abs();
    format!("{sign}{}.{:02}", cents / 100, cents % 100)
}

fn percent(basis_points: u32) -> String {
    money(i64::from(basis_points))
}

fn escape(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_control())
        .collect::<String>()
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// `<tag>text</tag>`, or nothing for an empty text.
fn tag(name: &str, text: &str) -> String {
    if text.trim().is_empty() {
        return String::new();
    }
    format!("<{name}>{}</{name}>", escape(text.trim()))
}

/// YYYYMMDD from anything that starts with YYYY-MM-DD.
fn date(value: &str) -> String {
    value
        .chars()
        .take(10)
        .filter(char::is_ascii_digit)
        .collect()
}

fn date_time(name: &str, value: &str) -> String {
    format!(
        "<{name}><udt:DateTimeString format=\"102\">{}</udt:DateTimeString></{name}>",
        date(value)
    )
}

fn category(rate: u32) -> &'static str {
    if rate == 0 { "Z" } else { "S" }
}

fn address(postal_code: &str, street: &str, city: &str) -> String {
    format!(
        "<ram:PostalTradeAddress>{}{}{}<ram:CountryID>DE</ram:CountryID></ram:PostalTradeAddress>",
        tag("ram:PostcodeCode", postal_code),
        tag("ram:LineOne", street),
        tag("ram:CityName", city),
    )
}

fn email(value: &str) -> String {
    format!(
        "<ram:URIUniversalCommunication><ram:URIID schemeID=\"EM\">{}</ram:URIID></ram:URIUniversalCommunication>",
        escape(value)
    )
}

pub fn xml(invoice: &Invoice, profile: Profile) -> Result<String> {
    let d = &invoice.details;
    let s = &d.seller;
    if profile == Profile::XRechnung
        && [&d.buyer_reference, &d.buyer_postal_code, &d.buyer_city]
            .iter()
            .any(|v| v.is_empty())
    {
        return Err(Error::Invalid(
            "Für eine XRechnung fehlen Angaben: Leitweg-ID, Postleitzahl und Ort der Rechnungsanschrift.",
        ));
    }
    let a = amounts(invoice);
    let cancellation = invoice.kind == "cancellation";
    let guideline = match profile {
        Profile::Zugferd => "urn:cen.eu:en16931:2017",
        Profile::XRechnung => {
            "urn:cen.eu:en16931:2017#compliant#urn:xeinkauf.de:kosit:xrechnung_3.0"
        }
    };
    let mut lines = String::new();
    for (n, p) in a.positions.iter().enumerate() {
        // Four decimals, so quantity times price gives the line amount again.
        let price = divide(p.net_cents * 100, p.quantity.max(1).max(-p.quantity));
        let price = price.unsigned_abs();
        lines.push_str(&format!(
            "<ram:IncludedSupplyChainTradeLineItem>\
             <ram:AssociatedDocumentLineDocument><ram:LineID>{}</ram:LineID></ram:AssociatedDocumentLineDocument>\
             <ram:SpecifiedTradeProduct><ram:Name>{}</ram:Name></ram:SpecifiedTradeProduct>\
             <ram:SpecifiedLineTradeAgreement><ram:NetPriceProductTradePrice><ram:ChargeAmount>{}.{:04}</ram:ChargeAmount>\
             </ram:NetPriceProductTradePrice></ram:SpecifiedLineTradeAgreement>\
             <ram:SpecifiedLineTradeDelivery><ram:BilledQuantity unitCode=\"C62\">{}</ram:BilledQuantity></ram:SpecifiedLineTradeDelivery>\
             <ram:SpecifiedLineTradeSettlement><ram:ApplicableTradeTax><ram:TypeCode>VAT</ram:TypeCode>\
             <ram:CategoryCode>{}</ram:CategoryCode><ram:RateApplicablePercent>{}</ram:RateApplicablePercent></ram:ApplicableTradeTax>\
             <ram:SpecifiedTradeSettlementLineMonetarySummation><ram:LineTotalAmount>{}</ram:LineTotalAmount>\
             </ram:SpecifiedTradeSettlementLineMonetarySummation></ram:SpecifiedLineTradeSettlement>\
             </ram:IncludedSupplyChainTradeLineItem>",
            n + 1,
            escape(&format!("{} – {}", p.line.name, d.event_name)),
            price / 10_000,
            price % 10_000,
            p.quantity,
            category(p.line.tax_rate_bp),
            percent(p.line.tax_rate_bp),
            money(p.net_cents),
        ));
    }
    let taxes: String = a
        .taxes
        .iter()
        .map(|(rate, (net, tax))| {
            format!(
                "<ram:ApplicableTradeTax><ram:CalculatedAmount>{}</ram:CalculatedAmount><ram:TypeCode>VAT</ram:TypeCode>\
                 <ram:BasisAmount>{}</ram:BasisAmount><ram:CategoryCode>{}</ram:CategoryCode>\
                 <ram:RateApplicablePercent>{}</ram:RateApplicablePercent></ram:ApplicableTradeTax>",
                money(*tax),
                money(*net),
                category(*rate),
                percent(*rate),
            )
        })
        .collect();
    let registration = s.tax_number.replace(' ', "");
    let scheme = if registration.starts_with("DE") {
        "VA"
    } else {
        "FC"
    };
    let terms = if cancellation {
        "<ram:SpecifiedTradePaymentTerms><ram:Description>Stornorechnung: Es ist nichts zu zahlen.</ram:Description>\
         </ram:SpecifiedTradePaymentTerms>"
            .to_string()
    } else {
        format!(
            "<ram:SpecifiedTradePaymentTerms><ram:Description>Zahlbar per Überweisung bis {}.</ram:Description>{}\
             </ram:SpecifiedTradePaymentTerms>",
            german_date(&d.due_date),
            date_time("ram:DueDateDateTime", &d.due_date),
        )
    };
    let previous = invoice
        .cancels
        .as_deref()
        .map_or_else(String::new, |number| {
            format!(
                "<ram:InvoiceReferencedDocument>{}</ram:InvoiceReferencedDocument>",
                tag("ram:IssuerAssignedID", number)
            )
        });
    let bic = if s.bic.is_empty() {
        String::new()
    } else {
        format!(
            "<ram:PayeeSpecifiedCreditorFinancialInstitution>{}</ram:PayeeSpecifiedCreditorFinancialInstitution>",
            tag("ram:BICID", &s.bic)
        )
    };
    Ok(format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
<rsm:CrossIndustryInvoice xmlns:rsm=\"urn:un:unece:uncefact:data:standard:CrossIndustryInvoice:100\" \
xmlns:ram=\"urn:un:unece:uncefact:data:standard:ReusableAggregateBusinessInformationEntity:100\" \
xmlns:udt=\"urn:un:unece:uncefact:data:standard:UnqualifiedDataType:100\">\
<rsm:ExchangedDocumentContext>\
<ram:BusinessProcessSpecifiedDocumentContextParameter><ram:ID>urn:fdc:peppol.eu:2017:poacc:billing:01:1.0</ram:ID>\
</ram:BusinessProcessSpecifiedDocumentContextParameter>\
<ram:GuidelineSpecifiedDocumentContextParameter><ram:ID>{guideline}</ram:ID></ram:GuidelineSpecifiedDocumentContextParameter>\
</rsm:ExchangedDocumentContext>\
<rsm:ExchangedDocument><ram:ID>{number}</ram:ID><ram:TypeCode>{kind}</ram:TypeCode>{issued}</rsm:ExchangedDocument>\
<rsm:SupplyChainTradeTransaction>{lines}\
<ram:ApplicableHeaderTradeAgreement>{reference}\
<ram:SellerTradeParty><ram:ID>{seller}</ram:ID><ram:Name>{seller}</ram:Name>\
<ram:DefinedTradeContact>{contact}<ram:TelephoneUniversalCommunication>{phone}</ram:TelephoneUniversalCommunication>\
<ram:EmailURIUniversalCommunication>{mail}</ram:EmailURIUniversalCommunication></ram:DefinedTradeContact>\
{seller_address}{seller_email}\
<ram:SpecifiedTaxRegistration><ram:ID schemeID=\"{scheme}\">{registration}</ram:ID></ram:SpecifiedTaxRegistration>\
</ram:SellerTradeParty>\
<ram:BuyerTradeParty><ram:Name>{buyer}</ram:Name>{buyer_address}{buyer_email}</ram:BuyerTradeParty>\
</ram:ApplicableHeaderTradeAgreement>\
<ram:ApplicableHeaderTradeDelivery><ram:ActualDeliverySupplyChainEvent>{delivery}</ram:ActualDeliverySupplyChainEvent>\
</ram:ApplicableHeaderTradeDelivery>\
<ram:ApplicableHeaderTradeSettlement><ram:PaymentReference>{number}</ram:PaymentReference>\
<ram:InvoiceCurrencyCode>EUR</ram:InvoiceCurrencyCode>\
<ram:SpecifiedTradeSettlementPaymentMeans><ram:TypeCode>58</ram:TypeCode>\
<ram:PayeePartyCreditorFinancialAccount>{iban}</ram:PayeePartyCreditorFinancialAccount>{bic}\
</ram:SpecifiedTradeSettlementPaymentMeans>\
{taxes}{terms}\
<ram:SpecifiedTradeSettlementHeaderMonetarySummation>\
<ram:LineTotalAmount>{net}</ram:LineTotalAmount><ram:TaxBasisTotalAmount>{net}</ram:TaxBasisTotalAmount>\
<ram:TaxTotalAmount currencyID=\"EUR\">{tax}</ram:TaxTotalAmount><ram:RoundingAmount>{rounding}</ram:RoundingAmount>\
<ram:GrandTotalAmount>{grand}</ram:GrandTotalAmount><ram:DuePayableAmount>{due}</ram:DuePayableAmount>\
</ram:SpecifiedTradeSettlementHeaderMonetarySummation>{previous}\
</ram:ApplicableHeaderTradeSettlement>\
</rsm:SupplyChainTradeTransaction></rsm:CrossIndustryInvoice>",
        number = escape(&invoice.number),
        kind = if cancellation { 384 } else { 380 },
        issued = date_time("ram:IssueDateTime", &invoice.issued_on),
        reference = tag("ram:BuyerReference", &d.buyer_reference),
        seller = escape(&s.name),
        contact = tag("ram:PersonName", &s.contact_name),
        phone = tag("ram:CompleteNumber", &s.contact_phone),
        mail = tag("ram:URIID", &s.contact_email),
        seller_address = address(&s.postal_code, &s.address, &s.city),
        seller_email = email(&s.contact_email),
        registration = escape(&registration),
        buyer = escape(&d.buyer_name),
        buyer_address = address(&d.buyer_postal_code, &d.buyer_address, &d.buyer_city),
        buyer_email = email(&d.buyer_email),
        delivery = date_time("ram:OccurrenceDateTime", &d.event_starts_at),
        iban = tag("ram:IBANID", &s.iban.replace(' ', "")),
        net = money(a.net),
        tax = money(a.tax),
        rounding = money(a.rounding),
        grand = money(a.net + a.tax),
        due = money(a.due),
    ))
}

/// 2027-03-05 to 05.03.2027.
pub(crate) fn german_date(value: &str) -> String {
    let mut parts = value.get(..10).unwrap_or(value).split('-');
    match (parts.next(), parts.next(), parts.next()) {
        (Some(y), Some(m), Some(d)) => format!("{d}.{m}.{y}"),
        _ => value.to_string(),
    }
}

/// 129,00 €
fn euro(cents: i64) -> String {
    format!("{} €", money(cents).replace('.', ","))
}

/// Text in two columns, one row per entry.
#[derive(Default)]
struct Row {
    left: String,
    right: String,
    bold: bool,
    /// The heading, set larger and in the colour of the design.
    title: bool,
    /// A payment code instead of text.
    code: Option<String>,
}

fn rows(invoice: &Invoice, design: &Design) -> Vec<Row> {
    let d = &invoice.details;
    let s = &d.seller;
    let a = amounts(invoice);
    let mut out = Vec::new();
    let mut add = |left: String, right: String, bold: bool| {
        out.push(Row {
            left,
            right,
            bold,
            ..Row::default()
        })
    };
    let date = german_date(&d.event_starts_at);
    let filled = |text: &str| {
        documents::fill(
            text,
            &[
                ("name", &d.buyer_name),
                ("veranstaltung", &d.event_name),
                ("datum", &date),
                ("veranstalter", &s.name),
                ("nummer", &invoice.number),
            ],
        )
    };
    let plain = |text: &str| (text.to_string(), String::new());
    for (text, bold) in [
        (s.name.clone(), true),
        (s.address.clone(), false),
        (format!("{} {}", s.postal_code, s.city), false),
        (String::new(), false),
        (d.buyer_name.clone(), false),
        (d.buyer_address.clone(), false),
        (format!("{} {}", d.buyer_postal_code, d.buyer_city), false),
        (String::new(), false),
    ] {
        let (left, right) = plain(&text);
        add(left, right, bold);
    }
    let title = if invoice.kind == "cancellation" {
        "Stornorechnung"
    } else {
        "Rechnung"
    };
    let heading = format!("{title} {}", invoice.number);
    add(heading.clone(), String::new(), true);
    add(
        format!("Rechnungsdatum: {}", german_date(&invoice.issued_on)),
        String::new(),
        false,
    );
    if let Some(number) = &invoice.cancels {
        add(format!("Zu Rechnung {number}"), String::new(), false);
    }
    add(
        format!("{}, {}", d.event_name, german_date(&d.event_starts_at)),
        String::new(),
        false,
    );
    add(String::new(), String::new(), false);
    if !design.text.is_empty() {
        add(filled(&design.text), String::new(), false);
        add(String::new(), String::new(), false);
    }
    add("Leistung".into(), "Betrag".into(), true);
    for p in &a.positions {
        add(
            format!(
                "{} × {} zu {}",
                p.quantity,
                p.line.name,
                euro(p.line.unit_price_cents as i64)
            ),
            euro(p.quantity * p.line.unit_price_cents as i64),
            false,
        );
    }
    add(String::new(), String::new(), false);
    add("Summe netto".into(), euro(a.net), false);
    for (rate, (_, tax)) in &a.taxes {
        add(
            format!("Umsatzsteuer {} %", percent(*rate).replace('.', ",")),
            euro(*tax),
            false,
        );
    }
    if a.rounding != 0 {
        add("Rundung".into(), euro(a.rounding), false);
    }
    add("Gesamtbetrag".into(), euro(a.due), true);
    add(String::new(), String::new(), false);
    if invoice.kind != "cancellation" {
        add(
            format!(
                "Bitte überweisen Sie bis {} mit dem Verwendungszweck {}.",
                german_date(&d.due_date),
                invoice.number
            ),
            String::new(),
            false,
        );
        let mut account = format!("IBAN {}", crate::mails::grouped(&s.iban));
        if !s.bic.is_empty() {
            account = format!("{account}  BIC {}", s.bic);
        }
        add(account, String::new(), false);
    }
    let kind = if s.tax_number.starts_with("DE") {
        "USt-IdNr."
    } else {
        "Steuernummer"
    };
    add(format!("{kind}: {}", s.tax_number), String::new(), false);
    add(
        format!(
            "Kontakt: {}, {}, {}",
            s.contact_name, s.contact_phone, s.contact_email
        ),
        String::new(),
        false,
    );
    if !design.footer.is_empty() {
        add(String::new(), String::new(), false);
        add(filled(&design.footer), String::new(), false);
    }
    for row in &mut out {
        row.title = row.left == heading;
    }
    if design.payment_code
        && invoice.kind != "cancellation"
        && a.due > 0
        && let Ok(code) =
            payments::giro_code(&s.name, &s.iban, &s.bic, a.due as u64, &invoice.number)
        && let Some(at) = out.iter().position(|row| row.left.starts_with("IBAN "))
    {
        out.insert(
            at + 1,
            Row {
                code: Some(code),
                ..Row::default()
            },
        );
    }
    out
}

/// The invoice on A4 pages in its design.
pub(crate) fn pages(invoice: &Invoice, design: &Design, font: Option<&[u8]>) -> Vec<Page> {
    const CODE: f32 = 96.0;
    const BOTTOM: f32 = 790.0;
    let ty = Type { own: font };
    let mut pages = vec![Page::new(595.0, 842.0)];
    let mut y = 70.0;
    let turn = |pages: &mut Vec<Page>, y: &mut f32, height: f32| {
        if *y + height > BOTTOM {
            pages.push(Page::new(595.0, 842.0));
            *y = 70.0;
        }
    };
    for row in rows(invoice, design) {
        if let Some(data) = &row.code {
            turn(&mut pages, &mut y, CODE + 22.0);
            let page = pages.last_mut().expect("never empty");
            page.items.extend(layout::code(60.0, y - 4.0, CODE, data));
            ty.put(
                page,
                170.0,
                y + 40.0,
                "Mit der Banking-App scannen",
                9.0,
                false,
                MUTED,
                Align::Left,
            );
            y += CODE + 16.0;
            continue;
        }
        let (size, color) = if row.title {
            (15.0, design.color.as_str())
        } else {
            (10.5, INK)
        };
        let width = if row.right.is_empty() { 475.0 } else { 380.0 };
        if row.left.is_empty() {
            y += 15.0;
            continue;
        }
        let lines = ty.wrap(&row.left, size, row.bold, width);
        let count = lines.len();
        for (index, line) in lines.into_iter().enumerate() {
            turn(&mut pages, &mut y, 0.0);
            let page = pages.last_mut().expect("never empty");
            ty.put(page, 60.0, y, &line, size, row.bold, color, Align::Left);
            if index + 1 == count {
                let x = 535.0 - ty.width(&row.right, size, row.bold);
                ty.put(page, x, y, &row.right, size, row.bold, color, Align::Left);
            }
            y += size * 1.45;
        }
    }
    pages
}

/// Whether a font can be printed into the archive format invoices use.
pub(crate) fn archive_check(pages: &[Page], font: &[u8]) -> Option<()> {
    let fonts = render::Fonts::new(Some(font))?;
    let mut document = archive()?;
    render::draw(&mut document, pages, &fonts)?;
    document.finish().ok().map(|_| ())
}

fn archive() -> Option<Document> {
    let configuration = ConfigurationBuilder::new()
        .with_archival_validator(Archival::A3_B)
        .finish()
        .ok()?;
    Some(Document::new_with(SerializeSettings {
        configuration,
        enable_tagging: false,
        ..Default::default()
    }))
}

/// The XMP properties that tell a program which file in the PDF is the invoice.
const FACTUR_X: &str = r#"<rdf:Description rdf:about="" xmlns:fx="urn:factur-x:pdfa:CrossIndustryDocument:invoice:1p0#">
<fx:DocumentType>INVOICE</fx:DocumentType><fx:DocumentFileName>factur-x.xml</fx:DocumentFileName>
<fx:Version>1.0</fx:Version><fx:ConformanceLevel>EN 16931</fx:ConformanceLevel></rdf:Description>
<rdf:Description rdf:about="" xmlns:pdfaExtension="http://www.aiim.org/pdfa/ns/extension/" xmlns:pdfaSchema="http://www.aiim.org/pdfa/ns/schema#" xmlns:pdfaProperty="http://www.aiim.org/pdfa/ns/property#">
<pdfaExtension:schemas><rdf:Bag><rdf:li rdf:parseType="Resource">
<pdfaSchema:schema>Factur-X PDFA Extension Schema</pdfaSchema:schema>
<pdfaSchema:namespaceURI>urn:factur-x:pdfa:CrossIndustryDocument:invoice:1p0#</pdfaSchema:namespaceURI>
<pdfaSchema:prefix>fx</pdfaSchema:prefix>
<pdfaSchema:property><rdf:Seq>
<rdf:li rdf:parseType="Resource"><pdfaProperty:name>DocumentFileName</pdfaProperty:name><pdfaProperty:valueType>Text</pdfaProperty:valueType><pdfaProperty:category>external</pdfaProperty:category><pdfaProperty:description>name of the embedded XML invoice file</pdfaProperty:description></rdf:li>
<rdf:li rdf:parseType="Resource"><pdfaProperty:name>DocumentType</pdfaProperty:name><pdfaProperty:valueType>Text</pdfaProperty:valueType><pdfaProperty:category>external</pdfaProperty:category><pdfaProperty:description>INVOICE</pdfaProperty:description></rdf:li>
<rdf:li rdf:parseType="Resource"><pdfaProperty:name>Version</pdfaProperty:name><pdfaProperty:valueType>Text</pdfaProperty:valueType><pdfaProperty:category>external</pdfaProperty:category><pdfaProperty:description>version of the Factur-X XML schema</pdfaProperty:description></rdf:li>
<rdf:li rdf:parseType="Resource"><pdfaProperty:name>ConformanceLevel</pdfaProperty:name><pdfaProperty:valueType>Text</pdfaProperty:valueType><pdfaProperty:category>external</pdfaProperty:category><pdfaProperty:description>conformance level of the XML invoice</pdfaProperty:description></rdf:li>
</rdf:Seq></pdfaSchema:property></rdf:li></rdf:Bag></pdfaExtension:schemas></rdf:Description>
"#;

fn add_factur_x(pdf: &[u8]) -> Option<Vec<u8>> {
    let mut doc = lopdf::Document::load_mem(pdf).ok()?;
    let id = doc
        .catalog()
        .ok()?
        .get(b"Metadata")
        .ok()?
        .as_reference()
        .ok()?;
    let stream = doc.get_object_mut(id).ok()?.as_stream_mut().ok()?;
    let xmp = String::from_utf8(stream.content.clone()).ok()?;
    let at = xmp.rfind("</rdf:RDF>")?;
    let xmp = format!("{}{FACTUR_X}{}", &xmp[..at], &xmp[at..]);
    stream.set_plain_content(xmp.into_bytes());
    let mut out = Vec::new();
    doc.save_to(&mut out).ok()?;
    Some(out)
}

/// (net, tax, rounding) in cents, as printed on the invoice.
pub(crate) fn sums(invoice: &Invoice) -> (i64, i64, i64) {
    let a = amounts(invoice);
    (a.net, a.tax, a.rounding)
}

fn load(data: &'static [u8]) -> Result<(Font, FontRef<'static>)> {
    Ok((
        Font::new(data.into(), 0).ok_or(FAILED)?,
        FontRef::new(data).map_err(|_| FAILED)?,
    ))
}

type Loaded = (Font, FontRef<'static>);

fn regular_and_bold() -> Result<(Loaded, Loaded)> {
    Ok((
        load(include_bytes!("fonts/LiberationSans-Regular.ttf"))?,
        load(include_bytes!("fonts/LiberationSans-Bold.ttf"))?,
    ))
}

/// A list on A4 pages with four columns and a sum, the head repeated on every page.
pub(crate) fn table_pdf(
    title: &str,
    head: [&str; 4],
    rows: &[[String; 4]],
    total: &str,
) -> Result<Vec<u8>> {
    const LEFT: [f32; 4] = [50.0, 160.0, 235.0, 470.0];
    let (regular, bold) = regular_and_bold()?;
    let mut document = Document::new();
    let short = |text: &str| -> String {
        if text.chars().count() > 42 {
            format!("{}…", text.chars().take(41).collect::<String>())
        } else {
            text.to_string()
        }
    };
    let mut rest = rows.iter().peekable();
    let mut first = true;
    while first || rest.peek().is_some() {
        first = false;
        let mut page = document.start_page_with(PageSettings::from_wh(595.0, 842.0).ok_or(FAILED)?);
        let mut surface = page.surface();
        let mut text = |x: f32, y: f32, (font, glyphs): &Loaded, size: f32, value: &str| {
            surface.draw_text(
                Point::from_xy(x, y),
                font.clone(),
                size,
                &printable(value, glyphs),
                false,
                TextDirection::Auto,
            );
        };
        text(50.0, 60.0, &bold, 14.0, title);
        for (x, value) in LEFT.iter().zip(head) {
            text(*x, 90.0, &bold, 10.0, value);
        }
        let mut y = 108.0;
        while y < 780.0 {
            let Some(row) = rest.next() else { break };
            for (x, value) in LEFT.iter().zip(row) {
                text(*x, y, &regular, 10.0, &short(value));
            }
            y += 15.0;
        }
        if rest.peek().is_none() {
            text(LEFT[2], y + 10.0, &bold, 10.0, "Summe");
            text(LEFT[3], y + 10.0, &bold, 10.0, total);
        }
        surface.finish();
        page.finish();
    }
    document.finish().map_err(|error| {
        tracing::error!(?error, "list PDF");
        FAILED
    })
}

/// ZUGFeRD: a readable PDF/A-3 with the same invoice as XML inside.
pub fn pdf(invoice: &Invoice) -> Result<Vec<u8>> {
    pdf_in(invoice, &Design::plain(), None)
}

/// Like `pdf`, in a design and, if given, the organizer's own font.
pub fn pdf_in(invoice: &Invoice, design: &Design, font: Option<&[u8]>) -> Result<Vec<u8>> {
    let xml = xml(invoice, Profile::Zugferd)?;
    let fonts = render::Fonts::new(font).ok_or(FAILED)?;
    let mut document = archive().ok_or(FAILED)?;
    let part = |from: usize, to: usize| -> u16 {
        invoice
            .issued_at
            .get(from..to)
            .and_then(|v| v.parse().ok())
            .unwrap_or_default()
    };
    let issued = DateTime::new(part(0, 4))
        .month(part(5, 7) as u8)
        .day(part(8, 10) as u8)
        .hour(part(11, 13) as u8)
        .minute(part(14, 16) as u8)
        .second(part(17, 19) as u8)
        .utc_offset_hour(0)
        .utc_offset_minute(0);
    document.set_metadata(
        Metadata::new()
            .title(format!("Rechnung {}", invoice.number))
            .language("de-DE".into())
            .creator("Bestix".into())
            .creation_date(issued),
    );
    document
        .embed_file(EmbeddedFile {
            path: "factur-x.xml".into(),
            mime_type: MimeType::new("text/xml"),
            description: Some("Rechnungsdaten (Factur-X / ZUGFeRD)".into()),
            association_kind: AssociationKind::Alternative,
            data: xml.into_bytes().into(),
            modification_date: Some(issued),
            compress: None,
            location: None,
        })
        .ok_or(FAILED)?;

    render::draw(&mut document, &pages(invoice, design, font), &fonts).ok_or(FAILED)?;
    let pdf = document.finish().map_err(|error| {
        tracing::error!(?error, "invoice PDF");
        FAILED
    })?;
    add_factur_x(&pdf).ok_or(FAILED)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::invoices::{Details, Seller};

    #[test]
    fn amounts_read_as_money() {
        assert_eq!(money(38700), "387.00");
        assert_eq!(money(-5), "-0.05");
        assert_eq!(divide(-12900 * 10_000, 11_900), -10840);
    }

    fn invoice(name: &str) -> Invoice {
        Invoice {
            number: "RE-2027-0001".into(),
            kind: "invoice".into(),
            total_cents: 12900,
            cancels: None,
            issued_at: "2027-03-05T09:00:00Z".into(),
            issued_on: "2027-03-05".into(),
            design: None,
            details: Details {
                // Printed bold; the other names are regular.
                seller: Seller {
                    name: name.into(),
                    ..Default::default()
                },
                buyer_name: name.into(),
                buyer_email: "robin@example.test".into(),
                buyer_address: String::new(),
                buyer_postal_code: String::new(),
                buyer_city: String::new(),
                buyer_reference: String::new(),
                due_date: "2027-03-19".into(),
                event_name: name.into(),
                event_starts_at: "2027-09-18T09:00".into(),
                lines: vec![Line {
                    name: name.into(),
                    quantity: 1,
                    unit_price_cents: 12900,
                    tax_rate_bp: 1900,
                }],
            },
        }
    }

    #[test]
    fn a_pdf_is_made_from_every_character() {
        let all: Vec<char> = ('\u{1}'..='\u{1ffff}').collect();
        for part in all.chunks(8192) {
            let name: String = part
                .chunks(60)
                .map(|c| c.iter().collect::<String>() + " ")
                .collect();
            assert!(pdf(&invoice(&name)).is_ok(), "from {:?}", part[0]);
        }
    }

    #[test]
    fn the_account_is_printed_in_blocks_and_a_missing_bic_is_left_out() {
        let mut i = invoice("Kim Muster");
        i.details.seller.iban = "DE02120300000000202051".into();
        let account = |i: &Invoice| {
            rows(i, &Design::plain())
                .into_iter()
                .find(|row| row.left.starts_with("IBAN "))
                .unwrap()
                .left
        };
        assert_eq!(account(&i), "IBAN DE02 1203 0000 0000 2020 51");
        i.details.seller.bic = "BYLADEM1001".into();
        assert_eq!(
            account(&i),
            "IBAN DE02 1203 0000 0000 2020 51  BIC BYLADEM1001"
        );
    }
}
