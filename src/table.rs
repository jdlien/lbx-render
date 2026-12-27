//! Tables: a grid of lines, and cells with a fill. Their text is stored as objects of its own.

use crate::model::*;
use crate::svg::{pen_width, Canvas};
use crate::warning::Missing;
use std::fmt::Write as _;

impl Canvas<'_> {
    pub(crate) fn table(&mut self, t: &Table, pen: Option<Pen>, r: Rect) {
        let width = pen_width(t.line, self.dpi);
        // The outer lines stay inside the box, and the others keep their share of what's left.
        let place = |lines: &[f64], start: f64, size: f64| -> Option<Vec<f64>> {
            let (first, last) = (*lines.first()?, *lines.last()?);
            let scale = (size - width) / (last - first);
            let ordered = lines.windows(2).all(|p| p[0] <= p[1]);
            (scale.is_finite() && scale >= 0.0 && ordered).then(|| {
                let at = |v: &f64| start + width / 2.0 + (v - first) * scale;
                lines.iter().map(at).collect()
            })
        };
        let (Some(xs), Some(ys)) = (place(&t.columns, r.x, r.w), place(&t.rows, r.y, r.h)) else {
            return self.not_drawn(Missing::Table);
        };
        let (across, down) = (xs.len() - 1, ys.len() - 1);

        // Which pieces of the lines are missing, because a cell reaches past them.
        let mut upright = vec![false; (across + 1) * down];
        let mut level = vec![false; (down + 1) * across];
        // Cells that overlap could take forever.
        let mut left = 2 * across * down;
        for c in &t.cells {
            let columns = c.column.min(across)..c.column.saturating_add(c.across).min(across);
            let rows = c.row.min(down)..c.row.saturating_add(c.down).min(down);
            let Some(rest) = left.checked_sub(columns.len() * rows.len()) else {
                return self.not_drawn(Missing::Table);
            };
            left = rest;
            if columns.is_empty() || rows.is_empty() {
                continue;
            }
            for y in rows.clone() {
                for x in columns.clone() {
                    upright[x * down + y] |= x > columns.start;
                    level[y * across + x] |= y > rows.start;
                }
            }
            let area = Rect {
                x: xs[columns.start],
                y: ys[rows.start],
                w: xs[columns.end] - xs[columns.start],
                h: ys[rows.end] - ys[rows.start],
            };
            let area = self.on_dots(area);
            if let Some(paint) = self.paint(c.fill, false, area) {
                let Rect { x, y, w, h } = area;
                self.put(format_args!(
                    "<rect x=\"{x:.2}\" y=\"{y:.2}\" width=\"{w:.2}\" height=\"{h:.2}\" fill=\"{paint}\"/>"
                ));
            }
        }
        if pen.is_none() {
            return;
        }

        // Lines as long as they go without a gap, sticking out by half a width to fill corners.
        let mut d = self.buffer();
        let mut length = 0.0;
        let half = width / 2.0;
        for (along, lines, gaps, is_upright) in
            [(&ys, &xs, &upright, true), (&xs, &ys, &level, false)]
        {
            let pieces = along.len() - 1;
            for (i, line) in lines.iter().enumerate() {
                let missing = |k: usize| k == pieces || gaps[i * pieces + k];
                let mut start = 0;
                for k in (0..=pieces).filter(|k| missing(*k)) {
                    if k > start {
                        let (from, to) = (along[start] - half, along[k] + half);
                        length += to - from;
                        let done = match is_upright {
                            true => write!(d, "M{line:.2} {from:.2}V{to:.2}"),
                            false => write!(d, "M{from:.2} {line:.2}H{to:.2}"),
                        };
                        if done.is_err() {
                            return self.stop();
                        }
                    }
                    start = k + 1;
                }
            }
        }
        let line = self.table_stroke(pen, length);
        self.put(format_args!("<path fill=\"none\"{line} d=\"{}\"/>", d.text));
    }
}
