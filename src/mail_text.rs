//! The mails Bestix sends: when, with which placeholders, the program's own wording, and how text and values
//! become the plain and the HTML part.

use std::collections::BTreeMap;

pub struct Kind {
    pub id: &'static str,
    pub label: &'static str,
    /// When it is sent, for the organizer.
    pub when: &'static str,
    pub subject: &'static str,
    pub body: &'static str,
}

/// Placeholders every kind knows.
const COMMON: &[&str] = &[
    "name",
    "veranstaltung",
    "termin",
    "ort",
    "veranstalter",
    "bestellung",
    "betrag",
    "zahlung",
    "rechnung",
];

pub const KINDS: &[Kind] = &[
    Kind {
        id: "order",
        label: "Bestellung mit Rechnung",
        when: "Sofort nach der Bestellung, mit der Rechnung als PDF.",
        subject: "Ihre Bestellung: {veranstaltung}",
        body: "Hallo {name},\n\nvielen Dank für Ihre Bestellung.\n\n{veranstaltung}\n{termin}\n{ort}\n\n\
               {bestellung}\n\n{zahlung}\n\nIhre Bestellung zum Nachsehen:\n{link}\n\nViele Grüße\n{veranstalter}",
    },
    Kind {
        id: "paid",
        label: "Zahlung eingegangen",
        when: "Sobald die Zahlung eingetragen ist.",
        subject: "Zahlung eingegangen: {veranstaltung}",
        body: "Hallo {name},\n\nIhre Zahlung ist da. Ihre Plätze sind fest gebucht:\n\n{bestellung}\n\n\
               {veranstaltung}\n{termin}\n{ort}\n\nViele Grüße\n{veranstalter}",
    },
    Kind {
        id: "reminder",
        label: "Zahlungserinnerung",
        when: "Drei Tage bevor die Reservierung abläuft, wenn noch nicht bezahlt ist.",
        subject: "Bitte noch überweisen: {veranstaltung}",
        body: "Hallo {name},\n\nfür Ihre Bestellung fehlt uns noch die Zahlung.\n\n{bestellung}\n\n{zahlung}\n\n\
               Ohne Zahlung werden die Plätze danach wieder frei. Haben Sie gerade erst überwiesen, müssen Sie \
               nichts tun.\n\nViele Grüße\n{veranstalter}",
    },
    Kind {
        id: "day_before",
        label: "Am Vortag",
        when: "Am Tag vor der Veranstaltung ab 9 Uhr, an alle mit bezahlter Bestellung.",
        subject: "Morgen: {veranstaltung}",
        body: "Hallo {name},\n\nmorgen ist es so weit.\n\n{veranstaltung}\n{termin}\n{ort}\n\n{bestellung}\n\n\
               Wir freuen uns auf Sie.\n{veranstalter}",
    },
    Kind {
        id: "changed",
        label: "Änderung der Veranstaltung",
        when: "Wenn Sie bei der Veranstaltung eine Änderung mitteilen.",
        subject: "Änderung: {veranstaltung}",
        body: "Hallo {name},\n\nbei {veranstaltung} ({termin}) hat sich etwas geändert:\n\n{nachricht}\n\n\
               Viele Grüße\n{veranstalter}",
    },
    Kind {
        id: "called_off",
        label: "Absage der Veranstaltung",
        when: "Wenn Sie bei der Veranstaltung die Absage mitteilen.",
        subject: "Absage: {veranstaltung}",
        body: "Hallo {name},\n\nleider müssen wir {veranstaltung} ({termin}) absagen.\n\n{nachricht}\n\n\
               Viele Grüße\n{veranstalter}",
    },
    Kind {
        id: "cancelled",
        label: "Storno",
        when: "Wenn eine Bestellung storniert wird oder unbezahlt abläuft, mit der Stornorechnung.",
        subject: "Storniert: {veranstaltung}",
        body: "Hallo {name},\n\nIhre Bestellung für {veranstaltung} ({termin}) ist storniert, die Plätze sind wieder \
               frei.\n\n{bestellung}\n\nHaben Sie schon überwiesen, melden Sie sich bitte bei uns.\n\n\
               Viele Grüße\n{veranstalter}",
    },
    Kind {
        id: "message",
        label: "Nachricht an alle",
        when: "Wenn Sie bei der Veranstaltung eine Nachricht an alle Teilnehmer schicken.",
        subject: "{veranstaltung}: eine Nachricht für Sie",
        body: "Hallo {name},\n\n{nachricht}\n\nViele Grüße\n{veranstalter}",
    },
];

pub fn kind(id: &str) -> Option<&'static Kind> {
    KINDS.iter().find(|k| k.id == id)
}

impl Kind {
    /// Whether the organizer writes a message when sending it.
    pub fn takes_message(&self) -> bool {
        matches!(self.id, "changed" | "called_off" | "message")
    }

    pub fn placeholders(&self) -> Vec<&'static str> {
        let mut all = COMMON.to_vec();
        if self.id == "order" {
            all.push("link");
        }
        if self.takes_message() {
            all.push("nachricht");
        }
        all
    }
}

/// The words in braces.
pub fn used(text: &str) -> impl Iterator<Item = &str> {
    text.split('{').skip(1).filter_map(|rest| {
        let (word, _) = rest.split_once('}')?;
        (!word.is_empty() && word.chars().all(|c| c.is_alphabetic() || c == '_')).then_some(word)
    })
}

/// Puts the values in, once: braces inside a value stay what they are.
pub fn fill(text: &str, values: &BTreeMap<&str, String>) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find('{') {
        out.push_str(&rest[..start]);
        rest = &rest[start..];
        let value = rest[1..]
            .split_once('}')
            .and_then(|(word, after)| Some((values.get(word)?, after)));
        match value {
            Some((value, after)) => {
                out.push_str(value);
                rest = after;
            }
            None => {
                out.push('{');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    // A value that is empty leaves no gap of blank lines.
    while out.contains("\n\n\n") {
        out = out.replace("\n\n\n", "\n\n");
    }
    out.trim().to_string()
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// What frames the text of a mail.
pub struct Frame<'a> {
    pub organizer: &'a str,
    pub event: &'a str,
    /// The paper of the event's tickets.
    pub paper: &'a str,
    pub imprint_url: &'a str,
    pub privacy_url: &'a str,
}

/// The HTML part: the event's paper on top, then the text as written. Only inline styles, as mail programs want.
pub fn html(frame: &Frame, text: &str) -> String {
    let paper = match frame.paper {
        "yellow" => "#f1e2b6",
        "rose" => "#eccfc4",
        "blue" => "#cddde1",
        _ => "#cbe0c8",
    };
    let body: String = text
        .split("\n\n")
        .map(|paragraph| {
            let lines: Vec<String> = paragraph
                .lines()
                .map(|line| {
                    let line = escape(line);
                    if line.starts_with("https://") || line.starts_with("http://") {
                        format!("<a href=\"{line}\" style=\"color:#1c6b3c\">{line}</a>")
                    } else {
                        line
                    }
                })
                .collect();
            format!("<p style=\"margin:0 0 16px\">{}</p>", lines.join("<br>"))
        })
        .collect();
    let links: Vec<String> = [
        ("Impressum", frame.imprint_url),
        ("Datenschutz", frame.privacy_url),
    ]
    .iter()
    .filter(|(_, url)| !url.is_empty())
    .map(|(label, url)| {
        format!(
            "<a href=\"{}\" style=\"color:#55555c\">{label}</a>",
            escape(url)
        )
    })
    .collect();
    format!(
        "<!doctype html><html lang=\"de\"><head><meta charset=\"utf-8\">\
         <meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"></head>\
         <body style=\"margin:0;padding:16px;background:#f3f4f1;color:#1d1d1f;\
         font:16px/1.5 system-ui,-apple-system,'Segoe UI',Arial,sans-serif\">\
         <div style=\"max-width:560px;margin:0 auto;background:#ffffff;border-radius:14px;overflow:hidden\">\
         <div style=\"background:{paper};padding:20px 24px;border-bottom:2px dashed #1b322244\">\
         <div style=\"font-size:13px\">{organizer}</div>\
         <div style=\"font:700 24px/1.25 Georgia,serif;overflow-wrap:anywhere\">{event}</div></div>\
         <div style=\"padding:24px;overflow-wrap:anywhere\">{body}</div></div>\
         <p style=\"max-width:560px;margin:12px auto;font-size:13px;color:#55555c;text-align:center\">{links}</p>\
         </body></html>",
        organizer = escape(frame.organizer),
        event = escape(frame.event),
        links = links.join(" · "),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_programs_wording_only_uses_what_its_kind_knows() {
        for k in KINDS {
            let known = k.placeholders();
            for word in used(k.subject).chain(used(k.body)) {
                assert!(known.contains(&word), "{}: {word}", k.id);
            }
            assert_eq!(used(k.body).any(|w| w == "nachricht"), k.takes_message());
        }
    }

    #[test]
    fn values_are_put_in_once_and_escaped() {
        let values = BTreeMap::from([("name", "{ort} <i>".to_string()), ("ort", "Halle".into())]);
        let text = fill("Hallo {name} {x} {", &values);
        assert_eq!(text, "Hallo {ort} <i> {x} {");
        let frame = Frame {
            organizer: "A & B",
            event: "Tag",
            paper: "rose",
            imprint_url: "",
            privacy_url: "",
        };
        let out = html(&frame, &text);
        assert!(out.contains("&lt;i&gt;") && out.contains("A &amp; B"));
    }
}
