//! Single letters of a picture font, fitted to a box.

use crate::font::FontQuery;
use crate::model::*;
use crate::svg::Canvas;
use crate::text::{draw, Path};
use crate::warning::Missing;
use skrifa::outline::pen::ControlBoundsPen;
use skrifa::raw::TableProvider;
use skrifa::{FontRef, GlyphId, MetadataProvider};

/// How a letter fits its box.
#[derive(Clone, Copy)]
pub(crate) enum Fit {
    /// The font's line fills the height, and the ink of this one letter the width.
    Line,
    /// The font's size is the box, with the ink in the middle.
    Middle,
}

impl Canvas<'_> {
    /// `code` is the letter, with or without the 0xF000 that symbol fonts add. Another font's letter
    /// would be some other picture, so without the font it's left out, as `missing`.
    pub(crate) fn symbol(
        &mut self,
        (font, code): (&str, u32),
        fit: Fit,
        pen: Option<Pen>,
        r: Rect,
        missing: Missing,
    ) {
        let query = FontQuery {
            family: font.into(),
            bold: false,
            italic: false,
        };
        let found = self.faces.get(query, "").0;
        let found = found.filter(|m| m.family.eq_ignore_ascii_case(font));
        let mut d = Path::new(self.buffer());
        let drawn = found.and_then(|m| {
            let face = FontRef::from_index((*m.data).as_ref(), m.index).ok()?;
            let outline = face.outline_glyphs().get(letter(&face, code))?;
            let mut ink = ControlBoundsPen::new();
            draw(&outline, &mut ink);
            let ink = ink.bounding_box()?;
            let (left, right) = (f64::from(ink.x_min), f64::from(ink.x_max));
            let (bottom, top) = (f64::from(ink.y_min), f64::from(ink.y_max));
            let em = f64::from(face.head().ok()?.units_per_em());
            if right <= left || em <= 0.0 {
                return None;
            }
            match fit {
                Fit::Line => {
                    let os2 = face.os2().ok()?;
                    let above = f64::from(os2.us_win_ascent());
                    let line = above + f64::from(os2.us_win_descent());
                    if line <= 0.0 {
                        return None;
                    }
                    d.scale = (r.w / (right - left), r.h / line);
                    d.at = (r.x - left * d.scale.0, r.y + above * d.scale.1);
                }
                Fit::Middle => {
                    d.scale = (r.w / em, r.h / em);
                    let (x, y) = ((left + right) / 2.0, (bottom + top) / 2.0);
                    d.at = (
                        r.x + r.w / 2.0 - x * d.scale.0,
                        r.y + r.h / 2.0 + y * d.scale.1,
                    );
                }
            }
            draw(&outline, &mut d).then_some(())
        });
        if drawn.is_none() {
            return self.not_drawn(missing);
        }
        let ink = self.color(pen.map_or(Color::BLACK, |p| p.color));
        self.put(format_args!("<path fill=\"{ink}\" d=\"{}\"/>", d.d.text));
        if d.full {
            self.stop();
        }
    }
}

/// The letter for a code. Those between ASCII and Latin-1 are no letters to P-touch Editor, even in a
/// font that has them, so they come out as the font's empty box.
fn letter(face: &FontRef, code: u32) -> GlyphId {
    let find = |c| face.charmap().map(c);
    if (0x80..0xa0).contains(&code) {
        return GlyphId::NOTDEF;
    }
    let found = find(code).filter(|id| *id != GlyphId::NOTDEF);
    let symbol = || find(code.checked_add(0xf000)?);
    found.or_else(symbol).unwrap_or(GlyphId::NOTDEF)
}
