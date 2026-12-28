//! What isn't quite right about a drawing. Listed from most to least important: that's the order
//! they sort in, and the last go first when there are too many.
//!
//! These never hold the label's own text. The strings are font names and Brother's names for
//! things, cut short and stripped if a file puts anything odd there.

use crate::limits::MAX_NAME;
use std::fmt;

/// Something that isn't drawn, or not exactly. None of them holds the label's own text.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum Warning {
    /// Left out of the drawing.
    NotDrawn(Missing),
    /// Drawn, but not the way P-touch Editor would.
    Approximate(Approximation),
    /// No font at all, so its text is missing.
    FontMissing { wanted: String },
    /// Letters this font doesn't have. They show as its empty box, or not at all.
    LettersMissing { font: String },
    /// Letters this font doesn't have, taken from another. P-touch Editor does that too, but it can
    /// choose another font.
    LettersReplaced { font: String, used: String },
    /// Another font was used than the one the label asks for.
    FontReplaced { wanted: String, used: String },
    /// The font has no such face, so its nearest was used.
    StyleMissing {
        font: String,
        bold: bool,
        italic: bool,
    },
    /// There are more than these.
    More,
}

/// What isn't drawn at all.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum Missing {
    /// Everything after the point where the drawing got too large.
    Remainder,
    /// Brother's name for the kind, such as `CODE128`.
    Barcode(String),
    /// A barcode P-touch Editor can't draw either: the data doesn't suit it, or its bars are too
    /// narrow for the printer.
    InvalidBarcode(String),
    /// A QR code holding more than fits in one.
    OversizeQr,
    /// A picture of P-touch Editor's, which isn't installed or lacks it.
    Clipart,
    /// Text along a curve that isn't a circle or an ellipse.
    CurvedText,
    /// A date in a form that can't be read.
    Date,
    /// A border of P-touch Editor's, which isn't installed or lacks it.
    Frame,
    /// Not in the file, damaged, or a format this crate can't read.
    Picture,
    /// More picture than any real label holds.
    OversizePicture,
    /// A letter of a font of pictures, which isn't installed.
    Symbol,
    /// A table that makes no sense.
    Table,
    /// An object this crate has never heard of, by its XML name.
    Other(String),
}

/// What's drawn, but not exactly.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum Approximation {
    /// Drawn as flat grey. The fancier patterns come from P-touch Editor's files.
    DotPattern(u32),
    /// A dashed line, drawn solid.
    LineStyle,
    /// Arrowheads on a line with corners, left out.
    Arrowheads,
    /// Something mirrored, drawn the right way round.
    Mirrored,
    /// Part of a picture, drawn whole.
    TrimmedPicture,
    /// A picture made brighter or otherwise changed, drawn unchanged.
    AdjustedPicture,
    /// Text along an ellipse, or letters made narrower or wider to go along a curve. They can be
    /// a few dots off.
    CurvedText,
    /// Drawn plain. Brother's name for it.
    TextEffect(String),
}

impl Missing {
    pub(crate) fn from_element(name: &str) -> Self {
        match name {
            "arrangetext" => Missing::CurvedText,
            "clipart" => Missing::Clipart,
            "datetime" => Missing::Date,
            "frame" => Missing::Frame,
            "symbol" => Missing::Symbol,
            "table" => Missing::Table,
            other => Missing::Other(tidy(other)),
        }
    }
}

/// A name out of the file, made safe to show.
pub(crate) fn tidy(name: &str) -> String {
    let ok = |c: &char| c.is_alphanumeric() || " -_.,()&'+".contains(*c);
    name.chars().filter(ok).take(MAX_NAME / 2).collect()
}

impl fmt::Display for Warning {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Warning::NotDrawn(what) => write!(f, "not drawn: {what}"),
            Warning::Approximate(what) => write!(f, "approximate: {what}"),
            Warning::FontReplaced { wanted, used } => {
                write!(f, "font {wanted} not found, used {used}")
            }
            Warning::FontMissing { wanted } => {
                write!(f, "font {wanted} not found, text left out")
            }
            Warning::LettersMissing { font } => write!(f, "letters missing from font {font}"),
            Warning::LettersReplaced { font, used } => {
                write!(f, "letters missing from font {font}, used {used}")
            }
            Warning::StyleMissing { font, bold, italic } => {
                let style = match (bold, italic) {
                    (true, true) => "bold italic",
                    (true, false) => "bold",
                    _ => "italic",
                };
                write!(f, "font {font} has no {style}")
            }
            Warning::More => f.write_str("and more"),
        }
    }
}

impl fmt::Display for Missing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Missing::Barcode(kind) => return write!(f, "{kind} barcode"),
            Missing::InvalidBarcode(kind) => return write!(f, "invalid {kind} barcode"),
            Missing::OversizeQr => "QR code with too much data",
            Missing::Remainder => "the rest of an oversize label",
            Missing::Clipart => "clipart",
            Missing::CurvedText => "curved text",
            Missing::Date => "date",
            Missing::Frame => "frame",
            Missing::Picture => "unreadable picture",
            Missing::OversizePicture => "oversize picture",
            Missing::Symbol => "symbol",
            Missing::Table => "table",
            Missing::Other(name) => name,
        })
    }
}

impl fmt::Display for Approximation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Approximation::LineStyle => f.write_str("line style"),
            Approximation::Arrowheads => f.write_str("arrowheads"),
            Approximation::Mirrored => f.write_str("mirrored object"),
            Approximation::TrimmedPicture => f.write_str("trimmed picture"),
            Approximation::AdjustedPicture => f.write_str("picture effect"),
            Approximation::DotPattern(n) => write!(f, "dot pattern {n}"),
            Approximation::CurvedText => f.write_str("curved text"),
            Approximation::TextEffect(name) => write!(f, "{name} text"),
        }
    }
}
