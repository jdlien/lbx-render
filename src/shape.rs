//! Rectangles, ellipses and lines.

use crate::model::*;
use crate::svg::{pen_width, Canvas};
use crate::warning::{Approximation, Warning};
use std::borrow::Cow;
use std::fmt::Write as _;

impl Canvas<'_> {
    pub(crate) fn shape(&mut self, o: &Object) {
        let fill = match &o.kind {
            Kind::Line { closed: false, .. } => None,
            _ => self.paint(o.fill, o.inverted, o.frame),
        };
        let (kind, heads) = self.arrowheads(o);
        // How long it is, and how much longer than what it covers across or down, whichever is
        // more. That's how dashes are measured on slanted lines.
        let (length, slant) = match &*kind {
            Kind::Line { points, .. } => {
                let steps = points
                    .windows(2)
                    .map(|p| (p[1].0 - p[0].0, p[1].1 - p[0].1));
                let (length, along) = steps.fold((0.0, 0.0), |(length, along), (x, y)| {
                    (length + x.hypot(y), along + x.abs().max(y.abs()))
                });
                (length, if along > 0.0 { length / along } else { 1.0 })
            }
            _ => (2.0 * (o.frame.w + o.frame.h), 1.0),
        };
        let round = matches!(
            *kind,
            Kind::Line {
                square_ends: false,
                ..
            }
        );
        let (line, inset) = self.stroke(o.pen, o.inverted, length, slant, round);
        let style = format!("fill=\"{}\"{line}", fill.as_deref().unwrap_or("none"));
        let (x, y) = (o.frame.x + inset, o.frame.y + inset);
        let (w, h) = (
            (o.frame.w - 2.0 * inset).max(0.0),
            (o.frame.h - 2.0 * inset).max(0.0),
        );
        match &*kind {
            Kind::Rectangle { rx, ry } => self.put(format_args!(
                "<rect x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\" rx=\"{rx}\" ry=\"{ry}\" {style}/>"
            )),
            Kind::Ellipse => {
                let (rx, ry) = (w / 2.0, h / 2.0);
                self.put(format_args!("<ellipse cx=\"{}\" cy=\"{}\" rx=\"{rx}\" ry=\"{ry}\" {style}/>", x + rx, y + ry));
            }
            Kind::Line { points, closed, square_ends, .. } => {
                let list: Vec<String> = points.iter().map(|(x, y)| format!("{x},{y}")).collect();
                let tag = if *closed { "polygon" } else { "polyline" };
                let cap = if *square_ends { "butt" } else { "round" };
                self.put(format_args!("<{tag} points=\"{}\" stroke-linecap=\"{cap}\" stroke-linejoin=\"round\" {style}/>{heads}", list.join(" ")));
            }
            _ => {}
        }
    }

    /// The heads of a line, and the line without what they cover.
    fn arrowheads<'o>(&mut self, o: &'o Object) -> (Cow<'o, Kind>, String) {
        let kind = Cow::Borrowed(&o.kind);
        let (Kind::Line { points, arrows, .. }, Some(pen)) = (&o.kind, o.pen) else {
            return (kind, String::new());
        };
        if *arrows == (0, 0) {
            return (kind, String::new());
        }
        let [a, b] = points[..] else {
            self.warn(Warning::Approximate(Approximation::Arrowheads));
            return (kind, String::new());
        };
        // Longer by a step for every four units of the line's width.
        let steps = (pen_width(pen.width, self.dpi) / 4.0).floor();
        let long = |size: u8| match size {
            1 => (30.0 + 4.5 * steps).floor(),
            2 => (40.0 + 5.5 * steps).floor(),
            3 => (50.0 + 7.0 * steps).floor(),
            _ => 0.0,
        };
        let whole = (b.0 - a.0).hypot(b.1 - a.1);
        if whole <= 0.0 {
            return (kind, String::new());
        }
        let (x, y) = ((b.0 - a.0) / whole, (b.1 - a.1) / whole);
        let along = |p: (f64, f64), by: f64| (p.0 + x * by, p.1 + y * by);
        let ink = self.pen_color(pen.color, o.inverted);
        let mut heads = String::new();
        // As wide as it's long, with its tip at the end of the line.
        for (tip, back) in [(a, long(arrows.0)), (b, -long(arrows.1))] {
            if back != 0.0 {
                let base = along(tip, back);
                let (i, j) = (-y * back / 2.0, x * back / 2.0);
                let _ = write!(
                    heads,
                    "<path fill=\"{ink}\" d=\"M{:.2} {:.2}L{:.2} {:.2}L{:.2} {:.2}z\"/>",
                    tip.0,
                    tip.1,
                    base.0 + i,
                    base.1 + j,
                    base.0 - i,
                    base.1 - j
                );
            }
        }
        // The line goes a tenth of the way into them.
        let mut line = o.kind.clone();
        if let Kind::Line { points, .. } = &mut line {
            let ends = (0.9 * long(arrows.0), 0.9 * long(arrows.1));
            *points = vec![along(a, ends.0), along(b, -ends.1)];
        }
        (Cow::Owned(line), heads)
    }
}
