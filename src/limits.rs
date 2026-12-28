//! Labels are untrusted input. Past these, a file is refused or an object skipped.

/// One file inside the archive, unpacked.
pub const MAX_ENTRY_BYTES: u64 = 64 << 20;
/// Everything unpacked from one archive.
pub const MAX_TOTAL_BYTES: u64 = 192 << 20;
pub const MAX_ENTRIES: usize = 1024;
pub const MAX_XML_NODES: u32 = 500_000;
pub const MAX_OBJECTS: usize = 10_000;
pub const MAX_GROUP_DEPTH: usize = 16;
/// Bytes of text across the whole label.
pub const MAX_TEXT: usize = 50_000;
/// All the pictures on one label together, counting repeats.
pub const MAX_LABEL_PIXELS: u64 = 64_000_000;
/// Corners of one line or polygon. Drawing time grows faster than their number.
pub const MAX_POINTS: usize = 1_000;
/// Corners of all the lines on a label.
pub const MAX_LABEL_POINTS: usize = 10_000;
/// Clipped texts and patterned shapes on a label. Each costs a renderer a layer or a tile.
pub const MAX_LAYERS: usize = 1_000;
/// Lines and curves in one piece of P-touch Editor's artwork, and ranges of numbers in one file.
pub const MAX_DRAWING_PARTS: usize = 50_000;
pub const MAX_RANGES: usize = 100;
/// Lines of a table, each way.
pub const MAX_TABLE_LINES: usize = 200;
/// Different emoji on a label.
pub const MAX_EMOJI: usize = 200;
/// Letters on a label that no font has. Each one is looked for in many.
pub const MAX_LOST_LETTERS: usize = 20;
/// Dashes on a label, all lines together.
pub const MAX_DASHES: f64 = 500_000.0;
/// Bytes of a font name, or of Brother's name for something.
pub const MAX_NAME: usize = 128;
/// The SVG without its pictures, which [`MAX_LABEL_PIXELS`] holds back. Real labels stay under 1 MB.
pub const MAX_SVG_BYTES: usize = 16 << 20;
/// Warnings about one drawing.
pub const MAX_WARNINGS: usize = 64;
/// Longest coordinate or size, in units (100 m of tape is 2.8 million).
pub const MAX_COORD: f64 = 4_000_000.0;
