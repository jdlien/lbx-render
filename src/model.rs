//! A label as data. Coordinates are in units of 1/10 pt from the top left of the paper as it's
//! read (already turned for landscape). Objects in groups use the same absolute coordinates.

use std::sync::Arc;

/// A box, from its top left corner.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// A whole label, as read from an `.lbx` file.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Label {
    pub paper: Paper,
    pub background: Option<Background>,
    /// Back to front.
    pub objects: Vec<Object>,
}

/// The tape or paper a label is on.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Paper {
    pub width: f64,
    pub height: f64,
    /// The part the printer can reach: the paper minus its margins.
    pub printable: Rect,
    /// Read along the tape, so its length is `width`. If not, it's `height`.
    pub landscape: bool,
    /// The label ends where its contents do. The length here is what the file has, which is often a
    /// whole metre: [`Drawing`](crate::Drawing) has the real one.
    pub auto_length: bool,
    pub color: Color,
    /// What the printer leaves on it.
    pub ink: Color,
    /// Shown in the paper's and ink's colours. If not, in the objects' own, on white.
    pub monochrome: bool,
    /// Such as "Brother PT-P710BT".
    pub printer: Option<String>,
}

/// What lies behind all objects.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Background {
    /// As the file has it. P-touch Editor fills the whole printable area instead.
    pub area: Rect,
    pub fill: Fill,
}

/// One thing on a label, and where it is.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Object {
    pub frame: Rect,
    /// Degrees clockwise. P-touch Editor only turns things by quarters, and `frame` is where they
    /// end up.
    pub angle: f64,
    /// `None` when the outline isn't drawn.
    pub pen: Option<Pen>,
    pub fill: Fill,
    /// `NOTCOPYPEN`: ink and paper are swapped.
    pub inverted: bool,
    /// Drawn the right way round, with a warning.
    pub flipped: bool,
    pub kind: Kind,
}

/// What an object is.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Kind {
    /// Words, in one or more styles.
    Text(Text),
    /// Words along a circle or an ellipse.
    Curved(CurvedText),
    /// A bitmap picture.
    Picture(Picture),
    /// With round corners if `rx` and `ry` say so.
    Rectangle { rx: f64, ry: f64 },
    /// As large as its frame.
    Ellipse,
    /// A line, or a polygon if it's closed.
    Line {
        points: Vec<(f64, f64)>,
        closed: bool,
        square_ends: bool,
        /// Heads at the start and the end, from 1 to 3 by size. 0 for none.
        arrows: (u8, u8),
    },
    /// Any kind of barcode, QR codes and other square ones included.
    Barcode(Barcode),
    /// A decorative border.
    Frame(Frame),
    /// One of P-touch Editor's pictures.
    Clipart(Clipart),
    /// A face or figure put together from parts.
    Character(Character),
    /// A grid of cells.
    Table(Table),
    /// A date or a time.
    Date(Date),
    /// A letter of a font of pictures, stretched to fill its frame.
    Symbol { font: String, code: u32 },
    /// Objects that belong together. They have places of their own on the label.
    Group(Vec<Object>),
    /// A line with more corners than can be drawn in reasonable time.
    Oversize,
    /// Something this crate can't draw yet, by name.
    Other(String),
}

/// One of P-touch Editor's own pictures. Its colour is the pen's.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Clipart {
    /// Brother's number for the set it's from.
    pub category: u32,
    /// Its number in the set, from 1. For one from a font, the letter.
    pub number: u32,
    /// The font it's from, if that's where.
    pub font: Option<String>,
}

/// A date or a time.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Date {
    /// How it looks. The words come from the rest.
    pub text: Text,
    pub is_time: bool,
    /// Brother's number for how it's written.
    pub format: u32,
    pub saved: crate::DateTime,
    /// Shows when it's printed, not when it was saved.
    pub at_printing: bool,
    /// How much later than that, or 0.
    pub add: i32,
    pub unit: Unit,
}

/// What a date is moved by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Unit {
    /// Minutes.
    Minutes,
    /// Hours.
    Hours,
    /// Days.
    Days,
    /// Weeks.
    Weeks,
    /// Months of the calendar.
    Months,
    /// Years of the calendar.
    Years,
}

/// A grid. The text in it is stored as objects of its own.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Table {
    /// Where the lines are, from left to right and top to bottom. Stretched to fit the frame.
    pub columns: Vec<f64>,
    pub rows: Vec<f64>,
    pub cells: Vec<Cell>,
    /// Room for the lines, kept even if they aren't drawn.
    pub line: f64,
}

/// One cell of a table.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct Cell {
    /// From 0.
    pub column: usize,
    pub row: usize,
    /// How many columns and rows it takes up.
    pub across: usize,
    pub down: usize,
    pub fill: Fill,
}

/// A face or a figure put together from P-touch Editor's own parts. Its colour is the pen's.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Character {
    /// Brother's name for the kind, such as `HEADBODY`.
    pub category: String,
    /// The number of each part, from 1. 0 for none.
    pub parts: [u32; 2],
}

/// A border. Its colour is the pen's.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Frame {
    /// Brother's name for the set it's from, such as `SIMPLE` or `SPECIAL`.
    pub category: String,
    /// Its number in the set, from 0.
    pub style: usize,
    /// In a long box, stretch only the middle.
    pub stretch_middle: bool,
}

/// Red, green and blue.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Color(pub u8, pub u8, pub u8);

impl Color {
    /// Black.
    pub const BLACK: Color = Color(0, 0, 0);
    /// White.
    pub const WHITE: Color = Color(255, 255, 255);
}

/// How a line or an outline is drawn.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct Pen {
    pub width: f64,
    pub color: Color,
    pub dash: Dash,
    /// Inside the edge of a shape's box, not on it.
    pub inside: bool,
}

/// What a line is made of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Dash {
    /// One piece.
    Solid,
    /// Dashes.
    Dash,
    /// Dots.
    Dot,
    /// A dash and a dot by turns.
    DashDot,
    /// A dash and two dots by turns.
    DashDotDot,
    /// Drawn solid, with a warning.
    Other,
}

/// What's inside a shape.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub enum Fill {
    /// Nothing: what's behind shows.
    None,
    /// Opaque paper: hides what's behind it.
    Paper,
    /// One colour.
    Solid(Color),
    /// Brother's dot patterns, by number (2 and up).
    Pattern(u32, Color),
}

/// Words in a box.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Text {
    /// Runs of one style each. Lines are separated by `\n`.
    pub runs: Vec<(TextStyle, String)>,
    pub horizontal: Horizontal,
    pub vertical: Vertical,
    /// The box keeps its size, and cuts off what doesn't fit.
    pub fixed: bool,
    /// Shrinks to stay in a fixed box.
    pub shrink: bool,
    /// The size the largest letters have before it shrinks, whatever the runs say. Those can be
    /// what was left after shrinking before. 0 to go by the runs.
    pub full_size: f64,
    /// Shrinks or grows to fill a fixed box, both ways, if it may shrink at all.
    pub stretch: bool,
    pub wrap: bool,
    /// Upright letters stacked down the label.
    pub stacked: bool,
    /// Added to the line height, in percent.
    pub line_space: f64,
    /// Added after each letter, in percent of the font's average width.
    pub char_space: f64,
}

/// How a run of letters looks.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct TextStyle {
    pub family: String,
    pub bold: bool,
    pub italic: bool,
    /// In units: 12 pt is 120.
    pub size: f64,
    pub color: Color,
    pub underline: bool,
    pub strikeout: bool,
    pub effect: Effect,
}

/// Words along a circle or an ellipse.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct CurvedText {
    pub text: String,
    pub style: TextStyle,
    /// The box of the inner ellipse. Letters stand on it if `vertical` is the bottom.
    pub guide: Rect,
    /// The box of the outer one, which they reach if it's the top.
    pub outer: Rect,
    /// Where the text may start and end: degrees clockwise from the top.
    pub from: f64,
    pub to: f64,
    pub horizontal: Horizontal,
    pub vertical: Vertical,
    pub direction: Direction,
    /// The last letter comes first.
    pub reversed: bool,
    /// Added between letters, in percent of the font's average width.
    pub char_space: f64,
    /// The width of letters, in percent.
    pub char_width: f64,
    /// Further out, in percent of the letters' size.
    pub offset: f64,
}

/// Which way letters on a curve point.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Direction {
    /// Away from the middle.
    Outward,
    /// Towards it.
    Inward,
    /// Straight up, wherever they are.
    Upright,
    /// To the right, wherever they are.
    Sideways,
}

/// What's drawn around letters.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Effect {
    /// Nothing.
    None,
    /// Only the outline of each letter.
    Outline,
    /// An outline with a shadow to the right and below.
    Shadow,
    /// A line all around each letter, with a gap in between.
    Surround,
    /// Drawn plain, with a warning.
    Other(String),
}

/// Where lines go across a box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Horizontal {
    /// Against the left side.
    Left,
    /// In the middle.
    Center,
    /// Against the right side.
    Right,
    /// From side to side, by wider spaces.
    Justify,
    /// Every line stretched to the same length.
    EqualLength,
}

/// Where lines go up and down a box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Vertical {
    /// Against the top.
    Top,
    /// In the middle.
    Center,
    /// Against the bottom.
    Bottom,
}

/// A bitmap picture and how to show it.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Picture {
    /// The BMP, PNG, JPEG or TIFF as stored. `None` if the archive lacks it.
    pub data: Option<Arc<[u8]>>,
    /// Where it's drawn, whatever the object's frame says.
    pub area: Rect,
    /// Greys instead of its own colours.
    pub mono: bool,
    /// This colour shows what's behind the picture.
    pub transparent: Option<Color>,
    /// Shows only part of the picture. Drawn whole, with a warning.
    pub trimmed: bool,
    /// Brighter, darker or otherwise changed. Drawn unchanged, with a warning.
    pub adjusted: bool,
}

/// A barcode and all its settings. Which of them count depends on `protocol`.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Barcode {
    /// Brother's name for it, such as `QRCODE` or `CODE128`.
    pub protocol: String,
    pub data: String,
    /// Where the code goes if its box has another size: from 0, left or top, to 1, right or bottom.
    pub anchor: (f64, f64),
    /// Keep the sides clear, for linear codes. The square ones and PDF417 always do.
    pub margin: bool,
    /// The narrowest bar, for linear codes.
    pub bar_width: f64,
    /// A wide bar, in narrow ones.
    pub wide: f64,
    /// Digits below the bars.
    pub human_readable: bool,
    pub text_align: Horizontal,
    /// Add a check digit where the kind of code leaves that open.
    pub check_digit: bool,
    /// How long the data has to be, if that's fixed.
    pub length: Option<usize>,
    /// Fill short data up with zeros.
    pub zero_fill: bool,
    /// No long guard bars between the digits.
    pub same_length: bool,
    /// A frame around ITF codes.
    pub bearer_bars: bool,
    /// The letter at both ends of a Codabar code.
    pub start_stop: char,
    /// Leave parentheses out of a GS1 code, though not out of the digits below.
    pub remove_parentheses: bool,
    /// One module, for QR and DataMatrix codes.
    pub cell: f64,
    pub qr_level: QrLevel,
    /// The smallest version to use.
    pub qr_version: Option<u8>,
    pub qr_model: u8,
    /// One module of a PDF417 code, and how many of those a row is high.
    pub pdf_module: f64,
    pub pdf_aspect: u32,
    /// If they're fixed.
    pub pdf_rows: Option<usize>,
    pub pdf_cols: Option<usize>,
    /// Error correction from 0 to 8, if it's fixed.
    pub pdf_level: Option<u32>,
    pub pdf_model: PdfModel,
    /// The smallest rectangle, not the smallest square.
    pub dm_rectangle: bool,
    /// Says it holds GS1 data.
    pub dm_fnc1: bool,
    /// Stands for the header and trailer of format 05 or 06, if it's one of those.
    pub dm_macro: Option<u8>,
}

/// The kinds of PDF417.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum PdfModel {
    /// The usual one.
    Standard,
    /// Without the marks at the right end.
    Truncated,
    /// Another code altogether. Not drawn.
    Micro,
    /// Shared between several codes side by side. Not drawn.
    Joined,
}

/// How much of a QR code can be damaged and still be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum QrLevel {
    /// 7%.
    L,
    /// 15%.
    M,
    /// 25%.
    Q,
    /// 30%.
    H,
}
