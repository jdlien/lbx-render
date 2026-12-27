//! Pictures that come with P-touch Editor.

use crate::artwork::{clipart_file, Drawing};
use crate::model::*;
use crate::svg::Canvas;
use crate::symbol::Fit;
use crate::warning::Missing;

/// The square pictures are drawn in. They fill the middle of it.
const SIDE: f64 = 1000.0;
/// How far up it the parts of a character stand.
const BASELINE: f64 = 120.0;

impl Canvas<'_> {
    pub(crate) fn clipart(&mut self, c: &Clipart, pen: Option<Pen>, r: Rect) {
        if let Some(font) = &c.font {
            let missing = Missing::Clipart;
            return self.symbol((font, c.number), Fit::Middle, pen, r, missing);
        }
        let drawing = clipart_file(c.category)
            .and_then(|name| self.faces.artwork(name))
            .and_then(|data| Drawing::read((*data).as_ref(), c.number));
        let Some(drawing) = drawing else {
            return self.not_drawn(Missing::Clipart);
        };
        let (left, bottom) = ((SIDE - drawing.width) / 2.0, (SIDE - drawing.height) / 2.0);
        let ink = self.color(pen.map_or(Color::BLACK, |p| p.color));
        let line = 720.0 / self.dpi;
        let bold = has_bold_lines(c.category, c.number);
        for (i, layer) in drawing.layers.iter().enumerate() {
            // White covers what's below.
            let color = if layer.white { self.paper() } else { ink };
            // Outlines are traced one dot wide, in a few pictures with ink around white areas too.
            let edge = if bold && i > 0 { ink } else { color };
            let mut out = self.buffer();
            layer.write(&mut out, |[x, y]| {
                [
                    r.x + (left + x) / SIDE * r.w,
                    r.y + r.h - (bottom + y) / SIDE * r.h,
                ]
            });
            self.put(format_args!(
                "<path fill=\"{color}\" stroke=\"{edge}\" stroke-width=\"{line}\" d=\"{}\"/>",
                out.text
            ));
            if out.is_cut_short() {
                return self.stop();
            }
        }
    }
}

impl Canvas<'_> {
    pub(crate) fn character(&mut self, c: &Character, pen: Option<Pen>, r: Rect) {
        // For each part, the numbers its drawings have in the file.
        let (file, sets) = match c.category.as_str() {
            "HEADBODY" => ("mkpict02.rom", [601..=652u32, 701..=778]),
            "FACECHILD" => ("mkpict01.rom", [251..=286, 101..=233]),
            _ => return self.not_drawn(Missing::Clipart),
        };
        let Some(data) = self.faces.artwork(file) else {
            return self.not_drawn(Missing::Clipart);
        };
        let ink = self.color(pen.map_or(Color::BLACK, |p| p.color));
        for (part, numbers) in c.parts.into_iter().zip(sets) {
            if part == 0 {
                continue;
            }
            // Past the last one, it's the last.
            let number = (numbers.start() - 1)
                .saturating_add(part)
                .min(*numbers.end());
            let Some(drawing) = Drawing::read((*data).as_ref(), number) else {
                self.not_drawn(Missing::Clipart);
                continue;
            };
            let [left, bottom] = drawing.origin;
            for layer in &drawing.layers {
                let color = if layer.white { self.paper() } else { ink };
                let mut out = self.buffer();
                layer.write(&mut out, |[x, y]| {
                    [
                        r.x + (left + x) / SIDE * r.w,
                        r.y + r.h - (BASELINE + bottom + y) / SIDE * r.h,
                    ]
                });
                self.put(format_args!("<path fill=\"{color}\" d=\"{}\"/>", out.text));
                if out.is_cut_short() {
                    return self.stop();
                }
            }
        }
    }
}

/// Pictures whose black lines P-touch Editor makes bolder, by tracing the white areas in ink. There's
/// no telling from the files, so this is what it did with each of them.
fn has_bold_lines(category: u32, number: u32) -> bool {
    match category {
        206 | 219 | 221 => number <= if category == 206 { 4 } else { 5 },
        211 => number <= 17,
        213 => matches!(number, 3 | 5),
        216 => matches!(number, 1..=20 | 22 | 63 | 64),
        217 => matches!(number, 1 | 2 | 16 | 17),
        218 => matches!(number, 1..=4 | 6..=16 | 18 | 19 | 58..=63),
        220 => matches!(number, 1..=5 | 7 | 8 | 19..=25),
        222 => matches!(number, 1..=5 | 16..=31),
        223 => matches!(number, 1..=3 | 7 | 8),
        224 | 226 => true,
        225 => matches!(
            number,
            85 | 88 | 92 | 106 | 107 | 112 | 115 | 122 | 136 | 145
        ),
        _ => false,
    }
}
