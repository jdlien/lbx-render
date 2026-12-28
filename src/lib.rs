//! Draws Brother P-touch `.lbx` labels as SVG, laid out the way P-touch Editor does it.
//!
//! ```no_run
//! # #[cfg(feature = "system-fonts")] {
//! let bytes = std::fs::read("label.lbx").unwrap();
//! let label = lbx_render::Label::parse(&bytes).unwrap();
//! let drawing = label.to_svg(lbx_render::SystemFonts::shared(), lbx_render::Mode::Screen);
//! for w in &drawing.warnings { eprintln!("{w}"); }
//! std::fs::write("label.svg", drawing.svg).unwrap();
//! # }
//! ```
//!
//! Text comes out as outlines, so the SVG needs no fonts. Whatever isn't drawn, or is drawn in
//! a substitute font, is listed in [`Drawing::warnings`].
//!
//! All coordinates are in *units* of 1/10 pt.
#![forbid(unsafe_code)]

mod archive;
mod artwork;
mod barcode;
mod clipart;
mod curve;
mod datamatrix;
mod date;
#[cfg(feature = "system-fonts")]
mod emoji;
mod font;
mod frame;
mod guard;
mod length;
mod limits;
mod linear;
mod model;
mod parse;
mod pdf417;
mod pdf417_patterns;
mod picture;
mod postal;
mod printer;
mod qr;
#[cfg(feature = "system-fonts")]
mod resource;
mod script;
mod shape;
mod svg;
mod symbol;
mod table;
mod text;
mod warning;
mod words;

pub use archive::Error;
pub use date::DateTime;
#[cfg(feature = "nimbus")]
pub use font::nimbus_sans;
#[cfg(feature = "system-fonts")]
pub use font::SystemFonts;
pub use font::{brother_line_metrics, Emoji, FontMatch, FontQuery, FontSource, LineMetrics};
pub use model::*;
pub use svg::{Drawing, Mode};
pub use warning::{Approximation, Missing, Warning};
pub use words::{Source, Words};
