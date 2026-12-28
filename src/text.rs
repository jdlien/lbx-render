//! Laying out text the way P-touch Editor does.
//!
//! Text is shaped once, in font units, and can then be measured at any size. Sizes are
//! rounded at every step, so the `floor`s and `ceil`s here matter.

use crate::font::{drawn_by, is_helsinki, is_invisible, twin, Emoji, FontMatch, FontQuery};
use crate::model::*;
use crate::script::{is_emoji, joins, levels, may_break, reorder, script};
use crate::svg::{Canvas, Limited};
use crate::warning::{tidy, Approximation, Warning};
use harfrust::{Direction, Feature, ShaperData, Tag, UnicodeBuffer};
use skrifa::instance::{LocationRef, Size};
use skrifa::outline::{DrawSettings, OutlineGlyph, OutlinePen};
use skrifa::raw::TableProvider;
use skrifa::{FontRef, GlyphId, MetadataProvider};
use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;
use std::sync::Arc;

/// Kept clear at each end of a line, inside the box: one 180 dpi dot.
const EDGE: f64 = 4.0;
/// How far past its box text may show before it's cut off.
const CLIP: f64 = 2.0;
/// Sizes to try below the first estimate. More than one or two is a damaged label.
const TRIES: usize = 40;
/// The same for text that wraps, which can't be estimated.
const STEPS: usize = 400;

/// Lengths in font units.
#[derive(Clone)]
pub(crate) struct Letter {
    id: GlyphId,
    pub shift: f64,
    /// How far up it goes, such as a mark above another.
    lift: f64,
    pub advance: f64,
    /// Left and right edges of the ink.
    ink: Option<(f64, f64)>,
    space: bool,
    /// The character it's for, or the first of them.
    c: char,
    /// The same for letters that belong together, such as one and its accent.
    pub cluster: u32,
    emoji: Option<Arc<Emoji>>,
}

/// For each letter, from left to right, whether something else follows.
fn ends(letters: &[Letter]) -> impl Iterator<Item = bool> + '_ {
    let next = letters.iter().skip(1).map(|l| Some(l.cluster));
    let next = next.chain([None]);
    letters
        .iter()
        .zip(next)
        .map(|(l, next)| next != Some(l.cluster))
}

/// Text of one style.
#[derive(Clone)]
pub(crate) struct Run {
    style: TextStyle,
    font: FontMatch,
    /// In the order they're read.
    pub letters: Vec<Letter>,
    /// Odd if the letters go from right to left. See [`levels`].
    level: u8,
    pub per_em: f64,
    /// The OS/2 table's xAvgCharWidth, in font units.
    pub average: f64,
    /// Fractions of the font size.
    pub ascent: f64,
    descent: f64,
    /// Width of the box that holds any letter of the font, as a fraction of the size.
    widest: f64,
    fixed_pitch: bool,
}

/// Scripts up to this one can share a run. See [`script`].
const SIMPLE: u32 = 3;

/// What a letter is drawn with.
#[derive(Clone)]
enum From {
    /// The text's own font.
    Own,
    Font(FontMatch),
    Emoji(Arc<Emoji>),
}

impl From {
    fn same(&self, other: &Self) -> bool {
        match (self, other) {
            (From::Own, From::Own) => true,
            (From::Font(a), From::Font(b)) => a.family == b.family,
            _ => false,
        }
    }
}

/// Text to be shaped in one go.
struct Part {
    from: From,
    script: u32,
    text: String,
}

/// What the size in the file becomes.
#[derive(Clone, Copy)]
pub(crate) struct Scale {
    pub size: f64,
    /// Width over height. 1 unless the text is stretched.
    pub stretch: f64,
}

pub(crate) const FULL: Scale = Scale {
    size: 1.0,
    stretch: 1.0,
};

impl Run {
    /// With an emoji for its only letter.
    fn with(mut self, emoji: Arc<Emoji>, word: &str) -> Self {
        let left = emoji.left * self.per_em;
        (self.ascent, self.descent) = (emoji.ascent, emoji.descent);
        self.letters = vec![Letter {
            id: GlyphId::NOTDEF,
            shift: 0.0,
            lift: 0.0,
            advance: emoji.advance * self.per_em,
            ink: Some((left, left + emoji.width * self.per_em)),
            space: false,
            c: word.chars().next().unwrap_or(' '),
            cluster: 0,
            emoji: Some(emoji),
        }];
        self
    }

    pub fn size(&self, scale: Scale) -> f64 {
        let size = if scale.size == 1.0 {
            self.style.size
        } else {
            (self.style.size * scale.size).round()
        };
        // Points are cut to 1/64.
        (size * 6.4 + 1e-6).floor() / 6.4
    }
    fn ascent(&self, scale: Scale) -> f64 {
        (self.ascent * self.size(scale)).round() + self.margins(scale).0
    }
    fn descent(&self, scale: Scale) -> f64 {
        (self.descent * self.size(scale)).round() + self.margins(scale).1
    }
    fn height(&self, scale: Scale) -> f64 {
        self.ascent(scale) + self.descent(scale)
    }
    /// Room an effect takes around each letter: left and above, then right and below.
    fn margins(&self, scale: Scale) -> (f64, f64) {
        let m = (1.75 * outline(self.size(scale))).ceil();
        match self.style.effect {
            Effect::Outline => (m, m),
            Effect::Shadow => (m, 2.0 * m),
            Effect::Surround => (2.0 * m, 2.0 * m),
            _ => (0.0, 0.0),
        }
    }
}

/// Width of an `OUTLINE` letter's line, all of it outside the letter.
fn outline(size: f64) -> f64 {
    (0.02 * size).max(3.0)
}

/// Up to a line break.
struct Paragraph {
    runs: Vec<Run>,
    /// The line break itself, whose font counts towards the line's height.
    end: Option<Run>,
}

/// Part of a paragraph: a run and the letters of it, by number.
type Piece<'a> = (&'a Run, std::ops::Range<usize>);

/// The letters of a piece, from left to right.
fn seen<'a>((run, range): &Piece<'a>) -> Cow<'a, [Letter]> {
    let letters = &run.letters[range.clone()];
    if run.level % 2 == 0 {
        letters.into()
    } else {
        letters.iter().rev().cloned().collect()
    }
}

struct Line<'a> {
    /// In the order they're read until the line is [`arrange`](Line::arrange)d, then from left to
    /// right.
    pieces: Vec<Piece<'a>>,
    end: Option<&'a Run>,
    /// Broken to fit, so there's more of the paragraph below.
    wrapped: bool,
}

/// A line measured at some size, from its first letter's origin.
struct Measured {
    /// Origins of the letters.
    x: Vec<f64>,
    left: f64,
    width: f64,
    /// Where the last letter that isn't a space ends, with the room after it.
    end: f64,
    ascent: f64,
    descent: f64,
}

impl Line<'_> {
    /// The letters, from left to right.
    fn letters(&self) -> Vec<Letter> {
        self.pieces
            .iter()
            .flat_map(|p| seen(p).into_owned())
            .collect()
    }

    /// Puts the pieces in the order they're seen in. Spaces at the end of a line stay there.
    fn arrange(&mut self) {
        if self.pieces.iter().all(|p| p.0.level == 0) {
            return;
        }
        let mut spaces = vec![];
        while let Some((run, range)) = self.pieces.last_mut() {
            let letters = &run.letters[range.clone()];
            let n = letters.iter().rev().take_while(|l| l.space).count();
            if n > 0 {
                spaces.insert(0, (*run, range.end - n..range.end));
                range.end -= n;
            }
            if range.start < range.end {
                break;
            }
            self.pieces.pop();
        }
        reorder(&mut self.pieces, |p| p.0.level);
        self.pieces.append(&mut spaces);
    }

    fn measure(&self, scale: Scale, char_space: f64) -> Measured {
        let mut m = Measured {
            x: vec![],
            left: f64::MAX,
            width: 0.0,
            end: 0.0,
            ascent: 0.0,
            descent: 0.0,
        };
        let (mut pen, mut right) = (0.0, f64::MIN);
        for piece in &self.pieces {
            let run = piece.0;
            // Each change of style starts on a whole unit.
            pen = up(pen);
            let k = run.size(scale) * scale.stretch / run.per_em;
            let extra = ((run.average * k).round() * char_space / 100.0).trunc();
            let (before, after) = run.margins(scale);
            let letters = seen(piece);
            for (l, end) in letters.iter().zip(ends(&letters)) {
                // A space counts as ink as wide as itself. So does all of a fixed-pitch letter.
                let (a, b) = match l.ink {
                    Some((a, b)) if !run.fixed_pitch => ((a * k).floor(), up((b - a) * k)),
                    _ => (0.0, up(l.advance * k)),
                };
                let x = pen + l.shift * k;
                m.x.push(x);
                m.left = m.left.min(x + a - before);
                right = right.max(x + a + b + after);
                if !l.space {
                    m.end = pen + l.advance * k;
                }
                pen += l.advance * k + if end { extra } else { 0.0 };
            }
        }
        for run in self.pieces.iter().map(|p| p.0).chain(self.end) {
            m.ascent = m.ascent.max(run.ascent(scale));
            m.descent = m.descent.max(run.descent(scale));
        }
        if m.x.is_empty() {
            m.left = 0.0;
        } else {
            m.left = m.left.floor();
            m.width = right - m.left;
        }
        m
    }
}

/// Rounds up, except for what floating point adds to a whole number.
fn up(v: f64) -> f64 {
    (v - 1e-6).ceil()
}

/// Everything about a text at one size.
struct Layout<'a> {
    lines: Vec<(Line<'a>, Measured)>,
    scale: Scale,
    width: f64,
    height: f64,
}

impl<'a> Layout<'a> {
    fn new(paragraphs: &'a [Paragraph], t: &Text, scale: Scale, wrap: Option<f64>) -> Self {
        let mut lines = vec![];
        for p in paragraphs {
            match wrap {
                Some(width) => break_lines(p, t, scale, width, &mut lines),
                None => lines.push(Line {
                    pieces: p.runs.iter().map(|r| (r, 0..r.letters.len())).collect(),
                    end: p.end.as_ref(),
                    wrapped: false,
                }),
            }
        }
        let lines: Vec<_> = lines
            .into_iter()
            .map(|mut l| {
                l.arrange();
                let m = l.measure(scale, t.char_space);
                (l, m)
            })
            .collect();
        let width = lines.iter().map(|l| up(l.1.width)).fold(0.0, f64::max);
        let all: f64 = lines.iter().map(|l| pitch(&l.1, t)).sum();
        let last = lines.last().map_or(0.0, |l| pitch(&l.1, t) - height(&l.1));
        Layout {
            lines,
            scale,
            width,
            height: all - last,
        }
    }
}

fn height(m: &Measured) -> f64 {
    m.ascent + m.descent
}

/// From one line to the next.
fn pitch(m: &Measured, t: &Text) -> f64 {
    spaced(height(m), t.line_space)
}

/// Breaks after spaces and hyphens, between letters of scripts that allow it, and inside a word only
/// when it's longer than a line. A space has to fit as well, or the word before it goes to the next
/// line.
fn break_lines<'a>(p: &'a Paragraph, t: &Text, scale: Scale, width: f64, out: &mut Vec<Line<'a>>) {
    let mut pieces: Vec<Piece> = vec![];
    let (mut pen, mut full) = (0.0, false);
    // Where the last word started: pieces before it, letters in the last of those, and the pen.
    let mut word: Option<(usize, usize, f64)> = None;
    let mut before = None;
    for run in &p.runs {
        pieces.push((run, 0..0));
        let k = run.size(scale) * scale.stretch / run.per_em;
        let extra = ((run.average * k).round() * t.char_space / 100.0).trunc();
        for ((i, l), end) in run.letters.iter().enumerate().zip(ends(&run.letters)) {
            let first = i == 0 || run.letters[i - 1].cluster != l.cluster;
            if first && before.is_some_and(|c| may_break(c, l.c)) {
                word = Some((pieces.len(), i, pen));
            }
            before = Some(l.c);
            let wide = up(l.advance * k);
            if full && pen + wide + EDGE > width {
                let rest = match word.take() {
                    Some((n, end, at)) => {
                        let mut rest = pieces.split_off(n - 1);
                        if let Some((run, range)) = rest.first_mut() {
                            // None of it, if the line breaks right where a run starts.
                            if end > 0 {
                                pieces.push((*run, range.start..end));
                            }
                            range.start = end;
                        }
                        pen -= at;
                        rest
                    }
                    None => {
                        pen = 0.0;
                        vec![(run, i..i)]
                    }
                };
                out.push(Line {
                    pieces: std::mem::replace(&mut pieces, rest),
                    end: None,
                    wrapped: true,
                });
            }
            if let Some(last) = pieces.last_mut() {
                last.1.end = i + 1;
            }
            pen += wide + if end { extra } else { 0.0 };
            full = true;
            if l.space || l.c == '-' {
                word = Some((pieces.len(), i + 1, pen));
            }
        }
    }
    out.push(Line {
        pieces,
        end: p.end.as_ref(),
        wrapped: false,
    });
}

/// A column of upright letters.
struct Column<'a> {
    letters: Vec<(&'a Run, &'a Letter)>,
    length: f64,
    width: f64,
}

struct Columns<'a> {
    all: Vec<Column<'a>>,
    /// The longest one's.
    length: f64,
    /// All together, with the space between them.
    width: f64,
}

impl<'a> Columns<'a> {
    fn new(paragraphs: &'a [Paragraph], t: &Text, scale: Scale, height: f64) -> Self {
        let mut all: Vec<Column> = vec![];
        for p in paragraphs {
            let runs = p.runs.iter().chain(&p.end);
            let width = runs.map(|r| (r.widest * r.size(scale)).floor());
            let width = width.fold(0.0, f64::max);
            let empty = || Column {
                letters: vec![],
                length: 0.0,
                width,
            };
            let mut column = empty();
            let mut line = Line {
                pieces: p.runs.iter().map(|r| (r, 0..r.letters.len())).collect(),
                end: None,
                wrapped: false,
            };
            line.arrange();
            for (run, l) in line.pieces.into_iter().flat_map(|(run, range)| {
                let letters = run.letters[range].iter();
                let letters: Vec<_> = if run.level % 2 == 0 {
                    letters.collect()
                } else {
                    letters.rev().collect()
                };
                letters.into_iter().map(move |l| (run, l))
            }) {
                let mut next = 0.0;
                if let Some((last, _)) = column.letters.last() {
                    let h = last.height(scale);
                    next = column.length + spaced(h, t.char_space) - h;
                }
                next += run.height(scale);
                if t.wrap && !column.letters.is_empty() && next > height - 2.0 * EDGE {
                    all.push(std::mem::replace(&mut column, empty()));
                    next = run.height(scale);
                }
                column.letters.push((run, l));
                column.length = next;
            }
            all.push(column);
        }
        let last = all
            .last()
            .map_or(0.0, |c| spaced(c.width, t.line_space) - c.width);
        Columns {
            length: all.iter().map(|c| c.length).fold(0.0, f64::max),
            width: all
                .iter()
                .map(|c| spaced(c.width, t.line_space))
                .sum::<f64>()
                - last,
            all,
        }
    }
}

/// With so many percent added after it.
fn spaced(v: f64, percent: f64) -> f64 {
    v + (v * percent / 100.0).trunc()
}

fn query(style: &TextStyle) -> FontQuery {
    FontQuery {
        family: style.family.clone(),
        bold: style.bold,
        italic: style.italic,
    }
}

/// Text cut where its direction changes, given the level of each byte, and the level of each part.
fn one_way<'a>(mut s: &'a str, levels: Option<&[u8]>) -> Vec<(&'a str, u8)> {
    let Some(mut levels) = levels.filter(|_| !s.is_empty()) else {
        return vec![(s, 0)];
    };
    let mut parts = vec![];
    while let Some(level) = levels.first().copied().filter(|_| !s.is_empty()) {
        let same = levels.iter().take_while(|l| **l == level).count();
        let (part, rest) = s.split_at(same.min(s.len()));
        parts.push((part, level));
        (s, levels) = (rest, &levels[part.len()..]);
    }
    parts
}

/// Text in one font, and whether that has all its letters.
fn shape(
    style: &TextStyle,
    font: FontMatch,
    s: &str,
    apart: bool,
    level: u8,
) -> Option<(Run, bool)> {
    let face = FontRef::from_index((*font.data).as_ref(), font.index).ok()?;
    let metrics = face.metrics(Size::unscaled(), LocationRef::default());
    let per_em = f64::from(metrics.units_per_em.max(1));

    let mut buffer = UnicodeBuffer::new();
    buffer.push_str(s);
    let backwards = level % 2 == 1;
    buffer.set_direction(if backwards {
        Direction::RightToLeft
    } else {
        Direction::LeftToRight
    });
    buffer.guess_segment_properties();
    let off = [b"kern", b"liga", b"clig"].map(|t| Feature::new(Tag::new(t), 0, ..));
    let features = if apart { &off[..] } else { &[] };
    let shaped = ShaperData::new(&face)
        .shaper(&face)
        .build()
        .shape(buffer, features);
    let outlines = face.outline_glyphs();
    let (mut letters, mut whole) = (vec![], true);
    for (info, pos) in shaped.glyph_infos().iter().zip(shaped.glyph_positions()) {
        let id = GlyphId::new(info.glyph_id);
        let c = s
            .get(info.cluster as usize..)
            .and_then(|s| s.chars().next());
        let mut extent = Extent(None);
        if let Some(g) = outlines.get(id) {
            let _ = draw(&g, &mut extent);
        }
        // Some fonts have empty letters.
        let empty = info.glyph_id == 0 || extent.0.is_none();
        whole &= !empty || c.is_some_and(is_invisible);
        letters.push(Letter {
            id,
            shift: f64::from(pos.x_offset),
            lift: f64::from(pos.y_offset),
            advance: f64::from(pos.x_advance),
            ink: extent.0,
            space: c.is_some_and(char::is_whitespace),
            c: c.unwrap_or(' '),
            cluster: info.cluster,
            emoji: None,
        });
    }
    if backwards {
        letters.reverse();
    }
    // Lines go by the metrics Windows uses.
    let windows = face
        .os2()
        .ok()
        .map(|t| (f64::from(t.us_win_ascent()), f64::from(t.us_win_descent())))
        .filter(|(a, d)| a + d > 0.0);
    let (ascent, descent) = match (font.line, windows) {
        (Some(l), _) => (l.ascent, l.descent),
        (None, Some((a, d))) => (a / per_em, d / per_em),
        (None, None) => (
            f64::from(metrics.ascent) / per_em,
            -f64::from(metrics.descent) / per_em,
        ),
    };
    let widest = face.head().map_or(1.0, |h| {
        (f64::from(h.x_max()) - f64::from(h.x_min())) / per_em
    });
    let run = Run {
        style: style.clone(),
        letters,
        level,
        per_em,
        average: f64::from(metrics.average_width.unwrap_or(0.0)),
        ascent,
        descent,
        widest,
        fixed_pitch: metrics.is_monospace,
        font,
    };
    Some((run, whole))
}

impl Canvas<'_> {
    pub(crate) fn text(&mut self, t: &Text, r: Rect) {
        let paragraphs = self.paragraphs(t);
        if t.stacked {
            return self.stacked_text(&paragraphs, t, r);
        }
        let layout = fit(&paragraphs, t, r);
        let clip = t.fixed
            && (layout.height > r.h + CLIP || layout.width > r.w - 2.0 * EDGE + CLIP)
            && self.start_text_clip(r);

        let mut y = match t.vertical {
            Vertical::Top => r.y,
            Vertical::Center => (r.y + r.h / 2.0).floor() - (layout.height / 2.0).floor(),
            Vertical::Bottom => r.y + r.h - layout.height,
        };
        if !t.fixed {
            // Wrapped text keeps the width of its box, and only gets taller.
            let (w, h) = if t.wrap {
                (r.w, layout.height.max(r.h))
            } else if layout.width > 0.0 {
                (up(layout.width) + 2.0 * EDGE, layout.height)
            } else {
                (0.0, layout.height)
            };
            let x = match t.horizontal {
                Horizontal::Center => (r.x + r.w / 2.0).floor() - (w / 2.0).floor(),
                Horizontal::Right => r.x + r.w - w,
                _ => r.x,
            };
            let y = if t.wrap { r.y } else { y };
            self.taken = Some(Rect { x, y, w, h });
        }
        // The widest line is centred in the box, and the others on it.
        let middle = (r.x + r.w / 2.0).floor() - (layout.width / 2.0).floor();
        for (line, m) in &layout.lines {
            let mut x = m.x.clone();
            match t.horizontal {
                Horizontal::EqualLength => {
                    let room = if t.shrink && t.fixed {
                        r.w - 2.0 * EDGE
                    } else {
                        layout.width
                    };
                    // Words that run from right to left stay together.
                    let mut apart = vec![];
                    for p in &line.pieces {
                        let straight = p.0.level % 2 == 0;
                        let letters = seen(p);
                        let each = letters.iter().zip(ends(&letters));
                        apart.extend(each.map(|(l, end)| end && (straight || l.space)));
                    }
                    apart.pop();
                    let gaps = apart.iter().filter(|a| **a).count();
                    let last = apart.len();
                    spread(&mut x, (room - m.width).floor(), gaps, |i| {
                        i < last && apart[i]
                    });
                }
                Horizontal::Justify if line.wrapped => {
                    let last = line.letters();
                    let words = last.iter().rposition(|l| !l.space).unwrap_or(0);
                    let gaps = last[..words].iter().filter(|l| l.space).count();
                    let room = r.w - 2.0 * EDGE + m.left - m.end;
                    let each = (room / gaps.max(1) as f64).floor() * gaps as f64;
                    spread(&mut x, each, gaps, |i| i < words && last[i].space);
                }
                _ => {}
            }
            let start = match t.horizontal {
                Horizontal::Center => middle + ((layout.width - up(m.width)) / 2.0).floor(),
                Horizontal::Right => (r.x + r.w - EDGE - up(m.width)).floor(),
                _ => r.x + EDGE,
            };
            let mut x = x.into_iter().map(|x| start - m.left + x);
            for piece in &line.pieces {
                let letters = seen(piece);
                let x: Vec<f64> = x.by_ref().take(letters.len()).collect();
                self.run(piece.0, &letters, &x, y + m.ascent, layout.scale);
            }
            y += pitch(m, t);
        }
        if clip {
            self.end_clip();
        }
    }

    /// Upright letters down the label, columns from right to left. The alignments swap: the
    /// horizontal one goes along the column, and the vertical one across them, right to left.
    fn stacked_text(&mut self, paragraphs: &[Paragraph], t: &Text, r: Rect) {
        let fits = |s: Scale| {
            let c = Columns::new(paragraphs, t, s, r.h);
            c.width <= r.w && c.length <= r.h - 2.0 * EDGE
        };
        let first = first_size(paragraphs, t);
        let mut scale = Scale {
            size: first / tallest(paragraphs).max(1.0),
            stretch: 1.0,
        };
        if t.shrink && t.fixed && !fits(scale) {
            scale = largest(paragraphs, first, fits);
        }
        let columns = Columns::new(paragraphs, t, scale, r.h);
        let clip = t.fixed
            && (columns.width > r.w + CLIP || columns.length > r.h - 2.0 * EDGE + CLIP)
            && self.start_text_clip(r);
        let mut right = match t.vertical {
            Vertical::Top => r.x + r.w,
            Vertical::Center => r.x + r.w / 2.0 + columns.width / 2.0,
            Vertical::Bottom => r.x + columns.width,
        };
        if !t.fixed {
            let (w, h) = (columns.width, columns.length + 2.0 * EDGE);
            let y = match t.horizontal {
                Horizontal::Center => r.y + (r.h - h) / 2.0,
                Horizontal::Right => r.y + r.h - h,
                _ => r.y,
            };
            self.taken = Some(Rect {
                x: right - w,
                y,
                w,
                h,
            });
        }
        for c in &columns.all {
            let mut y = match t.horizontal {
                Horizontal::Center => (r.y + r.h / 2.0).floor() - (c.length / 2.0).floor(),
                Horizontal::Right => r.y + r.h - EDGE - c.length,
                _ => r.y + EDGE,
            };
            let gap = match t.horizontal {
                Horizontal::EqualLength => {
                    (columns.length - c.length) / c.letters.len().saturating_sub(1).max(1) as f64
                }
                _ => 0.0,
            };
            for (run, l) in &c.letters {
                let k = run.size(scale) / run.per_em;
                let x = right - c.width / 2.0 - (l.advance * k).round() / 2.0;
                let baseline = (y + run.ascent(scale)).floor();
                self.run(run, std::slice::from_ref(l), &[x], baseline, scale);
                y += spaced(run.height(scale), t.char_space) + gap;
            }
            right -= spaced(c.width, t.line_space);
        }
        if clip {
            self.end_clip();
        }
    }

    /// Cuts text off a little outside its box.
    fn start_text_clip(&mut self, r: Rect) -> bool {
        self.start_clip(Rect {
            x: r.x - CLIP,
            y: r.y - CLIP,
            w: r.w + 2.0 * CLIP,
            h: r.h + 2.0 * CLIP,
        })
    }

    /// Splits styled text at its line breaks, and shapes it.
    fn paragraphs(&mut self, t: &Text) -> Vec<Paragraph> {
        let mut out = vec![];
        let mut parts = vec![];
        for (style, s) in &t.runs {
            let mut lines = s.split('\n').peekable();
            while let Some(line) = lines.next() {
                if !line.is_empty() {
                    parts.push((style, line));
                }
                if lines.peek().is_some() {
                    out.push(Paragraph {
                        runs: self.shape_parts(&std::mem::take(&mut parts)),
                        end: self.shape_run(style, ""),
                    });
                }
            }
        }
        let runs = self.shape_parts(&parts);
        // Text can end in a line break, and the empty line after it has a height too.
        let end = match t.runs.last() {
            Some((style, _)) if runs.is_empty() => self.shape_run(style, ""),
            _ => None,
        };
        out.push(Paragraph { runs, end });
        out
    }

    /// A paragraph, cut where the direction changes. That goes by all of it, whatever its styles.
    fn shape_parts(&mut self, parts: &[(&TextStyle, &str)]) -> Vec<Run> {
        self.shape_with(parts, false)
    }

    /// The same for letters that each go somewhere of their own: no kerning and no ligatures. From
    /// left to right.
    pub(crate) fn shape_apart(&mut self, style: &TextStyle, s: &str) -> Vec<Run> {
        let mut runs = self.shape_with(&[(style, s)], true);
        reorder(&mut runs, |r| r.level);
        for run in runs.iter_mut().filter(|r| r.level % 2 == 1) {
            run.letters.reverse();
            run.level = 0;
        }
        runs
    }

    fn shape_with(&mut self, parts: &[(&TextStyle, &str)], apart: bool) -> Vec<Run> {
        let text: String = parts.iter().map(|p| p.1).collect();
        let levels = levels(&text);
        let (mut runs, mut at) = (vec![], 0);
        for (style, s) in parts {
            for (part, level) in one_way(s, levels.as_ref().map(|l| &l[at..])) {
                runs.extend(self.shape_text(style, part, level, apart));
            }
            at += s.len();
        }
        runs
    }

    /// Text of one style and direction, with letters that its font lacks from others.
    fn shape_text(&mut self, style: &TextStyle, s: &str, level: u8, apart: bool) -> Vec<Run> {
        // A substitute should have all the Latin letters, so that no word is a mix of two fonts.
        let latin = |c: &char| matches!(c, '\u{c0}'..='\u{24f}' | '\u{1e00}'..='\u{1eff}');
        let latin: String = s.chars().filter(latin).collect();
        let (font, warnings) = self.faces.get(query(style), &latin);
        warnings.into_iter().for_each(|w| self.warn(w));
        let Some(font) = font else {
            return vec![];
        };
        // Helsinki has no kerning and no ligatures, so its stand-ins go without theirs.
        let apart = apart || is_helsinki(&style.family);
        let Some((run, whole)) = shape(style, font.clone(), s, apart, level) else {
            return vec![];
        };
        // Greek, Cyrillic and the like can be shaped along with Latin letters. The others can't.
        let alone = |c: char| script(c) > SIMPLE;
        let mixed = || {
            let mut scripts = s.chars().map(script).filter(|k| *k > 0);
            let first = scripts.next();
            scripts.any(|k| Some(k) != first) && s.chars().any(alone)
        };
        if whole && !mixed() {
            return vec![run];
        }

        let fonts = self.fonts(style, &font, s);
        let mut pieces: Vec<Part> = vec![];
        for (word, from) in fonts {
            let k = word.chars().next().map_or(0, script);
            match pieces.last_mut() {
                Some(p)
                    if p.from.same(&from)
                        && (k == 0
                            || p.script == 0
                            || k == p.script
                            || k.max(p.script) <= SIMPLE) =>
                {
                    p.text += &word;
                    p.script = p.script.max(k);
                }
                _ => pieces.push(Part {
                    from,
                    script: k,
                    text: word,
                }),
            }
        }
        let (mut runs, mut lost) = (vec![], false);
        for part in pieces {
            // Many scripts need their ligatures, such as Thai for its marks.
            let apart = apart && part.script <= SIMPLE;
            match part.from {
                From::Own => {
                    if let Some((run, whole)) = shape(style, font.clone(), &part.text, apart, level)
                    {
                        lost |= !whole;
                        runs.push(run);
                    }
                }
                From::Font(used) => {
                    self.warn(Warning::LettersReplaced {
                        font: tidy(&font.family),
                        used: tidy(&used.family),
                    });
                    let run = shape(style, used, &part.text, apart, level);
                    // Only a text's own font can make it one of fixed pitch.
                    runs.extend(run.map(|(run, _)| Run {
                        fixed_pitch: false,
                        ..run
                    }));
                }
                From::Emoji(emoji) => {
                    // A letter of the text's own font, but for what it looks like.
                    let run = shape(style, font.clone(), "", apart, level);
                    runs.extend(run.map(|(run, _)| run.with(emoji, &part.text)));
                }
            }
        }
        if lost {
            self.warn(Warning::LettersMissing {
                font: tidy(&font.family),
            });
        }
        runs
    }

    /// Text cut into letters, each with the marks that belong to it, and the font for it if that
    /// isn't the text's own. All letters of a script are in one font, if one has them all.
    fn fonts(&mut self, style: &TextStyle, own: &FontMatch, s: &str) -> Vec<(String, From)> {
        // Each with whether the text's own font has it.
        let mut words: Vec<(String, bool)> = vec![];
        let mut before = '\0';
        for c in s.chars() {
            match words.last_mut() {
                Some((word, _)) if joins(before, c) => word.push(c),
                _ => words.push((c.into(), true)),
            }
            before = c;
        }
        let kind = |word: &str| word.chars().next().map_or(0, script);
        let has = drawn_by(own);
        let mut lacking: BTreeMap<u32, String> = BTreeMap::new();
        for (word, fine) in &mut words {
            if word.chars().all(|c| has(c) || is_invisible(c)) && !is_emoji(word) {
                continue;
            }
            let same = |c| twin(c).filter(|t| !has(c) && has(*t)).unwrap_or(c);
            let twins: String = word.chars().map(same).collect();
            // A font can have a letter with its mark, but not the mark alone.
            let run = shape(style, own.clone(), &twins, false, 0);
            if run.is_some_and(|(_, whole)| whole) && !is_emoji(word) {
                *word = twins;
            } else {
                *fine = false;
                *lacking.entry(kind(word)).or_default() += word;
            }
        }
        let query = &query(style);
        let mut chosen: HashMap<u32, FontMatch> = HashMap::new();
        for k in lacking.into_keys().filter(|k| *k > 0) {
            let all = words.iter().filter(|w| kind(&w.0) == k);
            let all = all.flat_map(|w| w.0.chars()).collect();
            chosen.extend(self.faces.letters(query, all).map(|m| (k, m)));
        }
        let fits = |m: &FontMatch, word: &str| {
            let has = drawn_by(m);
            word.chars().all(|c| has(c) || is_invisible(c))
        };
        // Spaces, digits and signs go with the letters before them, or else with those after.
        let strong = |word: &str| match kind(word) {
            0 if word.starts_with(char::is_alphabetic) => Some(0),
            0 => None,
            k => Some(k),
        };
        let mut last = words.iter().find_map(|w| strong(&w.0)).unwrap_or(0);
        let with: Vec<u32> = words
            .iter()
            .map(|w| {
                let own = strong(&w.0);
                last = own.unwrap_or(last);
                // Not beside Korean, Chinese and Japanese.
                own.unwrap_or(if matches!(last, 7 | 8) { 0 } else { last })
            })
            .collect();
        words
            .into_iter()
            .zip(with)
            .map(|((word, fine), with)| {
                if fine && !chosen.contains_key(&with) {
                    return (word, From::Own);
                }
                let faces = &mut self.faces;
                let picture = |f: &mut crate::font::Faces| f.emoji(&word).map(From::Emoji);
                if let Some(picture) = Some(&mut *faces)
                    .filter(|_| is_emoji(&word))
                    .and_then(picture)
                {
                    return (word, picture);
                }
                let from = match chosen.get(&with).filter(|m| fits(m, &word)) {
                    Some(m) => From::Font(m.clone()),
                    None if fine || fits(own, &word) => From::Own,
                    None => {
                        let other = faces.letters(query, word.clone());
                        let other = other.filter(|m| fits(m, &word)).map(From::Font);
                        other.or_else(|| picture(faces)).unwrap_or(From::Own)
                    }
                };
                (word, from)
            })
            .collect()
    }

    /// Text of one style, all in one font, from left to right.
    pub(crate) fn shape_run(&mut self, style: &TextStyle, s: &str) -> Option<Run> {
        let (font, warnings) = self.faces.get(query(style), s);
        warnings.into_iter().for_each(|w| self.warn(w));
        let font = font?;
        let family = tidy(&font.family);
        let (run, whole) = shape(style, font, s, is_helsinki(&style.family), 0)?;
        if !whole {
            self.warn(Warning::LettersMissing { font: family });
        }
        Some(run)
    }

    /// Draws letters of a run, with their origins at `x`.
    pub(crate) fn run(&mut self, run: &Run, letters: &[Letter], x: &[f64], y: f64, scale: Scale) {
        if self.is_full() {
            return;
        }
        let Ok(face) = FontRef::from_index((*run.font.data).as_ref(), run.font.index) else {
            return;
        };
        let (Some(start), Some(last)) = (x.first(), letters.last().zip(x.last())) else {
            return;
        };
        let s = &run.style;
        let size = run.size(scale);
        let ky = size / run.per_em;
        let kx = ky * scale.stretch;
        let outlines = face.outline_glyphs();
        let mut path = Path::new(self.buffer());
        let mut pictures = vec![];
        path.scale = (kx, ky);
        for (l, x) in letters.iter().zip(x) {
            if path.full {
                return self.stop();
            }
            path.at = (x - start, 0.0 - l.lift * ky);
            if let Some(e) = &l.emoji {
                let area = Rect {
                    x: x + e.left * size * scale.stretch,
                    y: y - e.top * size,
                    w: e.width * size * scale.stretch,
                    h: e.height * size,
                };
                pictures.push((e.clone(), area));
            } else if let Some(o) = outlines.get(l.id) {
                let _ = draw(&o, &mut path);
            }
        }
        let width = up(last.1 + last.0.advance * kx - start);
        let mut bar = |middle: f64| {
            let thick = (0.05 * size).floor().max(1.0);
            let top = middle - thick / 2.0;
            path.put(format_args!(
                "M0 {top:.2}h{width:.2}v{thick:.2}h-{width:.2}Z"
            ));
        };
        if s.underline {
            bar(((run.descent * size).round() / 4.0).floor());
        }
        if s.strikeout {
            bar(-(0.26 * size).floor());
        }
        if path.full {
            return self.stop();
        }
        let (d, c) = (path.d.text, self.color(s.color));
        for (e, area) in pictures {
            self.emoji(&e.png, area);
        }
        if d.is_empty() {
            return;
        }
        let paper = self.paper();
        // The printer fills every dot these shapes touch, so each edge spreads by half a dot.
        let spread = match (&s.effect, self.is_printing()) {
            (Effect::Outline | Effect::Shadow | Effect::Surround, true) => 720.0 / self.dpi,
            (_, true) if self.on_curve => 720.0 / self.dpi,
            _ => 0.0,
        };
        // A line outside the letters is a line twice as wide, with the letters on top.
        let around = |w: f64, c: Color, dx: f64| {
            format!(
                "<path transform=\"translate({:.3} {:.3})\" fill=\"{c}\" stroke=\"{c}\" stroke-width=\"{:.2}\" stroke-linejoin=\"round\" d=\"{d}\"/>",
                start + dx,
                y + dx,
                2.0 * w + spread
            )
        };
        let line = outline(size);
        let mut under = String::new();
        let mut fill = c;
        match &s.effect {
            Effect::None => {}
            Effect::Outline => {
                under = around(line, c, 0.0);
                fill = paper;
            }
            Effect::Shadow => {
                // The letter's outline, dragged down and to the right.
                let (thin, far) = ((0.0125 * size).max(2.5), (0.0235 * size).max(6.0));
                let steps = (far / (2.0 * thin)).ceil().clamp(1.0, 4.0);
                under = (0..=steps as u32)
                    .map(|i| around(thin, c, far * f64::from(i) / steps))
                    .collect();
                fill = paper;
            }
            Effect::Surround => under = around(2.1 * line, c, 0.0) + &around(line, paper, 0.0),
            Effect::Other(e) => self.warn(Warning::Approximate(Approximation::TextEffect(tidy(e)))),
        }
        if spread > 0.0 {
            let letters = around(0.0, fill, 0.0);
            return self.put(format_args!("{under}{letters}"));
        }
        self.put(format_args!(
            "{under}<path transform=\"translate({start:.3} {y:.3})\" fill=\"{fill}\" d=\"{d}\"/>"
        ));
    }
}

/// Moves letters apart: `room` in all, shared by the `gaps` after letters that `counts` picks.
/// The first gaps get the units that are left over.
fn spread(x: &mut [f64], room: f64, gaps: usize, counts: impl Fn(usize) -> bool) {
    if gaps == 0 || room <= 0.0 {
        return;
    }
    let each = (room / gaps as f64).floor();
    let mut left = room - each * gaps as f64;
    let mut moved = 0.0;
    for (i, x) in x.iter_mut().enumerate() {
        *x += moved;
        if counts(i) {
            moved += each + if left >= 1.0 { 1.0 } else { 0.0 };
            left -= 1.0;
        }
    }
}

/// Largest letters in the text. Sizes are tried in whole units of these.
fn tallest(paragraphs: &[Paragraph]) -> f64 {
    let runs = paragraphs.iter().flat_map(|p| p.runs.iter().chain(&p.end));
    runs.map(|r| r.style.size).fold(0.0, f64::max)
}

/// The size of the largest letters to start shrinking from.
fn first_size(paragraphs: &[Paragraph], t: &Text) -> f64 {
    match t.fixed && t.shrink && !t.stretch && t.full_size >= 1.0 {
        true => t.full_size,
        false => tallest(paragraphs).max(1.0),
    }
}

/// The largest whole size that fits, however the lines break.
fn largest(paragraphs: &[Paragraph], first: f64, fits: impl Fn(Scale) -> bool) -> Scale {
    let full = tallest(paragraphs).max(1.0);
    let at = |size: f64| Scale {
        size: size / full,
        stretch: 1.0,
    };
    // Smaller isn't always better: a word that breaks at one size may stick out at the next. So
    // go down one by one, at least for sizes a label would have.
    let mut high = first.ceil();
    for _ in 0..STEPS {
        if high <= 1.0 || fits(at(high)) {
            return at(high.max(1.0));
        }
        high -= 1.0;
    }
    let mut low = 1.0;
    while high - low > 1.0 {
        let middle = ((low + high) / 2.0).floor();
        if fits(at(middle)) {
            low = middle;
        } else {
            high = middle;
        }
    }
    at(low)
}

/// Lays text out in its box, smaller or stretched if that's what it asks for.
fn fit<'a>(paragraphs: &'a [Paragraph], t: &Text, r: Rect) -> Layout<'a> {
    let wrap = t.wrap.then_some(r.w);
    let layout = |scale| Layout::new(paragraphs, t, scale, wrap);
    let full = tallest(paragraphs).max(1.0);
    let first = first_size(paragraphs, t);
    let mut l = layout(Scale {
        size: first / full,
        stretch: 1.0,
    });
    if !t.shrink || !t.fixed || r.h <= 0.0 || r.w <= 2.0 * EDGE || l.height <= 0.0 {
        return l;
    }
    let room = r.w - 2.0 * EDGE;
    if t.wrap {
        // Spaces at the ends of lines count too.
        let fits = |l: &Layout| l.height <= r.h && l.width <= room;
        if !fits(&l) {
            l = layout(largest(paragraphs, first, |s| fits(&layout(s))));
        }
        return l;
    }
    let across = if l.width > 0.0 { room / l.width } else { 1.0 };
    let down = r.h / l.height;
    if t.stretch {
        // As tall as the box first, then as wide.
        let mut size = (full * down).floor().max(1.0);
        for _ in 0..TRIES {
            l = layout(Scale {
                size: size / full,
                stretch: 1.0,
            });
            if l.height <= r.h || size <= 1.0 {
                break;
            }
            size -= 1.0;
        }
        // Widths go in whole units of the average letter's.
        let average = paragraphs.iter().flat_map(|p| &p.runs).next();
        let average = average.map_or(0.0, |r| r.average / r.per_em * size);
        if average <= 0.0 || l.width <= 0.0 {
            return l;
        }
        let mut units = (average * room / l.width).floor().max(1.0);
        for _ in 0..TRIES {
            l = layout(Scale {
                size: size / full,
                stretch: units / average,
            });
            if l.width <= room || units <= 1.0 {
                break;
            }
            units -= 1.0;
        }
        return l;
    }
    if across >= 1.0 && down >= 1.0 {
        return l;
    }
    let mut size = (first * across.min(down)).floor().max(1.0);
    for _ in 0..TRIES {
        l = layout(Scale {
            size: size / full,
            stretch: 1.0,
        });
        if (l.width <= room && l.height <= r.h) || size <= 1.0 {
            break;
        }
        size -= 1.0;
    }
    l
}

fn join(a: Option<(f64, f64)>, b: (f64, f64)) -> Option<(f64, f64)> {
    Some(a.map_or(b, |a| (a.0.min(b.0), a.1.max(b.1))))
}

/// Draws a letter's plain outline, without hinting. Every pen comes through here because the font
/// code is compiled again for each type of pen, and there's a lot of it.
pub(crate) fn draw(outline: &OutlineGlyph, pen: &mut dyn OutlinePen) -> bool {
    struct Any<'a>(&'a mut dyn OutlinePen);
    impl OutlinePen for Any<'_> {
        fn move_to(&mut self, x: f32, y: f32) {
            self.0.move_to(x, y);
        }
        fn line_to(&mut self, x: f32, y: f32) {
            self.0.line_to(x, y);
        }
        fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
            self.0.quad_to(x1, y1, x, y);
        }
        fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
            self.0.curve_to(x1, y1, x2, y2, x, y);
        }
        fn close(&mut self) {
            self.0.close();
        }
    }
    let settings = DrawSettings::unhinted(Size::unscaled(), LocationRef::default());
    outline.draw(settings, &mut Any(pen)).is_ok()
}

/// Left and right edges of an outline, in font units.
struct Extent(Option<(f64, f64)>);

impl Extent {
    fn add(&mut self, xs: &[f32]) {
        for x in xs {
            self.0 = join(self.0, (f64::from(*x), f64::from(*x)));
        }
    }
}

impl OutlinePen for Extent {
    fn move_to(&mut self, x: f32, _: f32) {
        self.add(&[x]);
    }
    fn line_to(&mut self, x: f32, _: f32) {
        self.add(&[x]);
    }
    fn quad_to(&mut self, x1: f32, _: f32, x: f32, _: f32) {
        self.add(&[x1, x]);
    }
    fn curve_to(&mut self, x1: f32, _: f32, x2: f32, _: f32, x: f32, _: f32) {
        self.add(&[x1, x2, x]);
    }
    fn close(&mut self) {}
}

/// Glyph outlines as SVG path data, y down.
pub(crate) struct Path {
    pub d: Limited,
    pub full: bool,
    /// Units per font unit, across and up.
    pub scale: (f64, f64),
    /// Where the letter's origin goes.
    pub at: (f64, f64),
}

impl Path {
    pub fn new(d: Limited) -> Self {
        Path {
            d,
            full: false,
            scale: (1.0, 1.0),
            at: (0.0, 0.0),
        }
    }
    fn put(&mut self, s: std::fmt::Arguments) {
        self.full |= self.d.write_fmt(s).is_err();
    }
    fn point(&self, x: f32, y: f32) -> (f64, f64) {
        (
            self.at.0 + f64::from(x) * self.scale.0,
            self.at.1 - f64::from(y) * self.scale.1,
        )
    }
}

impl OutlinePen for Path {
    fn move_to(&mut self, x: f32, y: f32) {
        let (x, y) = self.point(x, y);
        self.put(format_args!("M{x:.2} {y:.2}"));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        let (x, y) = self.point(x, y);
        self.put(format_args!("L{x:.2} {y:.2}"));
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let ((a, b), (x, y)) = (self.point(x1, y1), self.point(x, y));
        self.put(format_args!("Q{a:.2} {b:.2} {x:.2} {y:.2}"));
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let ((a, b), (c, e), (x, y)) = (self.point(x1, y1), self.point(x2, y2), self.point(x, y));
        self.put(format_args!("C{a:.2} {b:.2} {c:.2} {e:.2} {x:.2} {y:.2}"));
    }
    fn close(&mut self) {
        self.put(format_args!("Z"));
    }
}
