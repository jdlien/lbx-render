//! The words on a label, in the order somebody would read them.

use crate::date::DateTime;
use crate::model::*;

/// The words of one object. See [`Label::texts`].
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Words {
    /// As the file has them, with a `\n` for each line break. Breaks that only come from wrapping
    /// aren't in there.
    pub text: String,
    pub source: Source,
    /// Where the object is.
    pub frame: Rect,
}

/// What kind of object words come from.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Source {
    /// Ordinary text, in a table or not.
    Text,
    /// Text along a curve.
    Curved,
    /// A date or a time.
    Date,
    /// What a barcode says when it's scanned. `protocol` is Brother's name for its kind, such as
    /// `QRCODE`.
    Barcode { protocol: String },
}

/// How much two frames may overlap and still count as one after the other, as a share of each.
const OVERLAP: f64 = 0.2;
/// Labels with more objects than this, or arranged more intricately, are read from top to bottom.
const MOST: usize = 500;
const DEEPEST: usize = 24;

impl Label {
    /// The words on the label: rows from top to bottom, and each from left to right. Things without
    /// words are left out.
    ///
    /// Dates that are to show when they're printed show `now`, or without it, when the label was
    /// saved.
    pub fn texts(&self, now: Option<DateTime>) -> Vec<Words> {
        let mut words = vec![];
        collect(&self.objects, now, &mut words);
        let mut ordered = Vec::with_capacity(words.len());
        read(words, 0, &mut ordered);
        ordered
    }
}

fn collect(objects: &[Object], now: Option<DateTime>, out: &mut Vec<Words>) {
    for o in objects {
        let (source, text) = match &o.kind {
            Kind::Group(inner) => {
                collect(inner, now, out);
                continue;
            }
            Kind::Text(t) => (
                Source::Text,
                t.runs.iter().map(|(_, s)| s.as_str()).collect(),
            ),
            Kind::Curved(t) => (Source::Curved, t.text.clone()),
            Kind::Date(d) => (Source::Date, d.text(now)),
            Kind::Barcode(b) => {
                let protocol = b.protocol.clone();
                (Source::Barcode { protocol }, b.words())
            }
            _ => continue,
        };
        if !text.trim().is_empty() {
            out.push(Words {
                text,
                source,
                frame: o.frame,
            });
        }
    }
}

/// Cuts the label into rows, those into columns, those into rows again, and so on.
fn read(mut words: Vec<Words>, depth: usize, out: &mut Vec<Words>) {
    if words.len() > 1 && words.len() <= MOST && depth < DEEPEST {
        let down = |r: &Rect| (r.y, r.h);
        let across = |r: &Rect| (r.x, r.w);
        for side in [down as fn(&Rect) -> (f64, f64), across] {
            words = match split(words, side) {
                Ok(parts) => {
                    for part in parts {
                        read(part, depth + 1, out);
                    }
                    return;
                }
                Err(all) => all,
            };
        }
    }
    words.sort_by(|a, b| {
        let (a, b) = (a.frame, b.frame);
        a.y.total_cmp(&b.y).then(a.x.total_cmp(&b.x))
    });
    out.append(&mut words);
}

/// Parts with nothing across the gaps between them, if there are any gaps.
fn split(
    mut words: Vec<Words>,
    side: fn(&Rect) -> (f64, f64),
) -> Result<Vec<Vec<Words>>, Vec<Words>> {
    let ends = |w: &Words| {
        let (from, size) = side(&w.frame);
        (from + size * OVERLAP, from + size * (1.0 - OVERLAP))
    };
    words.sort_by(|a, b| ends(a).0.total_cmp(&ends(b).0));
    let mut end = f64::NEG_INFINITY;
    let mut starts = vec![];
    for (i, w) in words.iter().enumerate() {
        let (from, to) = ends(w);
        if from >= end {
            starts.push(i);
        }
        end = end.max(to);
    }
    if starts.len() < 2 {
        return Err(words);
    }
    let mut parts = vec![];
    for start in starts.into_iter().rev() {
        parts.push(words.split_off(start));
    }
    parts.reverse();
    Ok(parts)
}
