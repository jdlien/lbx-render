//! Text along a circle or an ellipse. Letters keep their shape and each turns by itself.

use crate::model::*;
use crate::svg::Canvas;
use crate::text::{Letter, Run, Scale, FULL};
use crate::warning::{Approximation, Missing, Warning};
use std::f64::consts::{FRAC_PI_2, PI, TAU};

/// How high a letter is taken to be, from its foot up, as a fraction of its size. The same for
/// every font.
const CELL: f64 = 0.86;
/// Letters take up this much more of the curve than they are wide.
const LOOSE: f64 = 1.0045;
/// All text sits a little back from where its range says, in degrees.
const BACK: f64 = 0.92;
/// Points the curve is measured at.
const POINTS: usize = 720;
/// Part of an ellipse, clockwise. Its angles are those of the circle it's squeezed from, in
/// radians from the top.
struct Curve {
    rx: f64,
    ry: f64,
    from: f64,
    step: f64,
    /// How long it is up to each point.
    length: Vec<f64>,
}

impl Curve {
    /// From one direction to another as seen from the middle, in degrees. `None` if it's too flat.
    fn new(rx: f64, ry: f64, from: f64, to: f64) -> Option<Self> {
        if rx < 1.0 || ry < 1.0 {
            return None;
        }
        let angle = |degrees: f64| {
            let seen = degrees.to_radians();
            let angle = (seen.sin() * ry).atan2(seen.cos() * rx);
            angle + TAU * ((seen - angle) / TAU).round()
        };
        let from = from.rem_euclid(360.0);
        let to = to.rem_euclid(360.0);
        let to = if to <= from { to + 360.0 } else { to };
        let (from, to) = (angle(from), angle(to));
        let step = (to - from) / POINTS as f64;
        let mut curve = Curve {
            rx,
            ry,
            from,
            step,
            length: vec![0.0],
        };
        let (mut at, mut last) = (0.0, curve.point(from));
        for i in 1..=POINTS {
            let next = curve.point(from + i as f64 * step);
            at += (next.0 - last.0).hypot(next.1 - last.1);
            curve.length.push(at);
            last = next;
        }
        Some(curve)
    }

    /// From the middle, to the right and up.
    fn point(&self, angle: f64) -> (f64, f64) {
        (self.rx * angle.sin(), self.ry * angle.cos())
    }

    fn whole(&self) -> f64 {
        self.length.last().copied().unwrap_or(0.0)
    }

    /// The angle this far along. Past an end it goes on at the same pace.
    fn angle(&self, at: f64) -> f64 {
        let i = self.length.partition_point(|l| *l < at).clamp(1, POINTS);
        let (a, b) = (self.length[i - 1], self.length[i]);
        let part = if b > a { (at - a) / (b - a) } else { 0.0 };
        self.from + (i as f64 - 1.0 + part) * self.step
    }

    /// Which way is straight out from there, in radians clockwise from the top.
    fn out(&self, angle: f64) -> f64 {
        (angle.sin() / self.rx).atan2(angle.cos() / self.ry)
    }
}

/// A letter, with the marks that belong to it.
struct Unit<'a> {
    run: &'a Run,
    letters: &'a [Letter],
}

impl Unit<'_> {
    fn advance(&self) -> f64 {
        self.letters.iter().map(|l| l.advance).sum()
    }
}

/// The letters of a text at some width: how much of the curve each takes, and the gap after it.
struct Widths {
    letters: Vec<f64>,
    gap: f64,
}

impl Widths {
    /// `char_space` is a percentage of the average width.
    fn new(units: &[Unit], char_space: f64, stretch: f64, dot: f64) -> Self {
        // Those of the font at the nearest whole number of printer dots. Wider or narrower ones
        // are cut down to whole units instead.
        let k = |run: &Run| (run.size(FULL) / dot).round().max(1.0) * dot / run.per_em;
        let width = |u: &Unit| {
            if stretch == 1.0 {
                (u.advance() * k(u.run)).round()
            } else {
                (u.advance() * u.run.size(FULL) * stretch / u.run.per_em).floor()
            }
        };
        let average = units.first().map_or(0.0, |u| u.run.average * k(u.run));
        Widths {
            letters: units.iter().map(|u| width(u) * LOOSE).collect(),
            gap: (average.round() * char_space / 100.0).trunc() * LOOSE,
        }
    }
    fn letters(&self) -> f64 {
        self.letters.iter().sum()
    }
    fn whole(&self) -> f64 {
        self.letters() + self.gap * (self.letters.len() as f64 - 1.0)
    }
}

impl Canvas<'_> {
    pub(crate) fn curved_text(&mut self, t: &CurvedText) {
        let (inner, outer) = (t.guide, t.outer);
        let Some(curve) = Curve::new(inner.w / 2.0 - 1.0, inner.h / 2.0 - 1.0, t.from, t.to) else {
            return self.not_drawn(Missing::CurvedText);
        };
        // Lines through or under it aren't drawn, and line breaks don't count.
        let style = TextStyle {
            underline: false,
            strikeout: false,
            ..t.style.clone()
        };
        let text: String = t.text.chars().filter(|c| !c.is_control()).collect();
        if text.is_empty() {
            return;
        }
        let runs = self.shape_apart(&style, &text);
        let shapes: Vec<Unit> = runs
            .iter()
            .flat_map(|run| {
                let units = run.letters.chunk_by(|a, b| a.cluster == b.cluster);
                units.map(move |letters| Unit { run, letters })
            })
            .collect();
        let Some(run) = runs.first() else {
            return;
        };

        let dot = 720.0 / self.dpi;
        // Too long, and its letters get narrower: by whole units of the average one's width.
        let room = curve.whole();
        let average = run.average * run.size(FULL) / run.per_em;
        let asked = t.char_width / 100.0;
        let mut stretch = asked;
        let mut widths = Widths::new(&shapes, t.char_space, stretch, dot);
        if widths.whole() > room && average > 0.0 {
            // A little above what fits, since every letter's width is cut down.
            let share = (room / widths.whole()).max(0.0);
            let mut units = (average * stretch * share * 1.1).ceil() + 1.0;
            while widths.whole() > room && units >= 1.0 {
                stretch = units / average;
                // Gaps shrink with them, unlike for letters that are meant to be narrow.
                let char_space = t.char_space * stretch / asked;
                widths = Widths::new(&shapes, char_space, stretch, dot);
                units -= (units * 0.01).floor().max(1.0);
            }
        }

        let round = |r: Rect| (r.w - r.h).abs() <= 0.01 * r.w.max(r.h);
        if stretch != 1.0 || !round(inner) || !round(outer) {
            self.warn(Warning::Approximate(Approximation::CurvedText));
        }

        let n = widths.letters.len() as f64;
        let (mut at, gap) = match t.horizontal {
            Horizontal::Left => (0.0, widths.gap),
            Horizontal::Center => ((room - widths.whole()) / 2.0, widths.gap),
            Horizontal::Right => (room - widths.whole(), widths.gap),
            // As much room before the first and after the last as between them.
            Horizontal::Justify | Horizontal::EqualLength => {
                let gap = (room - widths.letters()) / (n + 1.0);
                (gap, gap)
            }
        };

        let size = run.size(FULL);
        let (cell, off) = (CELL * size, t.offset / 100.0 * size);
        // How far up from the inner to the outer curve the letters are, and up their own cell.
        let part = match t.vertical {
            Vertical::Bottom => 0.0,
            Vertical::Center => 0.5,
            Vertical::Top => 1.0,
        };
        let (rx, ry) = (
            curve.rx + (outer.w / 2.0 - 1.0 - curve.rx) * part,
            curve.ry + (outer.h / 2.0 - 1.0 - curve.ry) * part,
        );
        let (cx, cy) = (inner.x + inner.w / 2.0, inner.y + inner.h / 2.0 - 1.0);
        let scale = Scale { size: 1.0, stretch };
        let order: Vec<usize> = if t.reversed {
            (0..shapes.len()).rev().collect()
        } else {
            (0..shapes.len()).collect()
        };
        self.on_curve = true;
        // Prints are half a dot higher, and half a dot back along the curve.
        let shift = if self.is_printing() { dot / 2.0 } else { 0.0 };
        for i in order {
            let (unit, w) = (&shapes[i], widths.letters[i]);
            let angle = curve.angle(at + w / 2.0) - BACK.to_radians();
            at += w + gap;
            let out = curve.out(angle);
            let (turn, foot) = match t.direction {
                Direction::Outward => (out, part * cell),
                Direction::Inward => (out + PI, (1.0 - part) * cell),
                Direction::Upright => (0.0, part * cell),
                Direction::Sideways => (FRAC_PI_2, part * cell),
            };
            let x = cx - shift * out.cos() + rx * angle.sin() + off * out.sin() - foot * turn.sin();
            let y = cy - shift * (1.0 + out.sin()) - ry * angle.cos() - off * out.cos()
                + foot * turn.cos();
            self.put(format_args!(
                "<g transform=\"translate({x:.2} {y:.2}) rotate({:.2})\">",
                turn.to_degrees()
            ));
            if self.is_full() {
                return;
            }
            let k = size * stretch / unit.run.per_em;
            let mut pen = -unit.advance() / 2.0;
            let each = unit.letters.iter().map(|l| {
                pen += l.advance;
                (pen - l.advance + l.shift) * k
            });
            let x: Vec<f64> = each.collect();
            self.run(unit.run, unit.letters, &x, 0.0, scale);
            self.end_group();
        }
        self.on_curve = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curves_go_clockwise_from_the_top() {
        let quarter = Curve::new(100.0, 100.0, 0.0, 90.0).unwrap();
        assert!((quarter.whole() - 157.08).abs() < 0.01);
        let (x, y) = quarter.point(quarter.angle(quarter.whole()));
        assert!((x - 100.0).abs() < 0.01 && y.abs() < 0.01);

        // Over the top, and all the way round.
        let over = Curve::new(100.0, 100.0, 230.0, 140.0).unwrap();
        assert!((over.whole() / 100.0 - 270f64.to_radians()).abs() < 0.001);
        let all = Curve::new(100.0, 100.0, 10.0, 10.0).unwrap();
        assert!((all.whole() / 100.0 - 360f64.to_radians()).abs() < 0.001);
    }

    #[test]
    fn directions_are_seen_from_the_middle_of_an_ellipse() {
        let flat = Curve::new(200.0, 100.0, 45.0, 225.0).unwrap();
        let (x, y) = flat.point(flat.angle(0.0));
        assert!((x - y).abs() < 0.01 && x > 0.0);
        let (x, y) = flat.point(flat.angle(flat.whole()));
        assert!((x - y).abs() < 0.01 && x < 0.0);
    }
}
