//! Pictures of emoji, out of fonts that have those instead of outlines.
//!
//! Skrifa reads them, too, but brings along another copy of its outlines, to measure letters that
//! have none here.

use crate::font::Emoji;
use harfrust::{ShaperData, UnicodeBuffer};
use skrifa::instance::{LocationRef, Size};
use skrifa::raw::tables::bitmap::{BitmapContent, BitmapDataFormat, BitmapMetrics};
use skrifa::raw::types::Tag;
use skrifa::raw::TableProvider;
use skrifa::{FontRef, GlyphId, MetadataProvider};

/// A PNG, and where it goes, in pixels: how far from the letter's origin to the right, and either
/// its upper edge or its lower one above the baseline.
struct Picture<'a> {
    png: &'a [u8],
    /// Pixels per font size.
    scale: f64,
    left: f64,
    edge: Edge,
}

enum Edge {
    Top(f64),
    Bottom(f64),
}

/// The picture with at least so many pixels per font size, or else the largest. `None` if the font
/// has no single one for all of `emoji`.
pub(crate) fn read(font: &[u8], index: u32, emoji: &str, pixels: f64) -> Option<Emoji> {
    let face = FontRef::from_index(font, index).ok()?;
    let mut buffer = UnicodeBuffer::new();
    buffer.push_str(emoji);
    buffer.guess_segment_properties();
    let data = ShaperData::new(&face);
    let shaped = data.shaper(&face).build().shape(buffer, &[]);
    // Characters that only change the one before leave empty glyphs behind.
    let glyphs = shaped.glyph_infos().iter().zip(shaped.glyph_positions());
    let mut pictures = glyphs.filter_map(|(info, at)| {
        let glyph = GlyphId::new(info.glyph_id);
        let picture = apple(&face, glyph, pixels).or_else(|| google(&face, glyph, pixels))?;
        Some((picture, f64::from(at.x_advance)))
    });
    let (Some((picture, advance)), None) = (pictures.next(), pictures.next()) else {
        return None;
    };

    let metrics = face.metrics(Size::unscaled(), LocationRef::default());
    let per_em = f64::from(metrics.units_per_em);
    let (width, height) = size(picture.png)?;
    let (width, height) = (width / picture.scale, height / picture.scale);
    let found = Emoji {
        png: picture.png.to_vec(),
        advance: advance / per_em,
        left: picture.left / picture.scale,
        top: match picture.edge {
            Edge::Top(v) => v / picture.scale,
            Edge::Bottom(v) => v / picture.scale + height,
        },
        width,
        height,
        ascent: f64::from(metrics.ascent) / per_em,
        descent: -f64::from(metrics.descent) / per_em,
    };
    let up = [found.top, height, found.ascent, found.descent];
    let along = [found.advance, found.left, width];
    let sane = up.iter().chain(&along).all(|v| v.abs() < 10.0);
    sane.then_some(found)
}

/// Better if it's the first that's large enough, or larger than one that isn't.
fn better(new: f64, old: Option<f64>, wanted: f64) -> bool {
    old.is_none_or(|old| (new >= wanted && new < old) || (old < wanted && new > old))
}

fn apple<'a>(face: &FontRef<'a>, glyph: GlyphId, pixels: f64) -> Option<Picture<'a>> {
    let mut best: Option<Picture> = None;
    for strike in face.sbix().ok()?.strikes().iter().flatten() {
        let scale = f64::from(strike.ppem());
        let Ok(Some(data)) = strike.glyph_data(glyph) else {
            continue;
        };
        let png = data.graphic_type() == Tag::new(b"png ");
        if png && scale > 0.0 && better(scale, best.as_ref().map(|b| b.scale), pixels) {
            best = Some(Picture {
                png: data.data(),
                scale,
                left: f64::from(data.origin_offset_x()),
                edge: Edge::Bottom(f64::from(data.origin_offset_y())),
            });
        }
    }
    best
}

fn google<'a>(face: &FontRef<'a>, glyph: GlyphId, pixels: f64) -> Option<Picture<'a>> {
    let (places, pictures) = (face.cblc().ok()?, face.cbdt().ok()?);
    let mut best: Option<Picture> = None;
    for strike in places.bitmap_sizes() {
        let scale = f64::from(strike.ppem_y());
        let place = strike.location(places.offset_data(), glyph);
        let Some(data) = place.ok().and_then(|p| pictures.data(&p).ok()) else {
            continue;
        };
        let BitmapContent::Data(BitmapDataFormat::Png, png) = data.content else {
            continue;
        };
        if scale > 0.0 && better(scale, best.as_ref().map(|b| b.scale), pixels) {
            let (left, top) = match data.metrics {
                BitmapMetrics::Small(m) => (m.bearing_x(), m.bearing_y()),
                BitmapMetrics::Big(m) => (m.hori_bearing_x(), m.hori_bearing_y()),
            };
            best = Some(Picture {
                png,
                scale,
                left: f64::from(left),
                edge: Edge::Top(f64::from(top)),
            });
        }
    }
    best
}

/// A PNG's width and height, which come right after its signature.
fn size(png: &[u8]) -> Option<(f64, f64)> {
    let number = |at: usize| Some(u32::from_be_bytes(png.get(at..at + 4)?.try_into().ok()?));
    Some((f64::from(number(16)?), f64::from(number(20)?)))
}
