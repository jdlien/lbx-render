//! Pictures: in their own colours on the screen, and in greys on paper.

use crate::model::{Picture, Rect};
use crate::svg::Canvas;
use crate::warning::{Approximation, Missing, Warning};
use base64::Engine;
use image::codecs::jpeg::JpegDecoder;
use image::codecs::{bmp::BmpDecoder, png::PngDecoder, png::PngEncoder};
use image::{DynamicImage, ImageDecoder, ImageFormat, RgbaImage};
use std::io::Cursor;

impl Canvas<'_> {
    /// Draws a picture to fill `area`.
    pub(crate) fn picture(&mut self, p: &Picture, area: Rect) {
        let Some(data) = &p.data else {
            return self.not_drawn(Missing::Picture);
        };
        self.embed(data, p, area, false);
    }

    /// The picture of an emoji.
    pub(crate) fn emoji(&mut self, png: &[u8], area: Rect) {
        let plain = Picture {
            data: None,
            area,
            mono: false,
            transparent: None,
            trimmed: false,
            adjusted: false,
        };
        self.embed(png, &plain, area, true);
    }

    fn embed(&mut self, data: &[u8], p: &Picture, area: Rect, emoji: bool) {
        // Read the size first. A tiny file can claim a gigantic picture, and a label can use the
        // same picture thousands of times.
        let Some((w, h)) = decoder(data).map(|d| d.dimensions()) else {
            return self.not_drawn(Missing::Picture);
        };
        match self.pixels.checked_sub(u64::from(w) * u64::from(h)) {
            Some(left) => self.pixels = left,
            None => return self.not_drawn(Missing::OversizePicture),
        }
        let Some(mut image) = decode(data) else {
            return self.not_drawn(Missing::Picture);
        };
        for (yes, what) in [
            (p.trimmed, Approximation::TrimmedPicture),
            (p.adjusted, Approximation::AdjustedPicture),
        ] {
            if yes {
                self.warn(Warning::Approximate(what));
            }
        }
        let grey = p.mono || self.grey;
        let (mut plain, mut solid) = (true, true);
        for pixel in image.pixels_mut() {
            let [r, g, b, a] = pixel.0;
            if p.transparent.is_some_and(|c| (c.0, c.1, c.2) == (r, g, b)) {
                pixel.0[3] = 0;
            } else if grey {
                // The 30/59/11 mix every label names.
                let y = (u32::from(r) * 30 + u32::from(g) * 59 + u32::from(b) * 11) / 100;
                pixel.0 = [y as u8, y as u8, y as u8, a];
            }
            plain &= pixel.0[0] == pixel.0[1] && pixel.0[1] == pixel.0[2];
            solid &= pixel.0[3] == 255;
        }
        // The smallest PNG that holds it all.
        let image = DynamicImage::from(image);
        let image = match (plain, solid) {
            (true, true) => image.into_luma8().into(),
            (true, false) => image.into_luma_alpha8().into(),
            (false, true) => image.into_rgb8().into(),
            (false, false) => image,
        };
        let mut png = vec![];
        if image.write_with_encoder(PngEncoder::new(&mut png)).is_err() {
            return self.not_drawn(Missing::Picture);
        }
        let png = base64::engine::general_purpose::STANDARD.encode(png);
        let left = if emoji {
            &mut self.emoji_bytes
        } else {
            &mut self.picture_bytes
        };
        match left.checked_sub(png.len()) {
            Some(rest) => *left = rest,
            None => return self.not_drawn(Missing::OversizePicture),
        }
        let Rect { x, y, w, h } = area;
        self.put_picture(png.len(), format_args!(
            "<image x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\" preserveAspectRatio=\"none\" xlink:href=\"data:image/png;base64,{png}\"/>"
        ));
    }
}

/// Only the formats labels have. `ImageReader` would bring in every one that's turned on anywhere
/// in the program, and each is compiled again for our reader.
fn decoder(data: &[u8]) -> Option<Box<dyn ImageDecoder + '_>> {
    #[cfg(feature = "tiff")]
    use image::codecs::tiff::TiffDecoder;
    let file = Cursor::new(data);
    let mut decoder: Box<dyn ImageDecoder + '_> = match image::guess_format(data).ok()? {
        ImageFormat::Bmp => Box::new(BmpDecoder::new(file).ok()?),
        ImageFormat::Png => Box::new(PngDecoder::new(file).ok()?),
        ImageFormat::Jpeg => Box::new(JpegDecoder::new(file).ok()?),
        #[cfg(feature = "tiff")]
        ImageFormat::Tiff => Box::new(TiffDecoder::new(file).ok()?),
        _ => return None,
    };
    decoder.set_limits(image::Limits::default()).ok()?;
    Some(decoder)
}

fn decode(data: &[u8]) -> Option<RgbaImage> {
    let any = || DynamicImage::from_decoder(decoder(data)?).ok();
    bmp_with_alpha(data).or_else(|| any().map(DynamicImage::into_rgba8))
}

/// 32-bit BMPs carry real alpha, which the `image` crate drops for plain (`BI_RGB`) files.
/// All-zero alpha means the writer left it unset, and the picture is opaque.
fn bmp_with_alpha(b: &[u8]) -> Option<RgbaImage> {
    let int = |at: usize| {
        b.get(at..at + 4)
            .map(|v| i32::from_le_bytes([v[0], v[1], v[2], v[3]]))
    };
    if b.get(..2)? != b"BM" || int(28)? & 0xffff != 32 || int(30)? != 0 {
        return None;
    }
    let (start, width, height) = (
        usize::try_from(int(10)?).ok()?,
        u32::try_from(int(18)?).ok()?,
        int(22)?,
    );
    let rows = height.unsigned_abs();
    let size = usize::try_from(u64::from(width) * u64::from(rows) * 4).ok()?;
    let pixels = b.get(start..start.checked_add(size)?)?;
    if pixels.is_empty() || pixels.iter().skip(3).step_by(4).all(|a| *a == 0) {
        return None;
    }
    Some(RgbaImage::from_fn(width, rows, |x, y| {
        // Rows run bottom up unless the height is negative.
        let row = if height > 0 { rows - 1 - y } else { y };
        let at = (row as usize * width as usize + x as usize) * 4;
        image::Rgba([pixels[at + 2], pixels[at + 1], pixels[at], pixels[at + 3]])
    }))
}
