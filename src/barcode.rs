//! Drawing barcodes. `linear.rs` and `postal.rs` work out the bars of most, and `qr.rs`,
//! `datamatrix.rs` and `pdf417.rs` the modules of the others.

use crate::datamatrix;
use crate::linear::{self, Code, Options, Reach};
use crate::model::*;
use crate::pdf417;
use crate::postal;
use crate::qr;
use crate::svg::{Canvas, Limited, Turn};
use crate::text::FULL;
use crate::warning::{tidy, Missing};
use std::borrow::Cow;
use std::fmt::Write as _;

/// Clear on each side of a linear code, if it asks for that: a quarter inch.
const QUIET: f64 = 180.0;
/// Clear around a QR code, in modules. Brother leaves two, not the standard's four. DataMatrix
/// codes have the same.
const MATRIX_QUIET: f64 = 2.0;
/// Room for the digits, and how far guard bars go down into it.
const DIGITS: f64 = 84.0;
const GUARD: f64 = 44.0;
/// Lower codes have no digits.
const LOWEST_WITH_DIGITS: f64 = 190.0;
/// The frame around an ITF code.
const BEARER: f64 = 32.0;

/// How a printer draws linear codes. Everything is in whole dots.
struct Grid {
    /// Units per dot.
    dot: f64,
    module: f64,
    /// Font size of the digits.
    digits: f64,
    /// Which of three ways the digits of EAN and UPC codes are spaced: 2, 3 or 4.
    spacing: u8,
}

impl Grid {
    /// `None` if the printer can't make bars that narrow.
    fn new(dpi: f64, bar_width: f64) -> Option<Grid> {
        // There are five widths. P-touch Editor takes any other for the middle one.
        let widths = [6.0, 8.0, 12.0, 16.0, 24.0];
        let i = widths
            .iter()
            .position(|w| (bar_width - w).abs() < 0.01)
            .unwrap_or(2);
        let coarse = dpi < 250.0;
        let (dots, spacing, digits) = if coarse {
            ([0, 2, 3, 4, 6], [0, 2, 3, 4, 3], 21)
        } else if dpi == 360.0 {
            (
                [3, 4, 6, 8, 12],
                [3, 2, 3, 4, 3],
                if i == 0 { 30 } else { 41 },
            )
        } else {
            let k = if dpi == 600.0 { 2 } else { 1 };
            let digits = if i == 0 { 23 } else { 31 };
            (
                [2 * k, 3 * k, 4 * k, 6 * k, 8 * k],
                [2, 3, 2, 2, 2],
                digits * k,
            )
        };
        let dot = 720.0 / dpi;
        (dots[i] > 0).then(|| Grid {
            dot,
            module: f64::from(dots[i]) * dot,
            digits: f64::from(digits) * dot,
            spacing: spacing[i],
        })
    }
    fn down(&self, v: f64) -> f64 {
        (v / self.dot + 1e-6).floor() * self.dot
    }
    fn up(&self, v: f64) -> f64 {
        (v / self.dot - 1e-6).ceil() * self.dot
    }
    /// One dot, or as many as fit in one at 180 dpi.
    fn edge(&self) -> f64 {
        (4.0 / self.dot).floor().max(1.0) * self.dot
    }
    /// How far into its box a code's first bar is.
    fn start(&self, b: &Barcode, with_digits: bool) -> f64 {
        // Digits beside the bars need the room.
        let beside = !b.same_length && digit_places(&b.protocol, self).is_some();
        let margin = b.margin || (beside && with_digits);
        self.edge() + if margin { QUIET } else { 0.0 }
    }
}

/// Where the digits of EAN and UPC codes go, in modules from the first bar: each group's start,
/// how many digits it has and how far apart they are. The first digit of some stands to the
/// left, given in units.
fn digit_places(protocol: &str, g: &Grid) -> Option<Vec<f64>> {
    let i = match g.spacing {
        2 => 0,
        3 => 1,
        _ => 2,
    };
    let of = |v: [f64; 3]| v[i];
    let row = |start: f64, n: usize, step: f64| (0..n).map(move |k| start + k as f64 * step);
    let outside = |units: f64| -units * f64::from(g.spacing) / g.module;
    let (ean, step) = (of([4.0, 5.0, 4.75]), of([7.0, 7.0, 7.25]));
    Some(match protocol {
        "EAN13" | "ISBN2" | "ISBN5" => {
            let more = match protocol {
                "ISBN2" => 2,
                "ISBN5" => 5,
                _ => 0,
            };
            [outside(44.0)]
                .into_iter()
                .chain(row(ean, 6, step))
                .chain(row(of([50.0, 51.0, 51.0]), 6, step))
                .chain(row(of([109.0, 110.0, 109.75]), more, of([9.0, 9.0, 9.25])))
                .collect()
        }
        "EAN8" => {
            let step = of([7.0, 22.0 / 3.0, 7.75]);
            row(of([4.0, 13.0 / 3.0, 4.25]), 4, step)
                .chain(row(of([36.0, 110.0 / 3.0, 36.5]), 4, step))
                .collect()
        }
        "UPCA" => {
            let step = of([7.0, 7.0, 7.5]);
            [outside(36.0)]
                .into_iter()
                .chain(row(of([11.0, 12.0, 11.5]), 5, step))
                .chain(row(of([50.0, 51.0, 50.5]), 5, step))
                .chain([of([99.0, 302.0 / 3.0, 101.5])])
                .collect()
        }
        "UPCE" => [outside(36.0)]
            .into_iter()
            .chain(row(of([4.0, 5.0, 5.5]), 6, 7.0))
            .chain([of([53.0, 161.0 / 3.0, 54.5])])
            .collect(),
        _ => return None,
    })
}

/// A barcode's box, and how the code sits in it.
#[derive(Clone, Copy)]
struct Place {
    /// As the label has it, and on whole dots.
    exact: Rect,
    frame: Rect,
    anchor: (f64, f64),
    turn: Turn,
}

impl Canvas<'_> {
    /// A code takes the space it needs, whatever the width of its frame, and turns within that.
    pub(crate) fn barcode(&mut self, b: &Barcode, frame: Rect, turn: Turn) {
        let place = Place {
            exact: frame,
            frame: self.code_box(frame),
            anchor: b.anchor,
            turn,
        };
        let r = turn.back(place.frame);
        match b.protocol.as_str() {
            "QRCODE" => return self.qr(b, place),
            "DATAMATRIX" => return self.data_matrix(b, place),
            "PDF417" => return self.pdf417(b, place),
            "POSTNET" => return self.postnet(b, place),
            "IMB" => return self.intelligent_mail(b, place),
            _ => {}
        }
        let options = Options {
            wide: b.wide,
            check: b.check_digit,
            length: b.length,
            zeros: b.zero_fill,
            start_stop: b.start_stop,
            remove_parentheses: b.remove_parentheses,
        };
        let data = unescape(&b.data, linear::FNC1);
        let Some(code) = linear::encode(&b.protocol, &data, options) else {
            return self.not_drawn(Missing::Barcode(tidy(&b.protocol)));
        };
        // Only escapes can add line breaks and the like.
        let code = code.filter(|_| !b.data.contains(char::is_control));
        let (Some(code), Some(grid)) = (code, Grid::new(self.dpi, b.bar_width)) else {
            return self.not_drawn(Missing::InvalidBarcode(tidy(&b.protocol)));
        };
        let with_digits = b.human_readable && turn.back(frame).h >= LOWEST_WITH_DIGITS;
        let start = grid.start(b, with_digits);
        // These have some room after the last bar, too.
        let after = match b.protocol.as_str() {
            "UPCE" => 2.0,
            "ISBN2" | "ISBN5" => 1.0,
            _ => 0.0,
        };
        let w = 2.0 * start + (code.width + after) * grid.module;
        let r = self.anchored(place, w, r.h);
        self.turned(turn, r, |c| {
            c.linear(b, &code, &grid, r, start, with_digits);
        });
    }

    fn linear(
        &mut self,
        b: &Barcode,
        code: &Code,
        g: &Grid,
        r: Rect,
        start: f64,
        with_digits: bool,
    ) {
        let m = g.module;
        let edge = g.edge();
        let places = digit_places(&b.protocol, g).filter(|_| !b.same_length);
        let x0 = r.x + start;
        let (top, bottom) = (r.y + edge, r.y + r.h - edge);
        let guard = if places.is_some() { g.down(GUARD) } else { 0.0 };
        let low = if with_digits {
            bottom - g.down(DIGITS)
        } else {
            bottom - guard
        };
        if low <= top {
            return;
        }

        let paper = self.paper();
        let whole = 2.0 * (x0 - r.x) + code.width * m;
        self.put(format_args!(
            "<rect x=\"{:.2}\" y=\"{:.2}\" width=\"{whole:.2}\" height=\"{:.2}\" fill=\"{paper}\"/>",
            r.x, r.y, r.h
        ));
        let mut d = self.buffer();
        let mut fits = true;
        for bar in &code.bars {
            let (y, end) = match bar.reach {
                Reach::Normal => (top, low),
                Reach::Guard => (top, low + guard),
                Reach::AddOn if with_digits && !b.same_length => (top + g.down(DIGITS), low),
                Reach::AddOn => (top, low),
            };
            fits &= rect(&mut d, x0 + bar.x * m, y, bar.w * m, (end - y).max(0.0));
        }
        if b.bearer_bars && b.protocol == "ITF25" {
            let (t, h) = (BEARER, low - r.y);
            fits &= rect(&mut d, r.x, r.y, whole, t)
                && rect(&mut d, r.x, low - t, whole, t)
                && rect(&mut d, r.x, r.y, t, h)
                && rect(&mut d, r.x + whole - t, r.y, t, h);
        }
        if !fits {
            return self.stop();
        }
        let ink = self.color(Color::BLACK);
        self.put(format_args!(
            "<path shape-rendering=\"crispEdges\" fill=\"{ink}\" d=\"{}\"/>",
            d.text
        ));
        if with_digits {
            self.digits(b, code, g, places, x0, top, low);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn digits(
        &mut self,
        b: &Barcode,
        code: &Code,
        g: &Grid,
        places: Option<Vec<f64>>,
        x0: f64,
        top: f64,
        low: f64,
    ) {
        let style = TextStyle {
            family: "BR-OCRB".into(),
            bold: false,
            italic: false,
            size: g.digits,
            color: Color::BLACK,
            underline: false,
            strikeout: false,
            effect: Effect::None,
        };
        let Some(run) = self.shape_run(&style, &code.text) else {
            return;
        };
        let letters = &run.letters;
        let (n, advance) = (letters.len() as f64, 1229.0 / 2048.0 * g.digits);
        let width = code.width * g.module;
        let x: Vec<f64> = if let Some(places) = places {
            places.iter().map(|p| x0 + p * g.module).collect()
        } else {
            // Without long guard bars, the digits of EAN and UPC codes spread out below.
            let spread = b.same_length && digit_places(&b.protocol, g).is_some();
            let book = if b.protocol.starts_with("ISBN") {
                1.0
            } else {
                0.0
            };
            // A book's own code is 95 modules and 13 digits of it.
            let (width, n) = if spread && book > 0.0 {
                (95.0 * g.module, 13.0)
            } else {
                (width, n)
            };
            let step = if spread {
                g.down((width - advance) / (n - 1.0).max(1.0))
                    .max(g.up(advance))
            } else {
                g.up(advance)
            };
            let room = width - (n - 1.0) * step - advance;
            let start = match b.text_align {
                _ if spread || book > 0.0 => 0.0,
                Horizontal::Right => room,
                Horizontal::Center | Horizontal::Justify => room / 2.0,
                _ => 0.0,
            };
            (0..letters.len())
                .map(|i| match i {
                    13.. if spread && book > 0.0 => x0 + 106.0 * g.module + (i - 13) as f64 * step,
                    _ => x0 + start + 8.0 * book * g.module + i as f64 * step,
                })
                .collect()
        };
        // The ones beside a book's code are above it.
        let main = if b.protocol.starts_with("ISBN") && !b.same_length {
            13.min(letters.len())
        } else {
            letters.len()
        };
        let base = run.ascent * run.size(FULL);
        self.run(
            &run,
            &letters[..main],
            &x[..main.min(x.len())],
            low + base,
            FULL,
        );
        if main < letters.len() && main < x.len() {
            self.run(&run, &letters[main..], &x[main..], top + base, FULL);
        }
    }

    fn qr(&mut self, b: &Barcode, place: Place) {
        if b.qr_model == 1 {
            return self.not_drawn(Missing::Barcode("QR model 1".into()));
        }
        let data = unescape(&b.data, FNC1_IN_WORDS);
        let Some((n, dark)) = qr::encode(data.as_bytes(), b.qr_level, b.qr_version) else {
            return self.not_drawn(Missing::OversizeQr);
        };
        let quiet = MATRIX_QUIET;
        let cell = self.module(b.cell);
        self.matrix(n, &dark, (cell, cell), (quiet * cell, quiet * cell), place);
    }

    fn data_matrix(&mut self, b: &Barcode, place: Place) {
        // Only one of them fits in front, and FNC1 wins.
        let first = match (b.dm_fnc1, b.dm_macro) {
            (true, _) => Some(datamatrix::FNC1),
            (_, Some(5)) => Some(datamatrix::MACRO_05),
            (_, Some(6)) => Some(datamatrix::MACRO_06),
            _ => None,
        };
        let data = unescape(&b.data, FNC1_IN_WORDS);
        let mut all: Vec<u16> = data.chars().map(windows_1252).collect();
        if !all.is_empty() {
            all.splice(..0, first);
        }
        let Some((n, dark)) = datamatrix::encode(&all, b.dm_rectangle) else {
            return self.not_drawn(Missing::InvalidBarcode(tidy(&b.protocol)));
        };
        let cell = self.module(b.cell);
        let quiet = MATRIX_QUIET * cell;
        self.matrix(n, &dark, (cell, cell), (quiet, quiet), place);
    }

    fn pdf417(&mut self, b: &Barcode, place: Place) {
        let kind = match b.pdf_model {
            PdfModel::Micro => "MicroPDF417",
            PdfModel::Joined => "joined PDF417",
            _ => "",
        };
        if !kind.is_empty() {
            return self.not_drawn(Missing::Barcode(kind.into()));
        }
        let data = unescape(&b.data, FNC1_IN_WORDS);
        let data: Vec<u8> = data.chars().map(|c| windows_1252(c) as u8).collect();
        let options = pdf417::Options {
            rows: b.pdf_rows,
            cols: b.pdf_cols,
            level: b.pdf_level,
            truncated: b.pdf_model == PdfModel::Truncated,
        };
        let dot = 720.0 / self.dpi;
        let dots = b.pdf_module / dot;
        // One dot to a module is too fine to print.
        let code = pdf417::encode(&data, options).filter(|_| dots + 1e-6 >= 2.0);
        let Some((n, dark)) = code else {
            return self.not_drawn(Missing::InvalidBarcode(tidy(&b.protocol)));
        };
        let high = (dots * f64::from(b.pdf_aspect) + 1e-6).floor().max(2.0) * dot;
        let cell = (self.module(b.pdf_module), high);
        // The clear part isn't cut down to whole modules above and below.
        let quiet = (MATRIX_QUIET * dots + 1e-6).floor() * dot;
        self.matrix(n, &dark, cell, (MATRIX_QUIET * cell.0, quiet), place);
    }

    /// Bars of one size for each printer, whatever the label says.
    fn postnet(&mut self, b: &Barcode, place: Place) {
        let Some(bars) = postal::postnet(&unescape(&b.data, linear::FNC1)) else {
            return self.not_drawn(Missing::InvalidBarcode(tidy(&b.protocol)));
        };
        // In dots: tall and short bars, how wide they are and how far apart.
        let (tall, short, wide, step) = match self.dpi {
            d if d < 190.0 => (23.0, 9.0, 4.0, 8.0),
            d if d < 250.0 => (25.0, 10.0, 4.0, 8.0),
            360.0 => (46.0, 18.0, 8.0, 16.0),
            600.0 => (76.0, 30.0, 12.0, 24.0),
            _ => (38.0, 15.0, 6.0, 12.0),
        };
        let dot = 720.0 / self.dpi;
        let edge = (4.0 / dot).floor().max(1.0);
        let start = edge + if b.margin { (QUIET / dot).floor() } else { 0.0 };
        let bars = bars.iter().enumerate().map(|(i, is_tall)| {
            let h = if *is_tall { tall } else { short };
            (start + i as f64 * step, edge + tall - h, wide, h)
        });
        let size = (2.0 * start + bars.len() as f64 * step, 2.0 * edge + tall);
        self.dots(bars, size, place);
    }

    /// The same for Intelligent Mail. It always has its margin.
    fn intelligent_mail(&mut self, b: &Barcode, place: Place) {
        let Some(bars) = postal::intelligent_mail(&unescape(&b.data, linear::FNC1)) else {
            return self.not_drawn(Missing::InvalidBarcode(tidy(&b.protocol)));
        };
        // In dots: the whole height, that of the middle part and how far down it is, what bars
        // that go up lack at their end, how wide bars are and how far apart, and the room beside
        // and above.
        let (all, middle, down, less, wide, step, beside, above) = match self.dpi {
            d if d < 190.0 => (25.0, 9.0, 8.0, 0.0, 4.0, 9.0, 16.0, 4.0),
            d if d < 250.0 => (28.0, 10.0, 9.0, 0.0, 4.0, 9.0, 18.0, 4.0),
            360.0 => (50.0, 18.0, 16.0, 0.0, 8.0, 18.0, 32.0, 8.0),
            600.0 => (84.0, 30.0, 28.0, 2.0, 12.0, 28.0, 52.0, 12.0),
            _ => (42.0, 15.0, 14.0, 1.0, 6.0, 14.0, 26.0, 6.0),
        };
        let n = bars.len() as f64;
        let bars = bars.iter().enumerate().map(|(i, bar)| {
            let top = if bar.up { 0.0 } else { down };
            let end = if bar.down { all } else { down + middle };
            let end = if bar.up { end - less } else { end };
            (beside + i as f64 * step, above + top, wide, end - top)
        });
        let size = (2.0 * beside + (n - 1.0) * step + wide, 2.0 * above + all);
        self.dots(bars, size, place);
    }

    /// Bars given in printer dots from the corner of a code of this size.
    fn dots(
        &mut self,
        bars: impl Iterator<Item = (f64, f64, f64, f64)>,
        (w, h): (f64, f64),
        place: Place,
    ) {
        let dot = 720.0 / self.dpi;
        let r = self.anchored(place, w * dot, h * dot);
        let mut d = self.buffer();
        for (x, y, w, h) in bars {
            if !rect(&mut d, r.x + x * dot, r.y + y * dot, w * dot, h * dot) {
                return self.stop();
            }
        }
        self.code(&d.text, r, place.turn);
    }

    /// Where a code of this size goes, before it's turned. It can be larger than its box.
    fn anchored(&mut self, p: Place, w: f64, h: f64) -> Rect {
        let size = Rect { w, h, ..p.frame };
        let turned = p.turn.back(size);
        let dot = 720.0 / self.dpi;
        let printing = self.is_printing();
        // Rounded only once, from the exact box. A code as large as its box fills that.
        let start = |from: f64, room: f64, part: f64, (at, all): (f64, f64), size: f64| {
            let v = from + (room - size) * part;
            if (all - size).abs() < 1e-6 {
                at
            } else if printing {
                (v / dot + 0.5 + 1e-6).floor() * dot
            } else {
                v
            }
        };
        let (e, f) = (p.exact, p.frame);
        // Not on dots, so that the label's length is the same on screen and in print.
        let space = |all: f64, (exact, on_dots): (f64, f64), part: f64, size: f64| {
            let size = if (size - on_dots).abs() < 1e-6 {
                exact
            } else {
                size
            };
            (all + (exact - size) * part, size)
        };
        let across = space(e.x, (e.w, f.w), p.anchor.0, turned.w);
        let down = space(e.y, (e.h, f.h), p.anchor.1, turned.h);
        self.taken = Some(Rect {
            x: across.0,
            y: down.0,
            w: across.1,
            h: down.1,
        });
        Rect {
            x: start(e.x, e.w, p.anchor.0, (f.x, f.w), turned.w),
            y: start(e.y, e.h, p.anchor.1, (f.y, f.h), turned.h),
            ..size
        }
    }

    /// The side of a module, which is whole printer dots.
    fn module(&self, size: f64) -> f64 {
        let dot = 720.0 / self.dpi;
        (size / dot + 1e-6).floor().max(1.0) * dot
    }

    /// Modules of one width and height, `n` to a row, with some room clear beside and above them.
    fn matrix(
        &mut self,
        n: usize,
        dark: &[bool],
        (cell, high): (f64, f64),
        (beside, above): (f64, f64),
        place: Place,
    ) {
        let w = n as f64 * cell + 2.0 * beside;
        let h = (dark.len() / n) as f64 * high + 2.0 * above;
        let r = self.anchored(place, w, h);
        let mut d = self.buffer();
        for (i, row) in dark.chunks(n).enumerate() {
            let y = r.y + above + i as f64 * high;
            let mut at = 0;
            for run in row.chunk_by(|a, b| a == b) {
                let x = r.x + beside + at as f64 * cell;
                if run[0] && !rect(&mut d, x, y, run.len() as f64 * cell, high) {
                    return self.stop();
                }
                at += run.len();
            }
        }
        self.code(&d.text, r, place.turn);
    }

    /// The bars or modules of a code, on paper that hides what's behind it.
    fn code(&mut self, bars: &str, r: Rect, turn: Turn) {
        let (paper, ink) = (self.paper(), self.color(Color::BLACK));
        self.turned(turn, r, |c| {
            c.put(format_args!(
                "<rect x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\" fill=\"{paper}\"/>\
             <path shape-rendering=\"crispEdges\" fill=\"{ink}\" d=\"{bars}\"/>",
                r.x, r.y, r.w, r.h
            ))
        });
    }
}

/// What Brother puts in QR and DataMatrix codes for an FNC1 in the data.
const FNC1_IN_WORDS: &str = "[FNC1]";

/// The data of a barcode. A backslash and a digit or capital are a control character, two
/// backslashes are one, and `\a` is an FNC1. Any other pair is left out.
fn unescape<'a>(data: &'a str, fnc1: &str) -> Cow<'a, str> {
    if !data.contains('\\') {
        return data.into();
    }
    let mut out = String::with_capacity(data.len());
    let mut chars = data.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next() {
                None | Some('\\') => out.push('\\'),
                Some('a') => out.push_str(fnc1),
                Some(c @ '0'..='9') => out.push((c as u8 - b'0') as char),
                Some(c @ 'A'..='V') => out.push((c as u8 - b'A' + 10) as char),
                Some('W') => out.push('\u{7f}'),
                Some(_) => {}
            },
            _ => out.push(c),
        }
    }
    out.into()
}

impl Barcode {
    /// What it says when it's scanned, but for check digits.
    pub(crate) fn words(&self) -> String {
        let fnc1 = match self.protocol.as_str() {
            "QRCODE" | "DATAMATRIX" | "PDF417" => FNC1_IN_WORDS,
            _ => "",
        };
        unescape(&self.data, fnc1).into_owned()
    }
}

/// A character's number in Windows' set for Western Europe, or 26 if it isn't in there.
fn windows_1252(c: char) -> u16 {
    const FROM_128: [char; 32] = [
        '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž',
        '\u{8f}', '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}',
        'ž', 'Ÿ',
    ];
    match (u32::from(c), FROM_128.iter().position(|f| *f == c)) {
        (_, Some(i)) => 128 + i as u16,
        (n @ (0..=127 | 160..=255), _) => n as u16,
        _ => 26,
    }
}

/// Adds a box to a path. `false` if there's no room for it.
fn rect(d: &mut Limited, x: f64, y: f64, w: f64, h: f64) -> bool {
    write!(d, "M{x:.2} {y:.2}h{w:.2}v{h:.2}h-{w:.2}z").is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_match_p_touch_editor() {
        for (data, expected) in [
            ("no escapes", "no escapes"),
            ("a\\\\b", "a\\b"),
            ("a\\", "a\\"),
            ("a\\ab", "a[FNC1]b"),
            ("a\\0b\\9c", "a\0b\tc"),
            ("a\\Ab\\Vc\\Wd", "a\nb\u{1f}c\u{7f}d"),
            ("WIFI:S:my\\;net;;", "WIFI:S:mynet;;"),
            ("C:\\new\\x", "C:ew"),
            ("a\\\u{e9}b", "ab"),
        ] {
            assert_eq!(unescape(data, FNC1_IN_WORDS), expected, "{data}");
        }
    }

    #[test]
    fn letters_beyond_western_europe_are_replaced() {
        let of = |s: &str| s.chars().map(windows_1252).collect::<Vec<_>>();
        assert_eq!(
            of("A\u{e9}\u{20ac}\u{201c}\u{152}"),
            [65, 0xe9, 0x80, 0x93, 0x8c]
        );
        assert_eq!(of("\u{4e2d}"), [26]);
    }
}
