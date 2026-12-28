# lbx-render

**Opens Brother P-touch labels (`.lbx`) and draws them as SVG, the way P-touch Editor prints them.**

![A yellow label that says Rack B-12, with an arrow, a line of small text and a QR code](docs/example.svg)

A Rust library and a small command-line tool. No Brother software is needed, and it runs on macOS, Windows and Linux.

- **Close to the real thing.** Text, lines and barcodes land within one printer dot. See [How close it is](#how-close-it-is).
- **Plain SVG.** Letters come out as outlines, so the drawing looks the same everywhere and needs no fonts.
- **Nothing goes wrong silently.** Whatever can't be drawn, or not exactly, is listed as a warning.
- **Safe with files from strangers.** No `unsafe` code, a limit on every size, and fuzz-tested.

## Try it

```sh
cargo install --git https://github.com/jdlien/lbx-render lbx-render --features cli

lbx2svg label.lbx               # writes label.svg
lbx2svg --png 300 label.lbx     # writes label.png, 300 dots per inch
lbx2svg --print label.lbx       # as printed: black on white, cut off at the margins
```

There's a label to start with in [`docs/example.lbx`](docs/example.lbx).

## Use it in a program

```toml
[dependencies]
lbx-render = { git = "https://github.com/jdlien/lbx-render" }
```

```rust
use lbx_render::{Label, Mode, SystemFonts};

let label = Label::parse(&std::fs::read("label.lbx")?)?;
let drawing = label.to_svg(SystemFonts::shared(), Mode::Screen);

std::fs::write("label.svg", &drawing.svg)?;
println!("{} by {} mm", drawing.width_mm, drawing.height_mm);
for warning in &drawing.warnings {
    println!("{warning}");
}
```

- **Fonts:** `SystemFonts` finds the installed ones. To bring your own, implement `FontSource`.
- **Size:** take it from the `Drawing`. A label with an automatic length says nothing useful about it in the file.
- **Words:** `label.texts(None)` gives the text, dates and barcode data in reading order, without drawing anything.
- **Dates:** a label can show the day it's printed. `to_svg_at` takes the time from you, and `Drawing::shows_now` says if it was used.
- **Turning the SVG into pixels:** [resvg](https://github.com/linebender/resvg) works well. Turn on its `raster-images` feature, or pictures are left out without an error.

| Feature | On by default | What it adds |
|---|---|---|
| `system-fonts` | yes | `SystemFonts` |
| `tiff` | yes | pictures stored as TIFF, which are rare |
| `nimbus` | yes | [Nimbus Sans](fonts), 56 KB, to stand in for Brother's font Helsinki. Leave it out for a smaller program. |
| `cli` | no | the `lbx2svg` program |

## What it draws

| | |
|---|---|
| **Size** | lengths that are fixed, or automatic: as long as what's on the label |
| **Text** | sizes, bold, italics, underlines, outline, shadow, surround, alignment, wrapping, shrinking and stretching to a box, vertical text, text along a circle, dates and times. Hebrew, Arabic and other scripts. Emoji. Letters that a font lacks come from another, with a warning |
| **Barcodes** | QR, DataMatrix, PDF417, Code 128, GS1-128, Code 39, Codabar, ITF, EAN, UPC, ISBN, POSTNET, Intelligent Mail |
| **Shapes** | rectangles, ellipses, lines, arrows, polygons, dashes, dot patterns, tables, groups |
| **Pictures** | PNG, BMP, JPEG and TIFF, in colour on screen and in greys in print |
| **P-touch artwork** | fancy borders, clip art and symbols, if P-touch Editor is installed. They belong to Brother, so none are included here. |

**Not yet:** text along other curves, and the rarer barcodes GS1 DataBar, MaxiCode, MicroPDF417 and QR model 1. Each gives a warning.

## How close it is

[`tests/made`](tests/made) has 230 labels made up for this purpose, each beside P-touch Editor's own print of it. `cargo test` draws them all again and compares their sizes and every dot. In 214 of them, at least 99% of the ink is within one dot, and the worst reaches 85%.

Known differences:

- One QR code in six looks different from Brother's, since it gets another mask pattern. It scans the same.
- Thin lines around letters, and text stretched to a box, can be a dot or two off in print.
- Now and then, wrapped text breaks at another word: in about 1 of 25 texts made up to test that, and more often in Chinese and Japanese.
- For a letter that a font lacks, P-touch Editor may take another font than this does. Greek letters in Helsinki are an example.
- Letters squeezed to go along a circle, or going along an ellipse, can be a few dots off, with a warning.
- Names of months are always in English.
- Along a curve, numbers beside Hebrew or Arabic are drawn the right way round. P-touch Editor turns "42" into "24" there.
- On printers with 203 dots per inch, barcodes can sit one dot off.
- Without the font a label asks for, a similar one is used, with a warning. For Helsinki, which many labels use and only P-touch Editor has, that's a Nimbus Sans changed to match it.

## Working on it

`cargo test --all-features` runs everything, and `cargo +nightly fuzz run label` feeds it damaged files. A label that comes out wrong makes a good bug report, if it's yours to share. Please don't add Brother's fonts, artwork or templates to this repository.

## Licence

[MIT](LICENSE), except for the fonts in [`fonts`](fonts), which are under the [SIL Open Font License](fonts/OFL.txt). This project isn't affiliated with Brother. P-touch is a trademark of Brother Industries, Ltd.
