//! P-touch Editor's own drawings: fancy borders and clipart. Read from its files, where it's
//! installed.

use crate::limits::{MAX_DRAWING_PARTS, MAX_RANGES};
use crate::model::Rect;
use crate::svg::Limited;
use std::fmt::Write as _;

/// P-touch Editor's files, as they're called on the Mac, with the numbers of the same resources in its
/// DLL on Windows. For clipart that's the number labels have for the set, too. No other name is ever
/// asked for.
pub(crate) const FILES: [(&str, u32); 47] = [
    ("mkpict01.rom", 201),
    ("mkpict02.rom", 202),
    ("mkpict03.rom", 203),
    ("Frame45.rom", 204),
    ("clip.rom", 205),
    ("Ilarm267.rom", 206),
    ("Ilasm265.rom", 207),
    ("ILBUM271.rom", 208),
    ("Ilhom243.rom", 209),
    ("Illam269.rom", 210),
    ("ILOFM241.rom", 211),
    ("ILSPM247.rom", 212),
    ("Iltrm249.rom", 213),
    ("Ilvim273.rom", 214),
    ("Ilwem275.rom", 215),
    ("Ilanm251.rom", 216),
    ("Ilbim253.rom", 217),
    ("ILEVM245.rom", 218),
    ("Ilfim255.rom", 219),
    ("ILFOM261.rom", 220),
    ("Ilinm257.rom", 221),
    ("Ilplm259.rom", 222),
    ("Iltom263.rom", 223),
    ("ILHUM279.rom", 224),
    ("ILSTM281.rom", 225),
    ("Iltym277.rom", 226),
    ("Tppro296.rom", 227),
    ("Tpsta297.rom", 228),
    ("Kkrem293.rom", 229),
    ("PT4_ADD.rom", 230),
    ("PT4_KIGOU.rom", 231),
    ("PT4_KIGOU2.rom", 232),
    ("Electrical.rom", 233),
    ("AudioVisual.rom", 234),
    ("Frame50.rom", 300),
    ("Frame53.rom", 301),
    ("FrameEmb.rom", 302),
    ("PtBrush.bmp", 3000),
    ("PtBrush360.bmp", 3001),
    ("FrmThick.bmp", 17400),
    ("FrmThic2.bmp", 17401),
    ("FrmThin2.bmp", 17402),
    ("FrmThin.bmp", 17403),
    ("FrmHorz16.bmp", 17406),
    ("FrmHorz32.bmp", 17407),
    ("PtcDingbats2.otf", 23950),
    ("PtcDingbats3.otf", 23951),
];

/// The file a set of clipart is in.
pub(crate) fn clipart_file(category: u32) -> Option<&'static str> {
    let mut clipart = FILES.iter().filter(|(_, id)| (205..=234).contains(id));
    clipart.find(|(_, id)| *id == category).map(|f| f.0)
}

/// A piece of an outline, in the drawing's own coordinates with y up.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Part {
    Start([f64; 2]),
    Line([f64; 2]),
    Curve([[f64; 2]; 3]),
}

/// Outlines to fill in one colour, over the layers before it.
#[derive(Debug, PartialEq)]
pub(crate) struct Layer {
    /// White, to cover up what's below.
    pub white: bool,
    parts: Vec<Part>,
}

impl Layer {
    /// As the data of an SVG path. If it doesn't fit, `out` knows.
    pub fn write(&self, out: &mut Limited, place: impl Fn([f64; 2]) -> [f64; 2]) {
        let place = |p| place(p).map(|v| (v * 100.0).round() / 100.0);
        for part in &self.parts {
            let done = match part {
                Part::Start(p) => {
                    let [x, y] = place(*p);
                    write!(out, "M{x} {y}")
                }
                Part::Line(p) => {
                    let [x, y] = place(*p);
                    write!(out, "L{x} {y}")
                }
                Part::Curve(p) => {
                    let [a, b, c] = p.map(place);
                    write!(
                        out,
                        "C{} {} {} {} {} {}",
                        a[0], a[1], b[0], b[1], c[0], c[1]
                    )
                }
            };
            if done.is_err() {
                return;
            }
        }
    }
}

/// A border or a piece of clipart as its file has it.
#[derive(Debug, PartialEq)]
pub(crate) struct Drawing {
    /// Where its bottom left corner is, from the start of the line.
    pub origin: [f64; 2],
    pub width: f64,
    pub height: f64,
    /// Never empty.
    pub layers: Vec<Layer>,
}

impl Drawing {
    /// Reads one drawing out of a `BRF1` file, by number. `None` if it isn't there, or uses
    /// something unknown.
    pub fn read(file: &[u8], number: u32) -> Option<Drawing> {
        let word = |at: usize| Some(u16::from_be_bytes(file.get(at..at + 2)?.try_into().ok()?));
        let long = |at: usize| Some(u32::from_be_bytes(file.get(at..at + 4)?.try_into().ok()?));
        if file.get(..4)? != b"BRF1" {
            return None;
        }
        // Ranges of numbers: the first and last, where the first is in the list of offsets, and
        // where the drawings start that those are from.
        let (ranges, count) = (long(0x18)? as usize, usize::from(word(0x1c)?));
        let (index, start) = (0..count.min(MAX_RANGES)).find_map(|i| {
            let at = ranges.checked_add(12 * i)?;
            let (first, last) = (u32::from(word(at)?), u32::from(word(at + 2)?));
            let place = number.checked_sub(first).filter(|_| number <= last)?;
            Some((u32::from(word(at + 4)?) + place, long(at + 8)?))
        })?;
        let offset = word((long(0x20)? as usize).checked_add(2 * index as usize)?)?;
        if offset == 0 {
            return None;
        }
        let data = file.get((start as usize).checked_add(2 * usize::from(offset))?..)?;

        let flags = *data.first()?;
        // The box: left, right, bottom and top.
        let (edges, mut at) = if flags & 0x40 != 0 {
            let edge = |i: usize| {
                let two = data.get(1 + 2 * i..3 + 2 * i)?;
                Some(f64::from(i16::from_be_bytes(two.try_into().ok()?)))
            };
            ([edge(0)?, edge(1)?, edge(2)?, edge(3)?], 9)
        } else {
            let mut nibbles = Nibbles { data, at: 2 };
            let mut edge = || {
                let v = nibbles.take(3)? as i32;
                Some(f64::from(if v > 0x7ff { v - 0x1000 } else { v }))
            };
            ([edge()?, edge()?, edge()?, edge()?], 7)
        };
        at += if flags & 1 != 0 { 2 } else { 0 };
        at += if flags & 8 != 0 { 4 } else { 0 };
        let split = u16::from_be_bytes(data.get(at..at + 2)?.try_into().ok()?);
        let numbers = data.get(usize::from(split & 0x3fff)..)?;
        let mut pen = Pencil {
            codes: Nibbles {
                data,
                at: (at + 2) * 2,
            },
            numbers: Nibbles {
                data: numbers,
                at: 0,
            },
            packed: match split >> 14 {
                0 => false,
                1 => true,
                _ => return None,
            },
            at: [0.0; 2],
            layers: vec![],
            parts: 0,
        };
        pen.draw()?;
        let (width, height) = (edges[1] - edges[0], edges[3] - edges[2]);
        let something = width > 0.0 && height > 0.0 && !pen.layers.is_empty();
        something.then_some(Drawing {
            origin: [edges[0], edges[2]],
            width,
            height,
            layers: pen.layers,
        })
    }

    /// Where a point of it goes in a box. In a box that's longer than the drawing, both halves can
    /// keep their shape while only the middle stretches.
    pub fn fit(&self, [x, y]: [f64; 2], r: Rect, stretch_middle: bool) -> [f64; 2] {
        let scale = r.h / self.height;
        let x = match stretch_middle && r.w > self.width * scale {
            true if x < self.width / 2.0 => r.x + x * scale,
            true => r.x + r.w - (self.width - x) * scale,
            false => r.x + x * r.w / self.width,
        };
        [x, r.y + r.h - y * scale]
    }
}

/// Reads half bytes.
struct Nibbles<'a> {
    data: &'a [u8],
    /// In half bytes.
    at: usize,
}

impl Nibbles<'_> {
    fn next(&mut self) -> Option<u32> {
        let byte = *self.data.get(self.at / 2)?;
        self.at += 1;
        Some(u32::from(if self.at % 2 == 1 {
            byte >> 4
        } else {
            byte & 15
        }))
    }
    /// So many of them as one number.
    fn take(&mut self, n: usize) -> Option<u32> {
        (0..n).try_fold(0, |v, _| Some(v << 4 | self.next()?))
    }
}

/// Follows the drawing codes. They and their numbers are stored apart.
struct Pencil<'a> {
    codes: Nibbles<'a>,
    numbers: Nibbles<'a>,
    /// Numbers of half bytes, not whole ones.
    packed: bool,
    at: [f64; 2],
    layers: Vec<Layer>,
    /// In all layers together.
    parts: usize,
}

impl Pencil<'_> {
    fn draw(&mut self) -> Option<()> {
        loop {
            match self.codes.next()? {
                0 => return Some(()),
                1 => {
                    let by = [self.number()?, self.number()?];
                    self.start(by)?;
                }
                2 => {
                    let y = self.number()?;
                    self.line([0.0, y])?;
                }
                3 => {
                    let x = self.number()?;
                    self.line([x, 0.0])?;
                }
                // Slanted lines. The second number is how much longer the other side is.
                code @ 4..=7 => {
                    let a = self.number()?;
                    let b = a + self.number()?;
                    self.line(match code {
                        4 => [a, b],
                        5 => [a, -b],
                        6 => [b, a],
                        _ => [-b, a],
                    })?;
                }
                8 => self.smooth(&[])?,
                9 => self.smooth(&[0, 5])?,
                10 => self.smooth(&[1, 4])?,
                // Lines up or down and across by turns.
                code @ (11 | 12) => {
                    let n = self.codes.next()? + 2;
                    for i in 0..n {
                        let v = self.number()?;
                        let down = (code == 11) == (i % 2 == 0);
                        self.line(if down { [0.0, v] } else { [v, 0.0] })?;
                    }
                }
                13 => match self.codes.next()? {
                    0 => self.smooth(&[4])?,
                    1 => self.smooth(&[5])?,
                    2 => self.smooth(&[0])?,
                    3 => self.smooth(&[1])?,
                    4 => self.curve(&[4])?,
                    5 => self.curve(&[5])?,
                    6 => self.curve(&[0])?,
                    7 => self.curve(&[1])?,
                    8 => self.curve(&[0, 5])?,
                    9 => self.curve(&[1, 4])?,
                    10 => self.curve(&[])?,
                    11 => {
                        let y = self.number()?;
                        self.start([0.0, y])?;
                    }
                    12 => {
                        let x = self.number()?;
                        self.start([x, 0.0])?;
                    }
                    // Changes nothing that shows.
                    13 => {}
                    14 | 15 => self.skip(1)?,
                    _ => return None,
                },
                14 => match self.codes.next()? {
                    // Help for sharpening small letters. These don't show.
                    0..=11 => {
                        let n = self.codes.take(2)? as usize;
                        self.skip((2 * n).checked_sub(1)?)?;
                    }
                    12 | 13 => self.boxes(1, 1)?,
                    _ => return None,
                },
                15 => match self.codes.next()? {
                    0 => match self.codes.next()? {
                        0 | 1 => self.boxes(1, 2)?,
                        2 | 3 => self.boxes(1, 3)?,
                        4 | 5 => self.boxes(2, 1)?,
                        6 | 7 => self.boxes(3, 1)?,
                        8 | 9 => self.boxes(2, 2)?,
                        // Only seen at the end of a border, and doesn't show.
                        10 | 13 => return Some(()),
                        _ => return None,
                    },
                    // More that doesn't show.
                    1 => match self.codes.next()? {
                        0 | 1 => self.skip(3)?,
                        2 => {
                            self.codes.take(2)?;
                        }
                        _ => return None,
                    },
                    // The end of a layer, and the start of one with its colour.
                    2 => match self.codes.next()? {
                        8 => {}
                        9 => {
                            // A few use other colours, which come out as ink.
                            let white = self.number()? as i64 == 0xff_ffff;
                            self.layers.push(Layer {
                                white,
                                parts: vec![],
                            });
                        }
                        _ => return None,
                    },
                    _ => return None,
                },
                _ => return None,
            }
        }
    }

    fn skip(&mut self, numbers: usize) -> Option<()> {
        (0..numbers).try_for_each(|_| self.number().map(|_| ()))
    }
    fn step(&mut self, by: [f64; 2]) -> [f64; 2] {
        self.at = [self.at[0] + by[0], self.at[1] + by[1]];
        self.at
    }
    /// Adds to the last layer. The first one needn't be announced.
    fn push(&mut self, part: Part) -> Option<()> {
        self.parts += 1;
        if self.parts > MAX_DRAWING_PARTS {
            return None;
        }
        if self.layers.is_empty() {
            self.layers.push(Layer {
                white: false,
                parts: vec![],
            });
        }
        self.layers.last_mut()?.parts.push(part);
        Some(())
    }
    /// `None` if there's no outline to go on with.
    fn started(&self) -> Option<()> {
        self.layers.last()?.parts.last().map(|_| ())
    }
    fn start(&mut self, by: [f64; 2]) -> Option<()> {
        let p = self.step(by);
        self.push(Part::Start(p))
    }
    fn line(&mut self, by: [f64; 2]) -> Option<()> {
        self.started()?;
        let p = self.step(by);
        self.push(Part::Line(p))
    }
    /// A curve through three steps of x and y. Those listed are zero and not stored.
    fn curve(&mut self, zero: &[usize]) -> Option<()> {
        self.curve_by(zero, false)
    }
    /// The same, with each step stored as its difference from the one before.
    fn smooth(&mut self, zero: &[usize]) -> Option<()> {
        self.curve_by(zero, true)
    }
    fn curve_by(&mut self, zero: &[usize], differences: bool) -> Option<()> {
        self.started()?;
        let mut steps = [0.0; 6];
        let mut last = [0.0; 2];
        for i in (0..6).filter(|i| !zero.contains(i)) {
            steps[i] = self.number()?;
            if differences {
                steps[i] += last[i % 2];
                last[i % 2] = steps[i];
            }
        }
        let points = [0, 2, 4].map(|i| self.step([steps[i], steps[i + 1]]));
        self.push(Part::Curve(points))
    }
    /// Rectangles in rows and columns. The pencil stays where it was.
    fn boxes(&mut self, down: usize, across: usize) -> Option<()> {
        let mut edge = [self.at[0] + self.number()?, self.at[1] + self.number()?];
        let mut sides = |axis: usize, n: usize| {
            let mut list = vec![];
            for i in 0..n {
                let from = edge[axis];
                edge[axis] += self.number()?;
                list.push((from, edge[axis]));
                if i + 1 < n {
                    edge[axis] += self.number()?;
                }
            }
            Some(list)
        };
        let rows = sides(1, down)?;
        let columns = sides(0, across)?;
        for (bottom, top) in rows {
            for &(left, right) in &columns {
                self.push(Part::Start([left, bottom]))?;
                for corner in [[right, bottom], [right, top], [left, top], [left, bottom]] {
                    self.push(Part::Line(corner))?;
                }
            }
        }
        Some(())
    }

    /// The next number. Small ones take less room, in one of two ways.
    fn number(&mut self) -> Option<f64> {
        let n = &mut self.numbers;
        // Half of a range counts up to the smallest negative number, the rest from the positive.
        let split = |v: u32, half: i64, least: i64| {
            let v = i64::from(v) - half;
            if v < 0 {
                v - least + 1
            } else {
                v + least
            }
        };
        let whole = |n: &mut Nibbles| Some(i64::from(n.take(8)? as i32));
        let v = if self.packed {
            match n.next()? {
                v @ 0..=10 => i64::from(v) - 5,
                v @ 11..=14 => split((v - 11) << 4 | n.next()?, 32, 6),
                _ => match n.next()? {
                    v @ 0..=11 => split(v << 4 | n.next()?, 96, 38),
                    v @ 12..=14 => split((v - 12) << 8 | n.take(2)?, 384, 134),
                    _ => match n.next()? {
                        15 => whole(n)?,
                        v => split(v << 8 | n.take(2)?, 1920, 518),
                    },
                },
            }
        } else {
            match n.take(2)? {
                v @ 0..=0xef => i64::from(v) - 0x78,
                v @ 0xf0..=0xfc => i64::from((v & 15) << 8 | n.take(2)?) - 0x680,
                0xfd => i64::from(n.take(4)?) - 0x10000,
                0xfe => i64::from(n.take(4)?),
                _ => whole(n)?,
            }
        };
        Some(v as f64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file made here, with one drawing 100 by 50 from these codes and numbers.
    fn file(codes: &[u8], packed: bool, numbers: &[u8]) -> Vec<u8> {
        let mut f = b"BRF1".to_vec();
        f.resize(0x18, 0);
        f.extend(0x24u32.to_be_bytes());
        f.extend([0, 1, 0, 0]);
        f.extend(0x30u32.to_be_bytes());
        // Only number 7, first in the list, from offsets that count from 0x32.
        f.extend([0, 7, 0, 7, 0, 0, 0, 0]);
        f.extend(0x32u32.to_be_bytes());
        f.extend([0, 2]);
        f.extend(b"test");
        f.extend([0x40, 0, 0, 0, 100, 0, 0, 0, 50]);
        let start = (11 + codes.len() as u16) | (u16::from(packed) << 14);
        f.extend(start.to_be_bytes());
        f.extend(codes);
        f.extend(numbers);
        f
    }

    fn numbers(data: &[u8], packed: bool, n: usize) -> Vec<f64> {
        let mut pen = Pencil {
            codes: Nibbles { data: &[], at: 0 },
            numbers: Nibbles { data, at: 0 },
            packed,
            at: [0.0; 2],
            layers: vec![],
            parts: 0,
        };
        (0..n).map(|_| pen.number().unwrap()).collect()
    }

    #[test]
    fn numbers_of_every_length() {
        let bytes = [
            0x78, 0x00, 0xef, 0xf6, 0x80, 0xfd, 0xff, 0xfe, 0xfe, 0x00, 0x09, 0xff, 0, 1, 0, 0,
        ];
        assert_eq!(
            numbers(&bytes, false, 7),
            [0.0, -120.0, 119.0, 0.0, -2.0, 9.0, 65536.0]
        );
        // 0, 5 and 10; cf, d0; f5f, f60; fd7f, fd80; ff77f, ff780; fff and a whole number.
        let bytes = [
            0x05, 0xac, 0xfd, 0x0f, 0x5f, 0xf6, 0x0f, 0xd7, 0xff, 0xd8, 0x0f, 0xf7, 0x7f, 0xff,
            0x78, 0x0f, 0xff, 0xff, 0xff, 0xff, 0xfe,
        ];
        let expected = [
            -5.0, 0.0, 5.0, -6.0, 6.0, -38.0, 38.0, -134.0, 134.0, -518.0, 518.0, -2.0,
        ];
        assert_eq!(numbers(&bytes, true, 12), expected);
    }

    #[test]
    fn a_border_is_read_and_fitted() {
        // Start at 10,10, then up and across by turns, a slanted line, and a box around it all.
        let codes = [0x1b, 0x04, 0xec, 0x00];
        let n = |v: i32| (v + 0x78) as u8;
        let data = [10, 10, 20, 70, 5, 3, -85, -38, 50, 100].map(n);
        let drawing = Drawing::read(&file(&codes, false, &data), 7).unwrap();
        assert_eq!((drawing.width, drawing.height), (100.0, 50.0));
        assert_eq!(
            drawing.layers[0].parts[..4],
            [
                Part::Start([10.0, 10.0]),
                Part::Line([10.0, 30.0]),
                Part::Line([80.0, 30.0]),
                Part::Line([85.0, 38.0]),
            ]
        );
        assert_eq!(drawing.layers[0].parts[6], Part::Line([100.0, 50.0]));
        let fitted = |stretch| {
            let mut out = Limited::new(1000);
            let r = Rect {
                x: 0.0,
                y: 0.0,
                w: 400.0,
                h: 100.0,
            };
            drawing.layers[0].write(&mut out, |p| drawing.fit(p, r, stretch));
            out.text
        };
        // Twice as high, so the ends keep twice their width and the middle takes the rest.
        assert!(fitted(true).starts_with("M20 80L20 40L360 40L370 24"));
        assert!(fitted(false).starts_with("M40 80L40 40L320 40L340 24"));
    }

    #[test]
    fn broken_files_are_refused() {
        let good = file(&[0x1b, 0x00], false, &[0x79; 4]);
        assert!(Drawing::read(&good, 7).is_some());
        assert!(Drawing::read(&good, 8).is_none());
        assert!(Drawing::read(&good, u32::MAX).is_none());
        for n in 0..good.len() {
            assert!(Drawing::read(&good[..n], 7).is_none(), "{n}");
        }
        // No line without a start, no unknown codes, no end to the numbers.
        for codes in [[0x20, 0x00], [0x1f, 0x50], [0x1c, 0xf0]] {
            assert!(Drawing::read(&file(&codes, false, &[0x79; 4]), 7).is_none());
        }
        // Anything else mustn't panic.
        let mut seed = 1u64;
        for _ in 0..20_000 {
            let mut bytes = [0; 64];
            for b in &mut bytes {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
                *b = (seed >> 56) as u8;
            }
            let (codes, data) = bytes.split_at(20);
            let _ = Drawing::read(&file(codes, seed & 1 == 0, data), 7);
        }
    }
}
