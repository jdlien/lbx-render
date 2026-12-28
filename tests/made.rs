//! Labels made up for these tests, beside the way P-touch Editor prints them: `tests/made`. Every
//! one is drawn here too and compared dot by dot.
//!
//! `cargo test --release --test made -- --nocapture` shows the scores.

use lbx_render::*;
use resvg::{tiny_skia, usvg};
use std::path::{Path, PathBuf};
use std::sync::Arc;

struct Liberation;

impl FontSource for Liberation {
    fn find(&self, q: &FontQuery) -> Option<FontMatch> {
        let data: &'static [u8] = if q.bold {
            include_bytes!("fonts/LiberationSans-Bold.ttf")
        } else {
            include_bytes!("fonts/LiberationSans-Regular.ttf")
        };
        Some(FontMatch {
            data: Arc::new(data),
            index: 0,
            family: "Liberation Sans".into(),
            line: None,
        })
    }
}

/// The least part of the ink that has to be within one dot.
const LEAST: f64 = 0.99;
/// Labels known to be further off, and how far. Reaching `LEAST` is an error too, so that the list
/// stays true.
const KNOWN: &[(&str, f64)] = &[
    // On a curve, letters can be a unit narrower or wider, and that adds up along the text.
    ("curved-ellipse", 0.85),
    ("curved-justify", 0.97),
    ("curved-narrow", 0.98),
    ("curved-right", 0.985),
    // One QR code in six has another mask than Brother's. They scan alike.
    ("qr-escapes", 0.85),
    ("qr-high", 0.88),
    // Printed letters are fitted to the dots, which moves thin outlines and stretched letters.
    ("text-outline", 0.98),
    ("text-shadow", 0.975),
    ("text-surround", 0.96),
    ("text-stretched", 0.95),
    ("text-stretched-narrow", 0.94),
    ("text-align-center", 0.985),
    ("text-align-equallen", 0.985),
    ("text-align-justify", 0.985),
    ("text-align-left", 0.985),
    ("text-align-right", 0.985),
];

/// Rows of dots, `true` where there's ink.
struct Dots {
    width: usize,
    ink: Vec<bool>,
}

impl Dots {
    fn height(&self) -> usize {
        self.ink.len() / self.width
    }

    /// Ink here, or in any of the eight dots around it.
    fn near(&self, x: usize, y: usize) -> bool {
        let rows = y.saturating_sub(1)..(y + 2).min(self.height());
        let cols = x.saturating_sub(1)..(x + 2).min(self.width);
        rows.into_iter()
            .any(|y| self.ink[y * self.width..][cols.clone()].contains(&true))
    }

    /// How much of this ink is near ink of the other, and how much there is.
    fn matched(&self, other: &Dots) -> (usize, usize) {
        let at = |i: usize| (i % self.width, i / self.width);
        let ink = (0..self.ink.len()).filter(|i| self.ink[*i]).map(at);
        ink.fold((0, 0), |(yes, all), (x, y)| {
            (yes + usize::from(other.near(x, y)), all + 1)
        })
    }
}

fn expected(path: &Path) -> Dots {
    let picture = image::open(path).unwrap().into_luma8();
    Dots {
        width: picture.width() as usize,
        ink: picture.pixels().map(|p| p.0[0] < 128).collect(),
    }
}

/// Draws a label as it's printed, in a picture as large as the expected one. It has to be that large
/// anyway, but for rounding.
fn drawn(label: &Path, like: &Dots) -> (Dots, Vec<Warning>) {
    let label_data = Label::parse(&std::fs::read(label).unwrap()).unwrap();
    let d = label_data.to_svg(&Liberation, Mode::Print);
    let tree = usvg::Tree::from_str(&d.svg, &Default::default()).unwrap();
    let dpi = match label_data.paper.printer.as_deref() {
        Some("Brother QL-550") => 300.0,
        Some("Brother PT-9500PC") => 360.0,
        _ => 180.0,
    };
    for (mm, dots) in [(d.width_mm, like.width), (d.height_mm, like.height())] {
        let ours = mm / 25.4 * dpi;
        assert!(
            (ours - dots as f64).abs() < 1.5,
            "{label:?}: {ours} dots, not {dots}"
        );
    }
    let scale = (dpi / 25.4 * d.width_mm) as f32 / tree.size().width();
    let mut pixels = tiny_skia::Pixmap::new(like.width as u32, like.height() as u32).unwrap();
    pixels.fill(tiny_skia::Color::WHITE);
    let scale = tiny_skia::Transform::from_scale(scale, scale);
    resvg::render(&tree, scale, &mut pixels.as_mut());
    let ink = pixels.pixels().iter().map(|p| p.red() < 128).collect();
    let width = like.width;
    (Dots { width, ink }, d.warnings)
}

#[test]
fn labels_print_like_p_touch_editor() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/made");
    let files = std::fs::read_dir(&folder).unwrap();
    let mut labels: Vec<PathBuf> = files.map(|f| f.unwrap().path()).collect();
    labels.retain(|p| p.extension().is_some_and(|e| e == "lbx"));
    labels.sort();
    assert!(labels.len() > 100);
    let mut scores: Vec<(f64, String)> = vec![];
    for label in &labels {
        let name = label.file_stem().unwrap().to_string_lossy().into_owned();
        let theirs = expected(&label.with_extension("png"));
        let (ours, warnings) = drawn(label, &theirs);
        // The one warning that comes with labels that are drawn.
        let mut unexpected = warnings;
        unexpected.retain(|w| *w != Warning::Approximate(Approximation::CurvedText));
        assert_eq!(unexpected, [], "{name}");
        let (a, b) = (theirs.matched(&ours), ours.matched(&theirs));
        assert!(a.1 > 0 && b.1 > 0, "{name} is empty");
        scores.push(((a.0 + b.0) as f64 / (a.1 + b.1) as f64, name));
    }
    scores.sort_by(|a, b| a.0.total_cmp(&b.0));
    let least = |name: &str| KNOWN.iter().find(|k| k.0 == name).map_or(LEAST, |k| k.1);
    let bad: Vec<_> = scores.iter().filter(|(s, name)| *s < least(name)).collect();
    let better: Vec<_> = scores
        .iter()
        .filter(|(s, name)| least(name) < LEAST && *s >= LEAST)
        .collect();
    for (s, name) in scores.iter().take(12) {
        println!("{s:.4} {name}");
    }
    let exact = scores.iter().filter(|s| s.0 == 1.0).count();
    println!("{} labels, {exact} with all ink within a dot", scores.len());
    assert!(bad.is_empty(), "further off than they should be: {bad:?}");
    assert!(
        better.is_empty(),
        "no longer off, so take them out of KNOWN: {better:?}"
    );
}
