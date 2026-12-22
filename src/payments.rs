//! Payment by bank transfer. The QR code on an invoice carries these lines (EPC069-12, "GiroCode").

use crate::error::{Error, Result};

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
