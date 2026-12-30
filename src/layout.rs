//! Pages as a list of things to draw. The same list becomes the PDF (`render`) and the preview in the browser, so
//! both wrap and place text alike.

use serde::Serialize;
use skrifa::instance::{LocationRef, Size};
use skrifa::{FontRef, MetadataProvider};

pub const REGULAR: &[u8] = include_bytes!("fonts/LiberationSans-Regular.ttf");
pub const BOLD: &[u8] = include_bytes!("fonts/LiberationSans-Bold.ttf");

pub const INK: &str = "#000000";
pub const MUTED: &str = "#555555";

/// Points; the origin is the top left corner, `y` of a text is its baseline.
#[derive(Serialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Item {
    Text {
        x: f32,
        y: f32,
        size: f32,
        value: String,
        /// "own", "regular" or "bold".
        font: &'static str,
        color: String,
    },
    Rect {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        color: String,
    },
    /// A dashed line: where to fold or sign.
    Line { x1: f32, y1: f32, x2: f32, y2: f32 },
    /// A QR code of `size` points; one string of 0 and 1 per row.
    Code {
        x: f32,
        y: f32,
        size: f32,
        rows: Vec<String>,
    },
}

#[derive(Serialize)]
pub struct Page {
    pub width: f32,
    pub height: f32,
    pub items: Vec<Item>,
}

impl Page {
    pub fn new(width: f32, height: f32) -> Self {
        Page {
            width,
            height,
            items: Vec::new(),
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Align {
    Left,
    Center,
}

/// How text is set: the organizer's own font if there is one, else the built-in one.
pub struct Type<'a> {
    pub own: Option<&'a [u8]>,
}

pub fn covers(font: &[u8], text: &str) -> bool {
    FontRef::new(font).is_ok_and(|f| {
        text.chars()
            .all(|c| f.charmap().map(c).is_some_and(|g| g.to_u32() != 0))
    })
}

/// The text with only what the font can draw, because PDF/A allows no missing glyphs. Anything else becomes a box;
/// the XML inside an invoice keeps the original.
pub(crate) fn printable(text: &str, font: &FontRef) -> String {
    let glyphs = font.charmap();
    text.chars()
        // Only choose the look of the character before them.
        .filter(|c| !matches!(c, '\u{fe00}'..='\u{fe0f}'))
        .map(|c| match c {
            c if c.is_whitespace() => ' ',
            c if glyphs.map(c).is_some_and(|g| g.to_u32() != 0) => c,
            _ => '□',
        })
        .collect()
}

impl Type<'_> {
    /// The font a text is set in, and the text with what no font has replaced. A name the own font cannot write
    /// is set in the built-in one.
    fn choose(&self, text: &str, bold: bool) -> (&'static str, &[u8], String) {
        if let Some(own) = self.own
            && covers(own, text)
        {
            return ("own", own, text.to_string());
        }
        let (name, data) = if bold {
            ("bold", BOLD)
        } else {
            ("regular", REGULAR)
        };
        let text = match FontRef::new(data) {
            Ok(font) => printable(text, &font),
            Err(_) => text.to_string(),
        };
        (name, data, text)
    }

    pub fn width(&self, text: &str, size: f32, bold: bool) -> f32 {
        let (_, data, text) = self.choose(text, bold);
        let Ok(font) = FontRef::new(data) else {
            return 0.0;
        };
        let map = font.charmap();
        let metrics = font.glyph_metrics(Size::new(size), LocationRef::default());
        text.chars()
            .filter_map(|c| metrics.advance_width(map.map(c)?))
            .sum()
    }

    /// Lines no wider than `max`; line breaks of the text stay, and a word longer than a line is broken.
    pub fn wrap(&self, text: &str, size: f32, bold: bool, max: f32) -> Vec<String> {
        let mut lines = Vec::new();
        for paragraph in text.split('\n') {
            let mut line = String::new();
            for word in paragraph.split_whitespace() {
                let joined = if line.is_empty() {
                    word.to_string()
                } else {
                    format!("{line} {word}")
                };
                if self.width(&joined, size, bold) <= max {
                    line = joined;
                    continue;
                }
                if !line.is_empty() {
                    lines.push(std::mem::take(&mut line));
                }
                for c in word.chars() {
                    line.push(c);
                    if self.width(&line, size, bold) > max && line.chars().count() > 1 {
                        line.pop();
                        lines.push(std::mem::replace(&mut line, c.to_string()));
                    }
                }
            }
            lines.push(line);
        }
        lines
    }

    /// One line of text; `x` is its left edge or its middle.
    #[allow(clippy::too_many_arguments)]
    pub fn put(
        &self,
        page: &mut Page,
        x: f32,
        y: f32,
        text: &str,
        size: f32,
        bold: bool,
        color: &str,
        align: Align,
    ) {
        if text.is_empty() {
            return;
        }
        let x = match align {
            Align::Left => x,
            Align::Center => x - self.width(text, size, bold) / 2.0,
        };
        let (font, _, value) = self.choose(text, bold);
        page.items.push(Item::Text {
            x,
            y,
            size,
            value,
            font,
            color: color.to_string(),
        });
    }

    /// Wrapped text from `y` downwards; returns where the next line would go.
    #[allow(clippy::too_many_arguments)]
    pub fn block(
        &self,
        page: &mut Page,
        x: f32,
        mut y: f32,
        width: f32,
        text: &str,
        size: f32,
        bold: bool,
        color: &str,
        align: Align,
    ) -> f32 {
        if text.is_empty() {
            return y;
        }
        for line in self.wrap(text, size, bold, width) {
            self.put(page, x, y, &line, size, bold, color, align);
            y += size * 1.4;
        }
        y
    }
}

pub fn code(x: f32, y: f32, size: f32, data: &str) -> Option<Item> {
    let code = qrcode::QrCode::with_error_correction_level(data, qrcode::EcLevel::M).ok()?;
    let rows = code
        .to_colors()
        .chunks(code.width())
        .map(|row| {
            row.iter()
                .map(|c| if *c == qrcode::Color::Dark { '1' } else { '0' })
                .collect()
        })
        .collect();
    Some(Item::Code { x, y, size, rows })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_characters_become_a_box_and_the_rest_stays() {
        let font = FontRef::new(REGULAR).unwrap();
        for (text, printed) in [
            ("Sommerfest 🎉", "Sommerfest □"),
            ("Karte ❤️", "Karte □"),
            ("王小明", "□□□"),
            ("Robin\nBeispiel", "Robin Beispiel"),
            (
                "Łukasz Ñandú, Ελλάδα, Київ – 5 €",
                "Łukasz Ñandú, Ελλάδα, Київ – 5 €",
            ),
        ] {
            assert_eq!(printable(text, &font), printed);
        }
    }
}
