//! Putting the drawing together.

use crate::date::DateTime;
use crate::font::{Faces, FontSource};
use crate::frame::{bitmap, Dots};
use crate::limits::*;
use crate::model::*;
use crate::symbol::Fit;
use crate::warning::{Approximation, Missing, Warning};
use std::collections::BTreeSet;
use std::fmt::{self, Write as _};

const MM_PER_POINT: f64 = 25.4 / 72.0;

/// How to draw.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
#[non_exhaustive]
pub enum Mode {
    /// Smooth, with the whole paper showing.
    #[default]
    Screen,
    /// What comes out of the printer: hard edges, cut off at the margins.
    Print,
}

/// A drawn label.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Drawing {
    pub svg: String,
    /// The label's real size, in millimetres.
    pub width_mm: f64,
    pub height_mm: f64,
    /// Everything that isn't quite right, each once.
    pub warnings: Vec<Warning>,
    /// It shows the time it was given, so it looks different on another day.
    pub shows_now: bool,
}

impl Label {
    /// Draws the label. Never fails: see [`Drawing::warnings`].
    ///
    /// Dates that are to show when they're printed show when the label was saved. To give them the
    /// day, use [`Label::to_svg_at`].
    pub fn to_svg(&self, fonts: &dyn FontSource, mode: Mode) -> Drawing {
        self.draw(fonts, mode, None)
    }

    /// Draws the label as P-touch Editor would at a moment, given in local time.
    /// [`Drawing::shows_now`] says whether that made a difference.
    pub fn to_svg_at(&self, fonts: &dyn FontSource, mode: Mode, now: DateTime) -> Drawing {
        self.draw(fonts, mode, Some(now))
    }

    fn draw(&self, fonts: &dyn FontSource, mode: Mode, now: Option<DateTime>) -> Drawing {
        // White tape ink shows as white, but it leaves the printer as black dots.
        let (paper, ink) = match (self.paper.monochrome, mode) {
            (true, Mode::Screen) => (self.paper.color, Some(self.paper.ink)),
            (true, Mode::Print) => (Color::WHITE, Some(Color::BLACK)),
            (false, _) => (Color::WHITE, None),
        };
        let mut c = Canvas {
            out: Limited::new(MAX_SVG_BYTES),
            full: false,
            ids: 0,
            warnings: BTreeSet::new(),
            more_warnings: false,
            faces: Faces::new(fonts),
            paper,
            ink,
            dpi: crate::printer::dpi(self.paper.printer.as_deref()),
            printing: mode == Mode::Print,
            on_curve: false,
            taken: None,
            now,
            shows_now: false,
            grey: self.paper.monochrome && mode == Mode::Print,
            pixels: MAX_LABEL_PIXELS,
            picture_bytes: MAX_PICTURE_BYTES,
            emoji_bytes: MAX_EMOJI_BYTES,
            dashes: MAX_DASHES,
        };
        let mut spaces = Vec::with_capacity(self.objects.len());
        for o in &self.objects {
            spaces.push(c.object(o));
        }
        let sheet = self.paper.fitted(&spaces, c.dpi);
        // What's behind the objects needs the paper's length, so it's drawn after them.
        let front = std::mem::replace(&mut c.out, Limited::new(MAX_SVG_BYTES));
        c.full = false;
        if let Some(b) = &self.background {
            let area = sheet.printable;
            let Rect { x, y, w, h } = c.reach(area);
            if let Some(paint) = c.paint(b.fill, false, area) {
                c.put(format_args!(
                    "<rect x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\" fill=\"{paint}\"/>"
                ));
            }
        }
        c.out.text.push_str(&front.text);
        let more = c.more_warnings.then_some(Warning::More);

        let Paper { width, height, .. } = &sheet;
        let p = c.reach(sheet.printable);
        let body = match mode {
            Mode::Screen => c.out.text,
            Mode::Print => format!(
                "<clipPath id=\"printable\"><rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\"/></clipPath>\
                 <g clip-path=\"url(#printable)\" shape-rendering=\"crispEdges\">{}</g>",
                p.x, p.y, p.w, p.h, c.out.text
            ),
        };
        let (pw, ph) = (width / 10.0, height / 10.0);
        Drawing {
            svg: format!(
                "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\" \
                 width=\"{pw}pt\" height=\"{ph}pt\" viewBox=\"0 0 {width} {height}\">\
                 <rect width=\"{width}\" height=\"{height}\" fill=\"{paper}\"/>{body}</svg>"
            ),
            width_mm: pw * MM_PER_POINT,
            height_mm: ph * MM_PER_POINT,
            warnings: c.warnings.into_iter().chain(more).collect(),
            shows_now: c.shows_now,
        }
    }
}

/// The SVG so far, and what went wrong on the way.
pub(crate) struct Canvas<'f> {
    out: Limited,
    /// No room for more, so the rest of the label is left out.
    full: bool,
    /// Clips and patterns so far, for their names.
    ids: usize,
    warnings: BTreeSet<Warning>,
    more_warnings: bool,
    pub faces: Faces<'f>,
    paper: Color,
    /// The one ink a monochrome label is drawn in.
    ink: Option<Color>,
    /// The printer's dots per inch.
    pub dpi: f64,
    /// Drawing what the printer does, not the screen.
    printing: bool,
    /// Letters are being put along a curve.
    pub on_curve: bool,
    /// The space that text or a barcode takes, before it's turned, if that isn't its frame.
    pub taken: Option<Rect>,
    /// For dates that show it, if it's known.
    now: Option<DateTime>,
    shows_now: bool,
    /// Pictures come out in greys.
    pub grey: bool,
    /// Picture pixels this label may still use.
    pub pixels: u64,
    /// Bytes of SVG for pictures, and for emoji, that it may still use.
    pub picture_bytes: usize,
    pub emoji_bytes: usize,
    /// Dashes it may still use.
    dashes: f64,
}

impl Canvas<'_> {
    pub fn put(&mut self, s: fmt::Arguments) {
        let start = self.out.text.len();
        if !self.full && self.out.write_fmt(s).is_err() {
            self.out.text.truncate(start);
            self.stop();
        }
    }
    /// The same, for markup holding `picture` bytes of encoded picture. Those have their own limit.
    pub fn put_picture(&mut self, picture: usize, s: fmt::Arguments) {
        self.out.limit += picture;
        self.put(s);
    }
    /// Cuts what follows off at the edges of `r`, until [`Canvas::end_clip`]. `false` if there's no
    /// room to say so.
    pub fn start_clip(&mut self, r: Rect) -> bool {
        let (n, Rect { x, y, w, h }) = (self.layer(), r);
        self.put(format_args!(
            "<clipPath id=\"c{n}\"><rect x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\"/></clipPath><g clip-path=\"url(#c{n})\">"
        ));
        !self.full
    }
    /// A number for a new clip or pattern.
    fn layer(&mut self) -> usize {
        self.ids += 1;
        if self.ids > MAX_LAYERS {
            self.stop();
        }
        self.ids
    }
    pub fn end_clip(&mut self) {
        self.end_group();
    }
    /// Goes past the limit if it must, or the SVG isn't valid.
    pub fn end_group(&mut self) {
        self.out.text.push_str("</g>");
    }
    pub fn paper(&self) -> Color {
        self.paper
    }
    /// Leaves out the rest of the label.
    pub fn stop(&mut self) {
        self.full = true;
        self.not_drawn(Missing::Remainder);
    }
    pub fn is_full(&self) -> bool {
        self.full
    }
    /// An empty buffer that takes no more than still fits in the drawing.
    pub fn buffer(&self) -> Limited {
        Limited::new(self.out.limit.saturating_sub(self.out.text.len()))
    }
    pub fn warn(&mut self, w: Warning) {
        self.warnings.insert(w);
        if self.warnings.len() > MAX_WARNINGS {
            // They sort by how much they matter, so the last can go.
            self.warnings.pop_last();
            self.more_warnings = true;
        }
    }
    pub fn not_drawn(&mut self, what: Missing) {
        self.warn(Warning::NotDrawn(what));
    }

    /// What an object's colour comes out as.
    pub fn color(&self, c: Color) -> Color {
        self.ink.unwrap_or(c)
    }

    /// What a line is drawn in. Inverted ones show up as paper.
    pub fn pen_color(&self, c: Color, inverted: bool) -> Color {
        if inverted {
            self.paper
        } else {
            self.color(c)
        }
    }

    /// The value for an SVG `fill`, or `None` to leave it open. Patterns start at the corner of
    /// `area`.
    pub fn paint(&mut self, fill: Fill, inverted: bool, area: Rect) -> Option<String> {
        Some(match fill {
            Fill::None => return None,
            Fill::Paper => self.paper.to_string(),
            Fill::Solid(_) if inverted => self.paper.to_string(),
            Fill::Solid(c) => self.color(c).to_string(),
            Fill::Pattern(n, c) => {
                let (mut on, mut off) = (self.color(c), self.paper);
                if inverted {
                    std::mem::swap(&mut on, &mut off);
                }
                if n >= SOLID_PATTERN {
                    return Some(on.to_string());
                }
                let Some((side, dots)) = self.pattern(n) else {
                    self.warn(Warning::Approximate(Approximation::DotPattern(n)));
                    return Some(Color(128, 128, 128).to_string());
                };
                let id = self.layer();
                let Rect { x, y, .. } = self.on_dots(area);
                // On paper it's in the printer's dots, whatever their size.
                let dot = match self.printing {
                    true => 720.0 / self.dpi,
                    false => 32.0 / side as f64,
                };
                let size = side as f64 * dot;
                self.put(format_args!(
                    "<pattern id=\"p{id}\" patternUnits=\"userSpaceOnUse\" x=\"{x}\" y=\"{y}\" width=\"{size}\" height=\"{size}\">\
                     <path fill=\"{off}\" d=\"M0 0h{size}v{size}h-{size}z\"/><path fill=\"{on}\" transform=\"scale({dot})\" d=\"{dots}\"/></pattern>"
                ));
                format!("url(#p{id})")
            }
        })
    }

    /// Attributes for a line so long, and how far inside the box it runs. Dashes are `slant` times
    /// their usual length.
    pub fn stroke(
        &mut self,
        pen: Option<Pen>,
        inverted: bool,
        length: f64,
        slant: f64,
        round_ends: bool,
    ) -> (String, f64) {
        let Some(p) = pen else {
            return (String::new(), 0.0);
        };
        let exact = pen_width(p.width, self.dpi);
        let w = if self.printing {
            printed_width(exact, self.dpi)
        } else {
            exact
        };
        self.line(p, inverted, (exact, w), length, slant, round_ends)
    }

    /// How far ink goes: when printing, one dot past the margins on every side.
    fn reach(&self, r: Rect) -> Rect {
        if !self.printing {
            return r;
        }
        let dot = 720.0 / self.dpi;
        let start = |v: f64| ((v / dot - 1e-6).ceil() - 1.0) * dot;
        let end = |v: f64| ((v / dot + 1e-6).floor() + 1.0) * dot;
        let (x, y) = (start(r.x), start(r.y));
        Rect {
            x,
            y,
            w: end(r.x + r.w) - x,
            h: end(r.y + r.h) - y,
        }
    }

    pub fn is_printing(&self) -> bool {
        self.printing
    }

    /// A barcode's box, on whole dots when printing. Halves go to the right and down.
    pub fn code_box(&self, r: Rect) -> Rect {
        if !self.printing {
            return r;
        }
        let dot = 720.0 / self.dpi;
        let snap = |v: f64| (v / dot + 0.5 + 1e-6).floor() * dot;
        let (x, y) = (snap(r.x), snap(r.y));
        Rect {
            x,
            y,
            w: snap(r.x + r.w) - x,
            h: snap(r.y + r.h) - y,
        }
    }

    /// The nearest whole dots, when printing. Halves go to the left and up.
    pub fn on_dots(&self, r: Rect) -> Rect {
        if !self.printing {
            return r;
        }
        let dot = 720.0 / self.dpi;
        let snap = |v: f64| (v / dot - 0.5 - 1e-6).ceil() * dot;
        let (x, y) = (snap(r.x), snap(r.y));
        Rect {
            x,
            y,
            w: snap(r.x + r.w) - x,
            h: snap(r.y + r.h) - y,
        }
    }

    /// The same for the lines of a table, so long together. On paper those are any number of dots wide.
    pub fn table_stroke(&mut self, pen: Option<Pen>, length: f64) -> String {
        let Some(p) = pen else {
            return String::new();
        };
        let (exact, dot) = (pen_width(p.width, self.dpi), 720.0 / self.dpi);
        let w = if self.printing {
            (exact / dot).round().max(1.0) * dot
        } else {
            exact
        };
        self.line(p, false, (exact, w), length, 1.0, false).0
    }

    fn line(
        &mut self,
        p: Pen,
        inverted: bool,
        (exact, w): (f64, f64),
        length: f64,
        slant: f64,
        round_ends: bool,
    ) -> (String, f64) {
        let color = self.pen_color(p.color, inverted);
        let mut s = format!(" stroke=\"{color}\" stroke-width=\"{w}\"");
        // Round ends add half a width to both ends of every dash.
        let (dash, dot, gap) = if round_ends {
            (4.0 * exact, 2.0, 4.0 * exact)
        } else {
            (6.0 * exact, 2.0 * exact, 2.0 * exact)
        };
        let dashes = match p.dash {
            Dash::Solid => vec![],
            Dash::Dash => vec![dash, gap],
            Dash::Dot => vec![dot, gap],
            Dash::DashDot => vec![dash, gap, dot, gap],
            Dash::DashDotDot => vec![dash, gap, dot, gap, dot, gap],
            Dash::Other => {
                self.warn(Warning::Approximate(Approximation::LineStyle));
                vec![]
            }
        };
        let dashes: Vec<_> = dashes.into_iter().map(|d| d * slant).collect();
        let count = length / dashes.iter().sum::<f64>() * dashes.len() as f64 / 2.0;
        if !dashes.is_empty() && count > self.dashes {
            self.warn(Warning::Approximate(Approximation::LineStyle));
        } else if !dashes.is_empty() {
            self.dashes -= count;
            let list: Vec<_> = dashes.iter().map(|d| d.to_string()).collect();
            s += &format!(" stroke-dasharray=\"{}\"", list.join(" "));
        }
        (s, if p.inside { w / 2.0 } else { 0.0 })
    }

    /// Turns what `draw` adds to `r`, keeping the top left corner of the space it takes.
    pub fn turned(&mut self, turn: Turn, r: Rect, draw: impl FnOnce(&mut Self)) {
        let Rect { x, y, w, h } = r;
        let (a, b, dx, dy) = match turn {
            Turn::None => return draw(self),
            Turn::Right => (0, 1, x + y + h, y - x),
            Turn::Half => (-1, 0, 2.0 * x + w, 2.0 * y + h),
            Turn::Left => (0, -1, x - y, x + y + w),
        };
        self.put(format_args!(
            "<g transform=\"matrix({a} {b} {} {a} {dx} {dy})\">",
            -b
        ));
        if !self.full {
            draw(self);
            self.end_group();
        }
    }

    /// Draws an object, and says what space it takes. That's its frame, drawn or not, but text and
    /// barcodes can take more or less.
    fn object(&mut self, o: &Object) -> Rect {
        if o.flipped {
            self.warn(Warning::Approximate(Approximation::Mirrored));
        }
        if self.full {
            return o.frame;
        }
        self.taken = None;
        // The frame is where an object ends up, so what's in it is laid out for a frame turned
        // back.
        let turn = Turn::nearest(o.angle);
        let r = turn.back(o.frame);
        match &o.kind {
            Kind::Text(t) => self.turned(turn, r, |c| c.text(t, r)),
            Kind::Curved(t) => self.turned(turn, r, |c| c.curved_text(t)),
            Kind::Date(d) => {
                self.shows_now |= d.at_printing && self.now.is_some();
                let mut t = d.text.clone();
                let words = d.text(self.now);
                t.runs.iter_mut().for_each(|run| run.1.clone_from(&words));
                self.turned(turn, r, |c| c.text(&t, r));
            }
            Kind::Picture(p) => {
                let area = turn.back(p.area);
                self.turned(turn, area, |c| c.picture(p, area));
            }
            Kind::Barcode(b) => {
                self.barcode(b, o.frame, turn);
                // Codes turn within the space they take.
                return self.taken.take().unwrap_or(o.frame);
            }
            Kind::Frame(f) if f.is_fancy() => self.turned(turn, r, |c| c.frame(f, o.pen, r)),
            Kind::Clipart(p) => self.turned(turn, r, |c| c.clipart(p, o.pen, r)),
            Kind::Table(t) => self.turned(turn, r, |c| c.table(t, o.pen, r)),
            Kind::Character(p) => self.turned(turn, r, |c| c.character(p, o.pen, r)),
            Kind::Symbol { font, code } => self.turned(turn, r, |c| {
                c.symbol((font, *code), Fit::Line, o.pen, r, Missing::Symbol)
            }),
            // The rest fill their frame the same way at any angle.
            Kind::Frame(f) => self.frame(f, o.pen, o.frame),
            Kind::Rectangle { .. } | Kind::Ellipse | Kind::Line { .. } => self.shape(o),
            Kind::Group(inner) => {
                for o in inner {
                    self.object(o);
                }
                self.taken = None;
            }
            Kind::Oversize => self.not_drawn(Missing::Remainder),
            Kind::Other(what) => self.not_drawn(Missing::from_element(what)),
        }
        self.taken
            .take()
            .map_or(o.frame, |space| turn.place(space, r))
    }
}

/// Objects only turn by quarters.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Turn {
    None,
    Right,
    Half,
    Left,
}

impl Turn {
    /// Clockwise, in degrees. Halfway goes up.
    fn nearest(angle: f64) -> Self {
        match ((angle + 45.0).rem_euclid(360.0) / 90.0).floor() as u8 {
            1 => Turn::Right,
            2 => Turn::Half,
            3 => Turn::Left,
            _ => Turn::None,
        }
    }
    /// Where `space` ends up when `r` is turned, and keeps its top left corner.
    fn place(self, space: Rect, r: Rect) -> Rect {
        let (left, top) = (space.x - r.x, space.y - r.y);
        let (right, bottom) = (r.w - left - space.w, r.h - top - space.h);
        let (x, y) = match self {
            Turn::None => (left, top),
            Turn::Right => (bottom, left),
            Turn::Half => (right, bottom),
            Turn::Left => (top, right),
        };
        let Rect { w, h, .. } = self.back(space);
        Rect {
            x: r.x + x,
            y: r.y + y,
            w,
            h,
        }
    }
    /// The size something has before it's turned, at the same top left corner.
    pub fn back(self, r: Rect) -> Rect {
        match self {
            Turn::None | Turn::Half => r,
            Turn::Right | Turn::Left => Rect {
                w: r.h,
                h: r.w,
                ..r
            },
        }
    }
}

/// The width of the pen for a line. For coarse printers it's one or two units wider than the file
/// says, in a pattern that repeats every 3 pt.
pub(crate) fn pen_width(width: f64, dpi: f64) -> f64 {
    let extra = match width.round() % 30.0 {
        _ if dpi > 190.0 || width <= 1.0 => 0.0,
        2.0..=11.0 | 14.0..=16.0 => 2.0,
        _ => 1.0,
    };
    (width + extra).max(1.0)
}

/// What that comes to on paper: one dot, or an even number of them.
fn printed_width(width: f64, dpi: f64) -> f64 {
    let dot = 720.0 / dpi;
    let dots = (width / dot + 0.5).floor();
    if dots > 1.0 {
        (dots / 2.0).ceil() * 2.0 * dot
    } else {
        dot
    }
}

/// From this number on, patterns are solid.
const SOLID_PATTERN: u32 = 60;

impl Canvas<'_> {
    /// How many dots a side a pattern has, and a path over them. It's from P-touch Editor's own
    /// files if there are any.
    fn pattern(&self, n: u32) -> Option<(usize, String)> {
        let (name, side) = match self.dpi > 250.0 {
            true => ("PtBrush360.bmp", 16),
            false => ("PtBrush.bmp", 8),
        };
        let theirs = self.faces.artwork(name).filter(|_| n > 0);
        let theirs = theirs.and_then(|data| bitmap((*data).as_ref(), side, n as usize));
        let (side, dot) = match theirs {
            Some(dot) => (side, dot),
            None => (8, plain_pattern(n)?),
        };
        let mut d = String::new();
        for (x, y) in (0..side * side).map(|i| (i % side, i / side)) {
            if dot(x, y) {
                let _ = write!(d, "M{x} {y}h1v1h-1z");
            }
        }
        // For finer printers each of our own dots is two by two of theirs.
        if side == 8 && self.dpi > 250.0 {
            let mut fine = String::new();
            for (x, y) in (0..256).map(|i| (i % 16, i / 16)) {
                if dot(x / 2, y / 2) {
                    let _ = write!(fine, "M{x} {y}h1v1h-1z");
                }
            }
            return Some((16, fine));
        }
        Some((side, d))
    }
}

/// Brother's plainer dot patterns, over 8 × 8 dots. The fancier ones are artwork, so they aren't
/// here.
fn plain_pattern(n: u32) -> Option<Dots> {
    if !(2..=20).contains(&n) {
        return None;
    }
    Some(Box::new(move |x, y| {
        let (x, y) = (x as u32, y as u32);
        match n {
            // Dots, denser and denser.
            2 => (y == 0 || y == 4) && (x + y) % 8 < 2,
            3 => y & 1 == 0 && (x + 2 * y + 4) % 8 < 2,
            4 => y & 1 == 0 && (x + y + 2) % 4 < 2,
            5 => (x + 4 * (y / 2) + 4) % 8 < 2,
            // Checks.
            6..=8 => (x + 4 * (y / 4)) % 8 < n - 4,
            // Lines down, across, and aslant both ways.
            9 => x < 1,
            10 => x < 2,
            11 => x < 4,
            12 => y < 1,
            13 => y < 2,
            14 => y < 4,
            15 => x == y,
            16 => (x + 8 - y) % 8 < 2,
            17 => (x + 11 - y) % 8 < 4,
            18 => x + y == 7,
            19 => (x + y + 2) % 8 < 2,
            _ => (x + y + 4) % 8 < 4,
        }
    }))
}

/// Text that refuses to grow past a limit.
pub(crate) struct Limited {
    pub text: String,
    limit: usize,
}

impl Limited {
    pub fn new(limit: usize) -> Self {
        Limited {
            text: String::new(),
            limit,
        }
    }
    /// Whether something didn't fit.
    pub fn is_cut_short(&self) -> bool {
        self.limit == self.text.len()
    }
}

impl fmt::Write for Limited {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        if s.len() > self.limit.saturating_sub(self.text.len()) {
            // Whatever comes next would leave a gap, however short it is.
            self.limit = self.text.len();
            return Err(fmt::Error);
        }
        self.text.push_str(s);
        Ok(())
    }
}

impl fmt::Display for Color {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{:02x}{:02x}{:02x}", self.0, self.1, self.2)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn angles_go_to_the_nearest_quarter() {
        let turns = [0.0, 30.0, 45.0, 90.0, 180.0, 270.0, 350.0, -90.0, 1e300].map(Turn::nearest);
        use Turn::*;
        assert_eq!(
            turns[..8],
            [None, None, Right, Right, Half, Left, None, Left]
        );
    }

    #[test]
    fn pens_are_as_wide_as_in_p_touch_editor() {
        // File, drawn for a coarse printer, and dots on paper at 180, 300 and 360 dpi.
        for (file, coarse, dots) in [
            (3.0, 5.0, [1.0, 1.0, 2.0]),
            (5.0, 7.0, [2.0, 2.0, 4.0]),
            (8.0, 10.0, [4.0, 4.0, 4.0]),
            (10.0, 12.0, [4.0, 4.0, 6.0]),
            (13.0, 14.0, [4.0, 6.0, 8.0]),
            (20.0, 21.0, [6.0, 8.0, 10.0]),
            (40.0, 42.0, [12.0, 18.0, 20.0]),
        ] {
            assert_eq!(pen_width(file, 180.0), coarse);
            assert_eq!(pen_width(file, 300.0), file);
            for (dpi, dots) in [180.0, 300.0, 360.0].into_iter().zip(dots) {
                let width = printed_width(pen_width(file, dpi), dpi);
                assert!((width - dots * 720.0 / dpi).abs() < 1e-9, "{file} at {dpi}");
            }
        }
    }
}
