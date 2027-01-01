//! The cards of a paid order as a PDF, one page per place. Each card has its own number with a check part that
//! only this installation can make, so an entry check can later tell a real card without a list of them.

use crate::crypto::DataKey;
use crate::error::{Error, Result};
use crate::layout::{Type, printable};
use hmac::{Hmac, KeyInit, Mac};
use krilla::Document;
use krilla::color::rgb;
use krilla::geom::{PathBuilder, Point, Rect};
use krilla::page::PageSettings;
use krilla::paint::Fill;
use krilla::text::{Font, TextDirection};
use sha2::Sha256;
use skrifa::FontRef;

const FAILED: Error = Error::Invalid("Die Karten ließen sich nicht erstellen.");

/// What all cards of an order share.
pub struct Cards<'a> {
    pub order: u64,
    pub organizer: &'a str,
    pub event: &'a str,
    pub when: &'a str,
    /// Name and street of the venue; empty lines are left out.
    pub place: &'a [String],
    pub paper: &'a str,
    pub holder: &'a str,
}

/// The number printed on the `n`th card (from 1) of an order.
pub fn number(key: &DataKey, order: u64, n: usize) -> String {
    let mut mac = <Hmac<Sha256> as KeyInit>::new_from_slice(&key.derived("ticket"))
        .expect("HMAC accepts any key length");
    mac.update(format!("{order}:{n}").as_bytes());
    // Without letters and digits that look alike.
    const LETTERS: &[u8; 32] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    let check: String = mac
        .finalize()
        .into_bytes()
        .iter()
        .take(10)
        .map(|b| char::from(LETTERS[usize::from(b % 32)]))
        .collect();
    format!("{order}-{n}-{}-{}", &check[..5], &check[5..])
}

/// The colour of the event's paper.
fn colour(paper: &str) -> rgb::Color {
    match paper {
        "yellow" => rgb::Color::new(0xf1, 0xe2, 0xb6),
        "rose" => rgb::Color::new(0xec, 0xcf, 0xc4),
        "blue" => rgb::Color::new(0xcd, 0xdd, 0xe1),
        _ => rgb::Color::new(0xcb, 0xe0, 0xc8),
    }
}

/// `kinds`: the ticket type of each card.
pub fn pdf(key: &DataKey, cards: &Cards<'_>, kinds: &[&str]) -> Result<Vec<u8>> {
    let load = |data: &'static [u8]| -> Result<(Font, FontRef<'static>)> {
        Ok((
            Font::new(data.into(), 0).ok_or(FAILED)?,
            FontRef::new(data).map_err(|_| FAILED)?,
        ))
    };
    let regular = load(include_bytes!("fonts/LiberationSans-Regular.ttf"))?;
    let bold = load(include_bytes!("fonts/LiberationSans-Bold.ttf"))?;
    let fill = |colour: rgb::Color| {
        Some(Fill {
            paint: colour.into(),
            ..Default::default()
        })
    };
    let mut document = Document::new();
    for (i, kind) in kinds.iter().enumerate() {
        let mut page = document.start_page_with(PageSettings::from_wh(595.0, 842.0).ok_or(FAILED)?);
        let mut surface = page.surface();
        let mut band = PathBuilder::new();
        band.push_rect(Rect::from_xywh(40.0, 40.0, 515.0, 165.0).ok_or(FAILED)?);
        surface.set_fill(fill(colour(cards.paper)));
        surface.draw_path(&band.finish().ok_or(FAILED)?);
        surface.set_fill(fill(rgb::Color::new(0x1d, 0x1d, 0x1f)));
        // Top of the next line; its baseline lies one letter size lower, so that large letters stay clear.
        let mut y = 54.0;
        let mut text = |y: &mut f32, value: &str, font: &(Font, FontRef), size: f32| {
            let width = 475.0;
            for line in (Type { own: None }).wrap(value, size, std::ptr::eq(font, &bold), width) {
                let line = printable(&line, &font.1);
                surface.draw_text(
                    Point::from_xy(60.0, *y + size),
                    font.0.clone(),
                    size,
                    &line,
                    false,
                    TextDirection::Auto,
                );
                *y += size * 1.3;
            }
            *y += 4.0;
        };
        text(&mut y, cards.organizer, &regular, 12.0);
        text(&mut y, cards.event, &bold, 24.0);
        text(&mut y, cards.when, &bold, 16.0);
        for line in cards.place.iter().filter(|l| !l.is_empty()) {
            text(&mut y, line, &regular, 14.0);
        }
        // What is this person's own stands below the band.
        y = y.max(220.0);
        text(&mut y, kind, &bold, 20.0);
        text(&mut y, cards.holder, &regular, 14.0);
        let count = format!("Karte {} von {}", i + 1, kinds.len());
        text(&mut y, &count, &regular, 12.0);
        let number = format!("Kartennummer {}", number(key, cards.order, i + 1));
        text(&mut y, &number, &bold, 16.0);
        surface.finish();
        page.finish();
    }
    document.finish().map_err(|error| {
        tracing::error!(?error, "ticket PDF");
        FAILED
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_card_has_its_own_number_that_needs_the_key() {
        let one = DataKey::parse(&"ab".repeat(32)).unwrap();
        let other = DataKey::parse(&"cd".repeat(32)).unwrap();
        assert!(number(&one, 7, 1).starts_with("7-1-"));
        assert_eq!(number(&one, 7, 1), number(&one, 7, 1));
        assert_ne!(number(&one, 7, 1)[4..], number(&one, 7, 2)[4..]);
        assert_ne!(number(&one, 7, 1), number(&other, 7, 1));
    }
}
