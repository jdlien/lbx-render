//! How long a label with an automatic length is.

use crate::limits::MIN_PAPER;
use crate::model::*;

/// The longest one, for most printers.
pub(crate) const METRE: f64 = 28346.0;
/// How far a label without anything on it goes, before its end margin: an inch.
const EMPTY: f64 = 720.0;

impl Paper {
    /// The paper with its real length, given the space each object takes.
    ///
    /// It ends one margin after the last object. If the first one starts later than the start
    /// margin, the same gap comes again at the end. Only what reaches the printable area counts.
    pub(crate) fn fitted(&self, objects: &[Rect], dpi: f64) -> Paper {
        let shortest = crate::printer::shortest(self.printer.as_deref());
        let (true, Some(shortest)) = (self.auto_length, shortest) else {
            return self.clone();
        };
        let p = self.printable;
        // Along the tape, and across it.
        let (saved, start, end, side) = if self.landscape {
            (self.width, p.x, self.width - p.x - p.w, (p.y, p.y + p.h))
        } else {
            (self.height, p.y, self.height - p.y - p.h, (p.x, p.x + p.w))
        };
        let (start, end) = (start.trunc(), end.max(0.0).trunc());
        let dot = 720.0 / dpi;
        let longest = ((METRE / dot + 1e-6).floor() * dot).max(saved);

        let spans = objects.iter().filter_map(|r| {
            let (along, across) = ((r.x, r.w), (r.y, r.h));
            let (along, across) = if self.landscape {
                (along, across)
            } else {
                (across, along)
            };
            let ((from, to), (low, high)) = (whole(along), whole(across));
            let counts = from < to
                && low < high
                && high > side.0
                && low < side.1
                && to > start
                && from < longest - end;
            counts.then_some((from, to))
        });
        let content = spans.reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)));
        let length = match content {
            Some((first, last)) => last + (first - start).max(0.0) + end,
            None => EMPTY + end,
        };
        // Negative margins can take away more than there is.
        let length = length.max(shortest).min(longest).max(MIN_PAPER);

        let mut paper = self.clone();
        let room = (length - start - end).max(0.0);
        if self.landscape {
            (paper.width, paper.printable.w) = (length, room);
        } else {
            (paper.height, paper.printable.h) = (length, room);
        }
        paper
    }
}

/// Both ends of something, in whole units.
fn whole((from, size): (f64, f64)) -> (f64, f64) {
    let (from, size) = (from.trunc(), size.trunc());
    (from.min(from + size), from.max(from + size))
}
