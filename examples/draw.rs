//! Draws a label and says what isn't quite right: `cargo run --example draw docs/example.lbx`

use lbx_render::{Label, Mode, SystemFonts};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args().nth(1).ok_or("which label?")?;

    let label = Label::parse(&std::fs::read(path)?)?;
    let drawing = label.to_svg(SystemFonts::shared(), Mode::Screen);

    std::fs::write("label.svg", &drawing.svg)?;
    println!("{} by {} mm", drawing.width_mm, drawing.height_mm);
    for warning in &drawing.warnings {
        println!("{warning}");
    }
    Ok(())
}
