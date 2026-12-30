//! Reads bank statements: CAMT (ISO 20022 camt.052, .053, .054) and the CSV exports of German banks. Only the
//! reading; what a transaction means for an order is decided in `payments`.

use crate::error::{Error, Result};

/// Money that came in.
#[derive(Debug, PartialEq, Default)]
pub struct Incoming {
    /// YYYY-MM-DD.
    pub booked_on: String,
    pub cents: i64,
    pub payer: String,
    pub iban: String,
    /// What the payer wrote.
    pub purpose: String,
    /// The bank's own reference, if it gives one.
    pub bank_reference: String,
}

#[derive(Debug, Default)]
pub struct Statement {
    pub incoming: Vec<Incoming>,
    /// Lines that are no incoming payment in euro: money going out, pending or other currencies.
    pub ignored: u32,
}

/// Most lines one file may have.
const MOST: usize = 5_000;

const UNREADABLE: &str = "Der Kontoauszug ist nicht lesbar. Bitte laden Sie bei Ihrer Bank den Auszug als CAMT \
                          (XML) oder CSV herunter und wählen Sie diese Datei.";

fn unreadable() -> Error {
    Error::Invalid(UNREADABLE)
}

/// Banks still write CSV in the Windows code page.
fn decode(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(text) => text.trim_start_matches('\u{feff}').to_string(),
        Err(_) => bytes
            .iter()
            .map(|&b| match b {
                0x80 => '€',
                b => char::from(b),
            })
            .collect(),
    }
}

pub fn read(bytes: &[u8]) -> Result<Statement> {
    if bytes.starts_with(b"%PDF") || bytes.starts_with(b"PK") || bytes.contains(&0) {
        return Err(unreadable());
    }
    let text = decode(bytes);
    let statement = if text.trim_start().starts_with('<') {
        camt(&text)?
    } else {
        csv(&text)?
    };
    if statement.incoming.len() + statement.ignored as usize > MOST {
        return Err(Error::Invalid(
            "Der Kontoauszug ist nicht lesbar: Er hat mehr als 5000 Zeilen. Bitte wählen Sie einen kürzeren Zeitraum.",
        ));
    }
    Ok(statement)
}

/// "1.234,56", "1234.56", "+12,00 €" or "-3" in cents.
fn cents(text: &str) -> Option<i64> {
    let plain: String = text
        .chars()
        .filter(|c| !c.is_whitespace() && !matches!(c, '€' | '+' | '\''))
        .collect();
    let plain = plain.trim_end_matches("EUR");
    let (negative, plain) = match plain.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, plain),
    };
    // The last comma or point with one or two digits behind it separates the cents.
    let (whole, part) = match plain.rfind([',', '.']) {
        Some(at) if (1..=2).contains(&(plain.len() - at - 1)) => (&plain[..at], &plain[at + 1..]),
        _ => (plain, ""),
    };
    let whole: String = whole.chars().filter(|c| !matches!(c, ',' | '.')).collect();
    if whole.is_empty()
        || whole.len() > 12
        || !whole
            .bytes()
            .chain(part.bytes())
            .all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let value = whole.parse::<i64>().ok()? * 100 + format!("{part:0<2}").parse::<i64>().ok()?;
    Some(if negative { -value } else { value })
}

/// "22.12.2026", "22.12.26" or "2026-12-22" as YYYY-MM-DD.
fn date(text: &str) -> Option<String> {
    let text = text.trim();
    let number = |v: &str, max: u32| {
        v.parse::<u32>()
            .ok()
            .filter(|n| (1..=max).contains(n) && v.bytes().all(|b| b.is_ascii_digit()))
    };
    let (year, month, day) = match text.split('.').collect::<Vec<_>>()[..] {
        [day, month, year] => (year, month, day),
        _ => match text.get(..10)?.split('-').collect::<Vec<_>>()[..] {
            [year, month, day] => (year, month, day),
            _ => return None,
        },
    };
    let year = match year.len() {
        2 => 2000 + number(year, 99)?,
        4 => number(year, 9999)?,
        _ => return None,
    };
    let (month, day) = (number(month, 12)?, number(day, 31)?);
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    (day <= days).then(|| format!("{year:04}-{month:02}-{day:02}"))
}

// ---- CAMT ---------------------------------------------------------------------------------------------------

type Node<'a, 'b> = roxmltree::Node<'a, 'b>;

fn child<'a, 'b>(node: Node<'a, 'b>, name: &str) -> Option<Node<'a, 'b>> {
    node.children().find(|c| c.tag_name().name() == name)
}

/// The node at the end of a path of element names.
fn at<'a, 'b>(node: Node<'a, 'b>, path: &str) -> Option<Node<'a, 'b>> {
    path.split('/').try_fold(node, child)
}

fn text_at<'a>(node: Node<'a, '_>, path: &str) -> &'a str {
    at(node, path)
        .and_then(|n| n.text())
        .unwrap_or_default()
        .trim()
}

fn camt(text: &str) -> Result<Statement> {
    // Document type definitions are refused by the parser, so a file cannot make it expand entities.
    let document = roxmltree::Document::parse(text).map_err(|_| unreadable())?;
    let root = document.root_element();
    let body = ["BkToCstmrStmt", "BkToCstmrAcctRpt", "BkToCstmrDbtCdtNtfctn"]
        .iter()
        .find_map(|name| child(root, name))
        .ok_or_else(unreadable)?;
    let mut out = Statement::default();
    let entries = body
        .children()
        .flat_map(|statement| statement.children())
        .filter(|n| n.tag_name().name() == "Ntry");
    for entry in entries {
        let status = match text_at(entry, "Sts/Cd") {
            "" => text_at(entry, "Sts"),
            code => code,
        };
        let credit = text_at(entry, "CdtDbtInd") == "CRDT";
        let reversal = text_at(entry, "RvslInd") == "true";
        let amount = at(entry, "Amt").ok_or_else(unreadable)?;
        if !credit || reversal || status == "PDNG" || amount.attribute("Ccy") != Some("EUR") {
            out.ignored += 1;
            continue;
        }
        let booked_on = ["BookgDt/Dt", "BookgDt/DtTm", "ValDt/Dt"]
            .iter()
            .find_map(|path| date(text_at(entry, path)))
            .ok_or_else(unreadable)?;
        let total = amount.text().and_then(cents).ok_or_else(unreadable)?;
        let details: Vec<Node> = entry
            .children()
            .filter(|n| n.tag_name().name() == "NtryDtls")
            .flat_map(|n| n.children())
            .filter(|n| n.tag_name().name() == "TxDtls")
            .collect();
        let own = |detail: Node| {
            ["Amt", "AmtDtls/TxAmt/Amt"]
                .iter()
                .find_map(|path| at(detail, path))
                .and_then(|n| n.text())
                .and_then(cents)
        };
        // A collective booking is taken apart only if every part says its amount.
        let split = details.len() > 1
            && details.iter().map(|d| own(*d)).sum::<Option<i64>>() == Some(total);
        let parts: Vec<(Option<Node>, i64)> = if split {
            details
                .iter()
                .map(|d| (Some(*d), own(*d).unwrap_or_default()))
                .collect()
        } else {
            vec![(details.first().copied(), total)]
        };
        for (index, (detail, cents)) in parts.into_iter().enumerate() {
            let mut incoming = Incoming {
                booked_on: booked_on.clone(),
                cents,
                bank_reference: text_at(entry, "AcctSvcrRef").to_string(),
                ..Default::default()
            };
            if split {
                incoming.bank_reference.push_str(&format!("/{index}"));
            }
            if let Some(detail) = detail {
                incoming.payer = match text_at(detail, "RltdPties/Dbtr/Pty/Nm") {
                    "" => text_at(detail, "RltdPties/Dbtr/Nm"),
                    name => name,
                }
                .to_string();
                incoming.iban = text_at(detail, "RltdPties/DbtrAcct/Id/IBAN").to_string();
                incoming.purpose = detail
                    .descendants()
                    .filter(|n| {
                        n.tag_name().name() == "Ustrd"
                            || (n.tag_name().name() == "Ref"
                                && n.parent()
                                    .is_some_and(|p| p.tag_name().name() == "CdtrRefInf"))
                    })
                    .filter_map(|n| n.text())
                    .collect::<Vec<_>>()
                    .join(" ");
            }
            out.incoming.push(incoming);
        }
    }
    Ok(out)
}

// ---- CSV ----------------------------------------------------------------------------------------------------

/// The rows of a CSV file; quoted cells may hold separators, quotes and line breaks.
fn rows(text: &str, separator: char) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut cell = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                cell.push('"');
                chars.next();
            }
            '"' if quoted => quoted = false,
            '"' if cell.is_empty() => quoted = true,
            c if c == separator && !quoted => row.push(std::mem::take(&mut cell)),
            '\n' if !quoted => {
                row.push(std::mem::take(&mut cell));
                rows.push(std::mem::take(&mut row));
            }
            '\r' if !quoted => {}
            c => cell.push(c),
        }
    }
    if !cell.is_empty() || !row.is_empty() {
        row.push(cell);
        rows.push(row);
    }
    rows.retain(|r| r.iter().any(|c| !c.trim().is_empty()));
    rows
}

struct Columns {
    date: usize,
    amount: usize,
    purpose: usize,
    payer: Option<usize>,
    iban: Option<usize>,
    currency: Option<usize>,
    /// "S" (money out) or "H" (money in) next to an unsigned amount.
    side: Option<usize>,
}

fn columns(header: &[String]) -> Option<Columns> {
    let names: Vec<String> = header.iter().map(|h| h.trim().to_lowercase()).collect();
    // The first wanted word that some column starts with, else one it contains.
    let find = |wanted: &[&str]| {
        wanted
            .iter()
            .find_map(|w| names.iter().position(|n| n.starts_with(w)))
            .or_else(|| {
                wanted
                    .iter()
                    .find_map(|w| names.iter().position(|n| n.contains(w)))
            })
    };
    Some(Columns {
        date: find(&[
            "buchungstag",
            "buchungsdatum",
            "buchung",
            "valuta",
            "wertstellung",
            "datum",
        ])?,
        amount: find(&["betrag", "umsatz in", "amount"])
            .or_else(|| names.iter().position(|n| n == "umsatz"))?,
        purpose: find(&["verwendungszweck", "buchungsdetails", "reference"])?,
        payer: find(&[
            "name zahlungsbeteiligter",
            "beguenstigter/zahlungspflichtiger",
            "begünstigter/zahlungspflichtiger",
            "zahlungspflichtig",
            "auftraggeber",
            "name",
        ]),
        iban: find(&["iban zahlungsbeteiligter", "kontonummer/iban", "iban"]),
        currency: find(&["waehrung", "währung", "currency"]),
        side: names.iter().position(|n| n == "s/h" || n == "soll/haben"),
    })
}

fn csv(text: &str) -> Result<Statement> {
    for separator in [';', ',', '\t'] {
        let rows = rows(text, separator);
        // Some banks write a few lines about the account before the table.
        let header = rows
            .iter()
            .take(30)
            .enumerate()
            .find_map(|(i, r)| columns(r).filter(|_| r.len() >= 3).map(|c| (i, c)));
        let Some((start, col)) = header else {
            continue;
        };
        let mut out = Statement::default();
        for row in &rows[start + 1..] {
            let cell = |i: usize| row.get(i).map(|c| c.trim()).unwrap_or_default();
            let optional = |i: Option<usize>| i.map(cell).unwrap_or_default();
            // Balance lines at the end have no date.
            if cell(col.date).is_empty() {
                continue;
            }
            let (Some(booked_on), Some(mut amount)) =
                (date(cell(col.date)), cents(cell(col.amount)))
            else {
                return Err(unreadable());
            };
            if optional(col.side).eq_ignore_ascii_case("s") {
                amount = -amount.abs();
            }
            let currency = optional(col.currency);
            if amount <= 0 || !(currency.is_empty() || currency == "EUR" || currency == "€") {
                out.ignored += 1;
                continue;
            }
            out.incoming.push(Incoming {
                booked_on,
                cents: amount,
                payer: optional(col.payer).to_string(),
                iban: optional(col.iban).to_string(),
                purpose: cell(col.purpose).to_string(),
                bank_reference: String::new(),
            });
        }
        return Ok(out);
    }
    Err(unreadable())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn amounts_and_days_are_read_as_banks_write_them() {
        for (text, value) in [
            ("1.234,56", Some(123_456)),
            ("1,234.56", Some(123_456)),
            ("+258,00 €", Some(25_800)),
            ("-40", Some(-4_000)),
            ("1.234", Some(123_400)),
            ("12,5", Some(1_250)),
            ("zwoelf", None),
            ("", None),
            ("1,2,3x", None),
        ] {
            assert_eq!(cents(text), value, "{text}");
        }
        assert_eq!(date("22.12.26").as_deref(), Some("2026-12-22"));
        assert_eq!(date("2026-12-22T10:00:00").as_deref(), Some("2026-12-22"));
        assert_eq!(date("31.02.2026"), None);
    }

    #[test]
    fn csv_of_different_banks_is_read() {
        // Code page of Windows, lines before the table, unsigned amounts with a side.
        let file = b"Konto;123\n\nBuchungstag;Auftraggeber;Verwendungszweck;Umsatz;S/H\n22.12.2026;J\xfcrgen;\"a;\nb\";12,00;H\n22.12.2026;x;y;3,00;S\n;;Endsaldo;9,00;H\n";
        let s = read(file).unwrap();
        assert_eq!(s.ignored, 1);
        assert_eq!(s.incoming.len(), 1);
        assert_eq!(s.incoming[0].payer, "Jürgen");
        assert_eq!(s.incoming[0].purpose, "a;\nb");
        let file = "Buchungsdatum,Zahlungspflichtige*r,Zahlungsempfänger*in,Verwendungszweck,IBAN,Betrag (€)\n\
                    22.12.26,Kim,Verein,RE-1,DE00,\"1.234,00\"\n";
        let s = read(file.as_bytes()).unwrap();
        assert_eq!(
            (s.incoming[0].payer.as_str(), s.incoming[0].cents),
            ("Kim", 123_400)
        );
    }

    #[test]
    fn a_collective_booking_is_taken_apart_and_pending_money_waits() {
        let file = r#"<Document><BkToCstmrStmt><Stmt>
            <Ntry><Amt Ccy="EUR">30.00</Amt><CdtDbtInd>CRDT</CdtDbtInd><BookgDt><Dt>2026-12-22</Dt></BookgDt>
            <NtryDtls><TxDtls><AmtDtls><TxAmt><Amt Ccy="EUR">10.00</Amt></TxAmt></AmtDtls></TxDtls>
            <TxDtls><Amt Ccy="EUR">20.00</Amt><RmtInf><Strd><CdtrRefInf><Ref>RF18</Ref></CdtrRefInf></Strd></RmtInf></TxDtls></NtryDtls></Ntry>
            <Ntry><Amt Ccy="EUR">5.00</Amt><CdtDbtInd>CRDT</CdtDbtInd><Sts>PDNG</Sts></Ntry>
            </Stmt></BkToCstmrStmt></Document>"#;
        let s = read(file.as_bytes()).unwrap();
        assert_eq!(s.ignored, 1);
        assert_eq!(
            s.incoming.iter().map(|i| i.cents).collect::<Vec<_>>(),
            [1000, 2000]
        );
        assert_eq!(s.incoming[1].purpose, "RF18");
        assert!(read(b"<!DOCTYPE x [<!ENTITY a \"b\">]><Document/>").is_err());
    }
}
