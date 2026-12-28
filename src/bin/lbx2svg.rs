//! Draws `.lbx` labels as SVG or PNG.

use lbx_render::{DateTime, Label, Mode, SystemFonts};
use resvg::{tiny_skia, usvg};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// Of a PNG. A metre of the widest tape at 600 dpi has 57 million.
const MOST_PIXELS: u64 = 200_000_000;

const USAGE: &str = "\
Usage: lbx2svg [--png DPI] [--print] [--now TIME] [--no-app-fonts] [-o DIR] LABEL.lbx...

Writes LABEL.svg beside each label, or LABEL.png with --png.
  --png DPI   draw a picture at this resolution (180 suits most P-touch printers)
  --print     as printed: hard edges, cut off at the margins
  --now TIME  for dates that show when they're printed, such as 2026-12-27T14:30
              (without it they show when the label was saved)
  --no-app-fonts
              leave out the fonts inside P-touch Editor
  -o DIR      write here instead";

fn main() -> ExitCode {
    let (mut dpi, mut mode, mut dir, mut labels) = (None, Mode::Screen, None, vec![]);
    let mut now = None;
    let mut fonts = SystemFonts::new();
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--no-app-fonts" => fonts = SystemFonts::without_app(),
            "--print" => mode = Mode::Print,
            "--png" => match args
                .next()
                .and_then(|d| d.parse::<f32>().ok())
                .filter(|d| (1.0..=4800.0).contains(d))
            {
                Some(d) => dpi = Some(d),
                None => return usage("--png needs a resolution from 1 to 4800"),
            },
            "--now" => match args.next().as_deref().and_then(moment) {
                Some(t) => now = Some(t),
                None => return usage("--now needs a time like 2026-12-27T14:30"),
            },
            "-o" => match args.next() {
                Some(d) => dir = Some(PathBuf::from(d)),
                None => return usage("-o needs a folder"),
            },
            "-h" | "--help" => {
                println!("{USAGE}");
                return ExitCode::SUCCESS;
            }
            _ if a.starts_with('-') => return usage(&format!("unknown option {a}")),
            _ => labels.push(PathBuf::from(a)),
        }
    }
    if labels.is_empty() {
        return usage("no labels given");
    }
    let mut code = ExitCode::SUCCESS;
    for path in labels {
        if let Err(e) = draw(&path, dir.as_deref(), dpi, (mode, now), &fonts) {
            eprintln!("{}: {e}", path.display());
            code = ExitCode::FAILURE;
        }
    }
    code
}

fn moment(s: &str) -> Option<DateTime> {
    let mut parts = s.split(['-', 'T', ':']).map(|p| p.parse::<u32>().ok());
    let mut next = || parts.next().flatten();
    Some(DateTime {
        year: i32::try_from(next()?).ok()?,
        month: next()?,
        day: next()?,
        hour: next()?,
        minute: next()?,
        second: 0,
    })
}

fn usage(problem: &str) -> ExitCode {
    eprintln!("lbx2svg: {problem}\n\n{USAGE}");
    ExitCode::from(2)
}

fn draw(
    path: &Path,
    dir: Option<&Path>,
    dpi: Option<f32>,
    (mode, now): (Mode, Option<DateTime>),
    fonts: &SystemFonts,
) -> Result<(), Box<dyn std::error::Error>> {
    let label = Label::parse(&std::fs::read(path)?)?;
    let drawing = match now {
        Some(now) => label.to_svg_at(fonts, mode, now),
        None => label.to_svg(fonts, mode),
    };
    for w in &drawing.warnings {
        eprintln!("{}: {w}", path.display());
    }
    let mut out = path.with_extension(if dpi.is_some() { "png" } else { "svg" });
    if let (Some(dir), Some(name)) = (dir, out.file_name()) {
        out = dir.join(name);
    }
    let Some(dpi) = dpi else {
        return Ok(std::fs::write(out, drawing.svg)?);
    };
    let tree = usvg::Tree::from_str(&drawing.svg, &usvg::Options::default())?;
    let size = |mm: f64| (mm * f64::from(dpi) / 25.4).round().max(1.0) as u32;
    let (width, height) = (size(drawing.width_mm), size(drawing.height_mm));
    let pixels = Some((width, height))
        .filter(|(w, h)| u64::from(*w) * u64::from(*h) <= MOST_PIXELS)
        .and_then(|(w, h)| tiny_skia::Pixmap::new(w, h));
    let mut pixels = pixels.ok_or("the picture would be too large")?;
    let scale = dpi / 25.4 * drawing.width_mm as f32 / tree.size().width();
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut pixels.as_mut(),
    );
    Ok(pixels.save_png(out)?)
}
