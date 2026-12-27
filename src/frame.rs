//! Borders. The fancy ones come from P-touch Editor's own files.

use crate::artwork::Drawing;
use crate::model::*;
use crate::svg::Canvas;
use crate::warning::Missing;
use image::{codecs::bmp::BmpDecoder, DynamicImage, ImageDecoder};
use std::fmt::Write as _;

/// One tile of a thin border: 8 dots at 180 dpi.
const TILE: f64 = 32.0;
/// The first of the simple borders that are bands of artwork.
const BANDS: usize = 12;

impl Frame {
    /// Whether it's from a file of outlines. Those can be turned.
    pub(crate) fn is_fancy(&self) -> bool {
        fancy(&self.category).is_some()
    }
}

impl Canvas<'_> {
    pub(crate) fn frame(&mut self, f: &Frame, pen: Option<Pen>, r: Rect) {
        let mut out = self.buffer();
        let ok = match f.category.as_str() {
            "SIMPLE" if f.style < BANDS => {
                simple(f.style).map(|dot| tiles(&dot, 8, TILE, r, &mut out))
            }
            "SIMPLE" | "THIN" | "THICK" => {
                // The fine bitmaps have twice as many dots, for finer printers.
                let (name, cell, tile, style) = match (f.category.as_str(), self.dpi > 250.0) {
                    ("THICK", false) => ("FrmThick.bmp", 16, 2.0 * TILE, f.style),
                    ("THICK", true) => ("FrmThic2.bmp", 32, 2.0 * TILE, f.style),
                    ("THIN", false) => ("FrmThin.bmp", 8, TILE, f.style),
                    ("THIN", true) => ("FrmThin2.bmp", 16, TILE, f.style),
                    // Above and below only. There's room for one more than there are.
                    (_, false) => ("FrmHorz16.bmp", 16, 2.0 * TILE, f.style.min(20) - BANDS),
                    (_, true) => ("FrmHorz32.bmp", 32, 2.0 * TILE, f.style.min(20) - BANDS),
                };
                self.faces
                    .artwork(name)
                    .and_then(|data| bitmap((*data).as_ref(), 3 * cell, style))
                    .map(|dot| tiles(&dot, cell, tile, r, &mut out))
            }
            _ => fancy(&f.category).and_then(|(name, hairline)| {
                let data = self.faces.artwork(name)?;
                let drawing = Drawing::read(
                    (*data).as_ref(),
                    u32::try_from(f.style).ok()?.checked_add(1)?,
                )?;
                let layer = drawing.layers.first()?;
                layer.write(&mut out, |p| drawing.fit(p, r, f.stretch_middle));
                Some(f.style < hairline)
            }),
        };
        let color = self.color(pen.map_or(Color::BLACK, |p| p.color));
        match ok {
            // Most fancy borders also have their outlines traced, one dot wide.
            Some(true) => self.put(format_args!(
                "<path fill=\"{color}\" fill-rule=\"evenodd\" stroke=\"{color}\" stroke-width=\"{}\" d=\"{}\"/>",
                720.0 / self.dpi,
                out.text
            )),
            Some(false) => self.put(format_args!(
                "<path fill=\"{color}\" fill-rule=\"evenodd\" d=\"{}\"/>",
                out.text
            )),
            None => self.not_drawn(Missing::Frame),
        }
        if out.is_cut_short() {
            self.stop();
        }
    }
}

/// The file a fancy border is in, and the first style without traced outlines.
fn fancy(category: &str) -> Option<(&'static str, usize)> {
    Some(match category {
        "SPECIAL" => ("Frame45.rom", 33),
        "SPECIAL2" => ("Frame50.rom", 30),
        "SPECIAL3" => ("Frame53.rom", 30),
        "SPECIAL4" => ("FrameEmb.rom", 32),
        _ => return None,
    })
}

/// Whether there's ink at a dot: of a border's three by three tiles, or of a pattern.
pub(crate) type Dots = Box<dyn Fn(usize, usize) -> bool>;

/// The simple borders, in dots of 180 dpi, eight to a tile.
fn simple(style: usize) -> Option<Dots> {
    // From the nearest edge, or the corner's own coordinates near one.
    let edge = |x: usize, y: usize| x.min(y).min(23 - x).min(23 - y);
    let ring = move |x, y, from: usize, to: usize| (from..to).contains(&edge(x, y));
    Some(match style {
        0..=2 => Box::new(move |x, y| ring(x, y, 0, [2, 4, 7][style])),
        3..=5 => Box::new(move |x, y| {
            let width = [2.0, 4.0, 7.0][style - 3];
            // How far a dot's middle is from the middle of the corner's curve.
            let off = |v: usize| (8.0 - (v.min(23 - v) as f64 + 0.5)).max(0.0);
            let from = off(x).hypot(off(y));
            from <= 8.0 && from > 8.0 - width
        }),
        6 => Box::new(move |x, y| ring(x, y, 0, 2) || ring(x, y, 4, 6)),
        7 => Box::new(move |x, y| ring(x, y, 0, 3) || ring(x, y, 5, 8)),
        8 => Box::new(move |x, y| ring(x, y, 0, 4) || ring(x, y, 6, 8)),
        // Two on and two off, all the way around.
        9 => Box::new(|x, y| {
            let along = |a: usize, b: usize| (b < 2 && a % 4 < 2) || (b > 21 && a % 4 > 1);
            along(x, y) || along(y, x)
        }),
        10 | 11 => Box::new(move |x, y| {
            let width = style - 6;
            // Along an edge: which dots of its first tile, and of the ones between.
            let along = |v: usize| match (style, v.min(23 - v)) {
                (10, near @ 0..=7) => !(4..6).contains(&near),
                (10, _) => !(3..5).contains(&(v % 8)),
                (_, near @ 0..=7) => near < 7,
                _ => (1..7).contains(&(v % 8)),
            };
            let level = |a: usize, b: usize| b.min(23 - b) < width && along(a);
            level(x, y) || level(y, x)
        }),
        _ => return None,
    })
}

/// One square out of a bitmap that holds them side by side. Past the last one, it's the last.
pub(crate) fn bitmap(data: &[u8], size: usize, style: usize) -> Option<Dots> {
    let picture = BmpDecoder::new(std::io::Cursor::new(data)).ok()?;
    let (width, height) = picture.dimensions();
    if width.max(height) > 4096 {
        return None;
    }
    let picture = DynamicImage::from_decoder(picture).ok()?.into_luma8();
    let (across, down) = (
        picture.width() as usize / size,
        picture.height() as usize / size,
    );
    let style = style.min((across * down).checked_sub(1)?);
    let (left, top) = (style % across * size, style / across * size);
    Some(Box::new(move |x, y| {
        picture.get_pixel((left + x) as u32, (top + y) as u32).0[0] < 128
    }))
}

/// Draws a border of tiles, each `cell` dots and `tile` units wide: as many as fit, in the middle
/// of the box. Always `false`, for no outlines.
fn tiles(
    dot: &dyn Fn(usize, usize) -> bool,
    cell: usize,
    tile: f64,
    r: Rect,
    out: &mut crate::svg::Limited,
) -> bool {
    let (across, down) = ((r.w / tile).floor(), (r.h / tile).floor());
    let (left, top) = (
        r.x + (r.w - across * tile) / 2.0,
        r.y + (r.h - down * tile) / 2.0,
    );
    let (across, down) = (across.max(0.0) as usize, down.max(0.0) as usize);
    let size = tile / cell as f64;
    let part = |i: usize, n: usize| match i {
        0 => 0,
        _ if i + 1 == n => 2,
        _ => 1,
    };
    for y in 0..down * cell {
        let row = part(y / cell, down) * cell + y % cell;
        // Between the top and bottom rows of tiles only the first and last tile have anything.
        let middle = part(y / cell, down) == 1;
        let ink = |x: usize| {
            let column = part(x / cell, across);
            !(middle && column == 1) && dot(column * cell + x % cell, row)
        };
        let mut x = 0;
        while x < across * cell {
            if middle && x == cell {
                x = (across.max(2) - 1) * cell;
            }
            let start = x;
            while x < across * cell && ink(x) {
                x += 1;
            }
            if x > start {
                let (at, w) = (left + start as f64 * size, (x - start) as f64 * size);
                let y = top + y as f64 * size;
                if write!(out, "M{at} {y}h{w}v{size}h-{w}z").is_err() {
                    return false;
                }
            } else {
                x += 1;
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiles_fill_the_box_from_the_middle() {
        let drawn = |style, w, h| {
            let r = Rect {
                x: 0.0,
                y: 0.0,
                w,
                h,
            };
            let mut out = crate::svg::Limited::new(1 << 20);
            tiles(&simple(style).unwrap(), 8, TILE, r, &mut out);
            out.text
        };
        // Three tiles and a half across, two down: half a tile is left at the sides.
        let two_dots = drawn(0, 112.0, 64.0);
        assert!(two_dots.starts_with("M8 0h96v4h-96zM8 4h96v4h-96zM8 8h8v4h-8zM96 8h8v4h-8z"));
        assert!(two_dots.ends_with("M8 60h96v4h-96z"));
        // Too small for any tile.
        assert_eq!(drawn(0, 20.0, 64.0), "");
        assert!(simple(12).is_none());
    }
}
