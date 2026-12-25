//! Draws the pages of `layout` into a PDF.

use crate::layout::{BOLD, Item, Page, REGULAR};
use krilla::Document;
use krilla::color::rgb;
use krilla::geom::{PathBuilder, Point, Rect};
use krilla::num::NormalizedF32;
use krilla::page::PageSettings;
use krilla::paint::{Fill, Stroke, StrokeDash};
use krilla::text::{Font, TextDirection};

pub struct Fonts {
    regular: Font,
    bold: Font,
    own: Option<Font>,
}

impl Fonts {
    pub fn new(own: Option<&[u8]>) -> Option<Self> {
        let font = |data: &[u8]| Font::new(data.to_vec().into(), 0);
        Some(Fonts {
            regular: font(REGULAR)?,
            bold: font(BOLD)?,
            own: match own {
                Some(data) => Some(font(data)?),
                None => None,
            },
        })
    }
}

/// `#rrggbb`; anything else is black.
pub fn channels(color: &str) -> (u8, u8, u8) {
    let value = color
        .strip_prefix('#')
        .filter(|v| v.len() == 6)
        .and_then(|v| u32::from_str_radix(v, 16).ok())
        .unwrap_or_default();
    ((value >> 16) as u8, (value >> 8) as u8, value as u8)
}

fn fill(color: &str) -> Option<Fill> {
    let (r, g, b) = channels(color);
    Some(Fill {
        paint: rgb::Color::new(r, g, b).into(),
        opacity: NormalizedF32::ONE,
        ..Default::default()
    })
}

pub fn draw(document: &mut Document, pages: &[Page], fonts: &Fonts) -> Option<()> {
    for page in pages {
        let settings = PageSettings::from_wh(page.width, page.height)?;
        let mut started = document.start_page_with(settings);
        let mut surface = started.surface();
        for item in &page.items {
            match item {
                Item::Text {
                    x,
                    y,
                    size,
                    value,
                    font,
                    color,
                } => {
                    let font = match *font {
                        "own" => fonts.own.as_ref()?,
                        "bold" => &fonts.bold,
                        _ => &fonts.regular,
                    };
                    surface.set_stroke(None);
                    surface.set_fill(fill(color));
                    surface.draw_text(
                        Point::from_xy(*x, *y),
                        font.clone(),
                        *size,
                        value,
                        false,
                        TextDirection::Auto,
                    );
                }
                Item::Rect { x, y, w, h, color } => {
                    let mut path = PathBuilder::new();
                    path.push_rect(Rect::from_xywh(*x, *y, *w, *h)?);
                    surface.set_stroke(None);
                    surface.set_fill(fill(color));
                    surface.draw_path(&path.finish()?);
                }
                Item::Line { x1, y1, x2, y2 } => {
                    let mut path = PathBuilder::new();
                    path.move_to(*x1, *y1);
                    path.line_to(*x2, *y2);
                    surface.set_fill(None);
                    surface.set_stroke(Some(Stroke {
                        paint: rgb::Color::new(150, 150, 150).into(),
                        width: 0.6,
                        dash: Some(StrokeDash {
                            array: vec![3.0, 3.0],
                            offset: 0.0,
                        }),
                        ..Default::default()
                    }));
                    surface.draw_path(&path.finish()?);
                }
                Item::Code { x, y, size, rows } => {
                    let module = size / rows.len() as f32;
                    let mut path = PathBuilder::new();
                    for (row, cells) in rows.iter().enumerate() {
                        for (column, cell) in cells.chars().enumerate() {
                            if cell == '1' {
                                path.push_rect(Rect::from_xywh(
                                    x + column as f32 * module,
                                    y + row as f32 * module,
                                    module,
                                    module,
                                )?);
                            }
                        }
                    }
                    surface.set_stroke(None);
                    surface.set_fill(fill("#000000"));
                    surface.draw_path(&path.finish()?);
                }
            }
        }
        surface.finish();
        started.finish();
    }
    Some(())
}
