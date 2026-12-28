//! Whole labels, made here, drawn with Liberation Sans. Nothing of Brother's.

use lbx_render::*;
use std::io::{Cursor, Write};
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
            line: brother_line_metrics(q),
        })
    }
}

/// A 24 mm label, 100 pt long, holding `objects`.
fn label(objects: &str, files: &[(&str, &[u8])]) -> Vec<u8> {
    zipped(&xml(objects), files)
}

fn xml(objects: &str) -> String {
    format!(
        r##"<?xml version="1.0"?><pt:document xmlns:pt="p" xmlns:style="s" xmlns:text="t" xmlns:draw="d" xmlns:image="i" xmlns:barcode="b">
        <pt:body><style:sheet><style:paper width="68pt" height="100pt" marginLeft="8.4pt" marginTop="5.6pt" marginRight="8.4pt" marginBottom="5.6pt" orientation="landscape" autoLength="false" paperColor="#FFFFFF" printerName="Brother PT-P710BT"/>
        <pt:objects>{objects}</pt:objects></style:sheet></pt:body></pt:document>"##
    )
}

fn zipped(xml: &str, files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(Cursor::new(vec![]));
    let o = zip::write::SimpleFileOptions::default();
    zip.start_file("label.xml", o).unwrap();
    zip.write_all(xml.as_bytes()).unwrap();
    for (name, data) in files {
        zip.start_file(*name, o).unwrap();
        zip.write_all(data).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

/// The same label, as long as what's on it. The file says a metre.
fn automatic(objects: &str) -> String {
    xml(objects)
        .replace(r#"autoLength="false""#, r#"autoLength="true""#)
        .replace(r#"height="100pt""#, r#"height="2834.4pt""#)
}

fn frame(x: f64, y: f64, w: f64, h: f64, extra: &str) -> String {
    format!(
        r##"<pt:objectStyle x="{x}pt" y="{y}pt" width="{w}pt" height="{h}pt" angle="0" {extra}>"##
    )
}

fn font(size: f64, weight: u32) -> String {
    format!(
        r##"<text:ptFontInfo><text:logFont name="Liberation Sans" italic="false" weight="{weight}"/><text:fontExt effect="NOEFFECT" underline="0" strikeout="0" size="{size}pt" textColor="#000000"/></text:ptFontInfo>"##
    )
}

fn text(s: &str, size: f64, control: &str, align: &str, items: &str) -> String {
    format!(
        r##"<text:text>{}<pt:pen style="NULL"/><pt:brush style="NULL"/></pt:objectStyle>{}<text:textControl control="{control}" shrink="true" autoLF="false"/><text:textAlign horizontalAlignment="{align}" verticalAlignment="TOP"/><text:textStyle vertical="false" charSpace="0" lineSpace="0"/><pt:data>{s}</pt:data>{items}</text:text>"##,
        frame(10.0, 10.0, 80.0, 40.0, ""),
        font(size, 400)
    )
}

fn draw(bytes: &[u8], mode: Mode) -> Drawing {
    Label::parse(bytes).unwrap().to_svg(&Liberation, mode)
}

/// Bounds of the ink, in units, from a drawing at 720 dpi.
fn ink(d: &Drawing) -> Option<(u32, u32, u32, u32)> {
    ink_in(d, 0..u32::MAX)
}

/// The same, for some rows only.
fn ink_in(d: &Drawing, rows: std::ops::Range<u32>) -> Option<(u32, u32, u32, u32)> {
    let tree = resvg::usvg::Tree::from_str(&d.svg, &Default::default()).unwrap();
    let (w, h) = (
        (d.width_mm / 25.4 * 720.0).round() as u32,
        (d.height_mm / 25.4 * 720.0).round() as u32,
    );
    let mut p = resvg::tiny_skia::Pixmap::new(w, h).unwrap();
    let k = w as f32 / tree.size().width();
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(k, k),
        &mut p.as_mut(),
    );
    let mut b: Option<(u32, u32, u32, u32)> = None;
    for (i, c) in p.pixels().iter().enumerate() {
        let (x, y) = (i as u32 % w, i as u32 / w);
        if c.red() < 128 && rows.contains(&y) {
            let q = b.get_or_insert((x, y, x + 1, y + 1));
            *q = (q.0.min(x), q.1.min(y), q.2.max(x + 1), q.3.max(y + 1));
        }
    }
    b
}

fn near(a: u32, b: f64) -> bool {
    (f64::from(a) - b).abs() <= 1.5
}

#[test]
fn landscape_turns_the_paper_and_its_margins() {
    let l = Label::parse(&label("", &[])).unwrap();
    assert_eq!((l.paper.width, l.paper.height), (1000.0, 680.0));
    assert_eq!(
        l.paper.printable,
        Rect {
            x: 56.0,
            y: 84.0,
            w: 888.0,
            h: 512.0
        }
    );
}

/// A label's length on screen, in points. It's the same in print.
fn length(xml: &str) -> f64 {
    let bytes = zipped(xml, &[]);
    let [screen, print] = [Mode::Screen, Mode::Print].map(|m| draw(&bytes, m).width_mm);
    assert_eq!(screen, print);
    (screen / 25.4 * 720.0).round() / 10.0
}

fn square(x: f64, w: f64) -> String {
    let style = frame(x, 14.0, w, 30.0, "");
    format!(
        r##"<draw:rect>{style}<pt:pen style="INSIDEFRAME" widthX="1pt" color="#000000"/></pt:objectStyle><draw:rectStyle shape="RECTANGLE"/></draw:rect>"##
    )
}

#[test]
fn an_automatic_length_ends_after_the_last_object() {
    // The gap before the first object comes again at the end.
    assert_eq!(length(&automatic(&square(10.0, 30.0))), 50.0);
    assert_eq!(length(&automatic(&square(5.6, 30.0))), 41.2);
    let two = square(10.0, 30.0) + &square(50.0, 25.0);
    assert_eq!(length(&automatic(&two)), 85.0);
    // Not if the length is fixed.
    assert_eq!(length(&xml(&two)), 100.0);
    // Tape is automatic if the file doesn't say. A sheet never is.
    let unsaid = automatic(&two).replace(r#"autoLength="true""#, "");
    assert_eq!(length(&unsaid), 85.0);
    let sheet = automatic(&two).replace("PT-P710BT", "PJ-883");
    assert_eq!(length(&sheet), 2834.4);
    // Some printers can't cut that short.
    let roll = automatic(&two).replace("PT-P710BT", "QL-820NWB");
    assert_eq!(length(&roll), 85.0);
    let roll = automatic(&square(5.6, 5.0)).replace("PT-P710BT", "QL-820NWB");
    assert_eq!(length(&roll), 36.0);
}

#[test]
fn an_automatic_length_without_contents_is_an_inch_and_a_margin() {
    let line = format!(
        r##"<draw:poly>{}<pt:pen style="INSIDEFRAME" widthX="1pt" color="#000000"/></pt:objectStyle><draw:polyStyle shape="LINE"><draw:polyLinePoints points="20pt,30pt 90pt,30pt"/></draw:polyStyle></draw:poly>"##,
        frame(20.0, 30.0, 70.0, 0.0, "")
    );
    for nothing in ["", &line, &text("", 12.0, "FREE", "LEFT", "")] {
        assert_eq!(length(&automatic(nothing)), 77.6, "{nothing}");
    }
}

#[test]
fn an_automatic_length_counts_what_is_not_drawn() {
    let last = |object: &str| automatic(&(square(5.6, 20.0) + object));
    let code = format!(
        r##"<barcode:barcode>{}</pt:objectStyle><barcode:barcodeStyle protocol="MAXICODE"/><pt:data>1</pt:data></barcode:barcode>"##,
        frame(100.0, 10.0, 80.0, 77.0, "")
    );
    let cable = format!(
        "<cable:cable>{}</pt:objectStyle></cable:cable>",
        frame(100.0, 10.0, 80.0, 40.0, "")
    );
    let border = format!(
        r##"<draw:frame>{}<pt:pen style="INSIDEFRAME" widthX="1pt" color="#000000"/></pt:objectStyle><draw:frameStyle category="NOSUCH" style="1"/></draw:frame>"##,
        frame(100.0, 10.0, 80.0, 40.0, "")
    );
    for object in [code, cable, border] {
        let xml = last(&object).replace("<pt:document ", r#"<pt:document xmlns:cable="c" "#);
        assert_eq!(length(&xml), 185.6, "{object}");
        assert_ne!(draw(&zipped(&xml, &[]), Mode::Screen).warnings, []);
    }
}

#[test]
fn landscape_margins_are_named_for_portrait() {
    let l = xml("").replace("marginLeft=\"8.4pt\"", "marginLeft=\"10pt\"");
    let l = l.replace("marginTop=\"5.6pt\"", "marginTop=\"6pt\"");
    let printable = |xml: &str| Label::parse(&zipped(xml, &[])).unwrap().paper.printable;
    let r = printable(&l);
    assert_eq!((r.x, r.y, r.w, r.h), (60.0, 84.0, 884.0, 496.0));
    let r = printable(&l.replace("landscape", "portrait"));
    assert_eq!((r.x, r.y, r.w, r.h), (100.0, 60.0, 496.0, 884.0));
}

#[test]
fn left_text_starts_at_its_ink_and_hangs_from_the_ascent() {
    let d = draw(
        &label(&text("H", 20.0, "AUTOLEN", "LEFT", ""), &[]),
        Mode::Screen,
    );
    assert!(d.warnings.is_empty(), "{:?}", d.warnings);
    let (x, _, _, baseline) = ink(&d).unwrap();
    assert!(near(x, 104.0), "{x}");
    // Liberation Sans: hhea ascent 1854 of 2048.
    assert!(
        near(baseline, 100.0 + 200.0 * 1854.0 / 2048.0),
        "{baseline}"
    );
}

#[test]
fn centred_text_is_centred_by_its_ink() {
    let d = draw(
        &label(&text("L", 20.0, "AUTOLEN", "CENTER", ""), &[]),
        Mode::Screen,
    );
    let (a, _, b, _) = ink(&d).unwrap();
    assert!(near((a + b) / 2, 500.0), "{a} {b}");
}

#[test]
fn right_text_ends_at_its_ink() {
    let d = draw(
        &label(&text("H", 20.0, "AUTOLEN", "RIGHT", ""), &[]),
        Mode::Screen,
    );
    assert!(near(ink(&d).unwrap().2, 896.0));
}

#[test]
fn fixed_frames_shrink_and_free_text_does_not() {
    let height = |control| {
        let (_, a, _, b) = ink(&draw(
            &label(&text("H", 48.0, control, "LEFT", ""), &[]),
            Mode::Screen,
        ))
        .unwrap();
        b - a
    };
    let (free, fixed) = (height("AUTOLEN"), height("FIXEDFRAME"));
    let expected = 400.0 / (480.0 * (1854.0 + 434.0) / 2048.0);
    assert!(
        (f64::from(fixed) / f64::from(free) - expected).abs() < 0.01,
        "{fixed} {free}"
    );
}

/// Liberation Sans: "H" is 1479 wide with ink from 168 to 1311, a space is 569, of 2048.
const EM: f64 = 2048.0;

#[test]
fn spaces_count_as_ink() {
    // The space at the end pushes a right-aligned line left.
    let left = |s, align| {
        ink(&draw(
            &label(&text(s, 20.0, "AUTOLEN", align, ""), &[]),
            Mode::Screen,
        ))
        .unwrap()
        .0
    };
    let space = 200.0 * 569.0 / EM;
    let bearing = 200.0 * (1479.0 - 1311.0) / EM;
    let moved = f64::from(left("H", "RIGHT") - left("H ", "RIGHT"));
    assert!((moved - space - bearing).abs() <= 2.0, "{moved}");
    let moved = f64::from(left("H", "CENTER") - left("H ", "CENTER"));
    assert!((moved - (space + bearing) / 2.0).abs() <= 2.0, "{moved}");
    let moved = f64::from(left(" H", "LEFT") - left("H", "LEFT"));
    assert!((moved - space - 200.0 * 168.0 / EM).abs() <= 2.0, "{moved}");
}

#[test]
fn equal_length_lines_end_together() {
    // Two lines of 10 pt from y = 100, each 112 high.
    let ends = |align| {
        let o = text("HH&#10;HHHHHH", 10.0, "FREE", align, "");
        let d = draw(&label(&o, &[]), Mode::Screen);
        [100..212, 212..324].map(|rows| ink_in(&d, rows).unwrap().2)
    };
    let [short, long] = ends("LEFT");
    assert!(short + 200 < long, "{short} {long}");
    let [short, same] = ends("EQUALLEN");
    assert!(short.abs_diff(same) <= 1 && same == long, "{short} {same}");
}

#[test]
fn fixed_frames_cut_off_and_free_text_does_not() {
    // 48 pt letters in a box 80 pt wide, which ends at 900.
    let right = |control| {
        let o =
            text("HHHH", 48.0, control, "LEFT", "").replace("shrink=\"true\"", "shrink=\"false\"");
        ink(&draw(&label(&o, &[]), Mode::Screen)).unwrap().2
    };
    assert!(near(right("FIXEDFRAME"), 902.0), "{}", right("FIXEDFRAME"));
    assert!(right("FREE") > 950);
}

#[test]
fn stretched_text_fills_its_box() {
    let o = text("H", 10.0, "FIXEDFRAME", "LEFT", "")
        .replace("shrink=\"true\"", "shrink=\"true\" aspectNormal=\"false\"");
    let (x0, y0, x1, y1) = ink(&draw(&label(&o, &[]), Mode::Screen)).unwrap();
    // The box is 800 × 400. Its width takes the letter, and its height the ascent and descent.
    assert!(
        x0.abs_diff(104) <= 2 && (880..=898).contains(&x1),
        "{x0} {x1}"
    );
    let tall = 400.0 / (1854.0 + 434.0) * 1409.0;
    assert!((f64::from(y1 - y0) - tall).abs() <= 4.0, "{y0} {y1}");
}

#[test]
fn wrapped_text_stays_in_its_box() {
    let o = text("HHH HHH HH-HHH HHHHHHHHHHHH", 14.0, "LONGTEXT", "LEFT", "");
    let (_, _, x1, y1) = ink(&draw(&label(&o, &[]), Mode::Screen)).unwrap();
    assert!(x1 <= 900 && y1 > 400, "{x1} {y1}");
}

#[test]
fn moved_lines_are_drawn_where_they_are_now() {
    // Drawn from (20, 20) to (40, 20), then moved to y = 40 and made twice as long.
    let o = format!(
        r##"<draw:poly>{}<pt:pen style="INSIDEFRAME" widthX="1pt" color="#000000"/></pt:objectStyle><draw:polyStyle shape="LINE" arrowBegin="SQUARE" arrowEnd="SQUARE"><draw:polyOrgPos x="20pt" y="20pt" width="20pt" height="1pt"/><draw:polyLinePoints points="20pt,20.5pt 40pt,20.5pt"/></draw:polyStyle></draw:poly>"##,
        frame(20.0, 40.0, 40.0, 1.0, "")
    );
    let (x0, y0, x1, y1) = ink(&draw(&label(&o, &[]), Mode::Screen)).unwrap();
    assert_eq!((x0, x1), (200, 600));
    assert!((y0 + y1).abs_diff(810) <= 2, "{y0} {y1}");
}

#[test]
fn monochrome_labels_use_the_tape_colours() {
    let o = format!(
        "<draw:rect>{}<pt:pen style=\"NULL\"/><pt:brush style=\"PATTERN\" color=\"#FF0000\" id=\"1\"/></pt:objectStyle><draw:rectStyle shape=\"RECTANGLE\"/></draw:rect>",
        frame(20.0, 20.0, 30.0, 20.0, "")
    );
    let tape = |display: &str| {
        let mut l = Label::parse(&label(&o, &[])).unwrap();
        (l.paper.color, l.paper.ink) = (Color::BLACK, Color::WHITE);
        l.paper.monochrome = display == "tape";
        l
    };
    let shown = tape("tape").to_svg(&Liberation, Mode::Screen).svg;
    assert!(shown.contains("#000000") && shown.contains("#ffffff") && !shown.contains("#ff0000"));
    // It still prints as black dots.
    let printed = tape("tape").to_svg(&Liberation, Mode::Print);
    assert_eq!(ink(&printed), Some((200, 200, 500, 400)));
    let own = tape("own").to_svg(&Liberation, Mode::Screen).svg;
    assert!(own.contains("#ff0000"));
}

#[test]
fn string_items_count_utf16_and_crlf() {
    // "a😀\r\n" is five UTF-16 units, then "b" is bold.
    let items = format!(
        "<text:stringItem charLen=\"5\">{}</text:stringItem><text:stringItem charLen=\"1\">{}</text:stringItem>",
        font(10.0, 400),
        font(10.0, 700)
    );
    let l = Label::parse(&label(
        &text("a😀&#13;\nb", 10.0, "AUTOLEN", "LEFT", &items),
        &[],
    ))
    .unwrap();
    let Kind::Text(t) = &l.objects[0].kind else {
        panic!()
    };
    let runs: Vec<_> = t.runs.iter().map(|(s, t)| (s.bold, t.as_str())).collect();
    assert_eq!(runs, [(false, "a😀\n"), (true, "b")]);
}

#[test]
fn brush_zero_is_opaque_paper() {
    let shape = |id: u32| {
        format!(
            "<draw:rect>{}<pt:pen style=\"NULL\"/><pt:brush style=\"PATTERN\" color=\"#000000\" id=\"{id}\"/></pt:objectStyle><draw:rectStyle shape=\"RECTANGLE\"/></draw:rect>",
            frame(20.0, 20.0, 30.0, 20.0, "")
        )
    };
    assert_eq!(
        ink(&draw(&label(&shape(1), &[]), Mode::Screen)),
        Some((200, 200, 500, 400))
    );
    assert_eq!(
        ink(&draw(&label(&(shape(1) + &shape(0)), &[]), Mode::Screen)),
        None
    );
}

#[test]
fn print_mode_cuts_off_at_the_margins() {
    let o = format!(
        "<draw:rect>{}<pt:pen style=\"NULL\"/><pt:brush style=\"PATTERN\" id=\"1\"/></pt:objectStyle><draw:rectStyle shape=\"RECTANGLE\"/></draw:rect>",
        frame(0.0, 0.0, 100.0, 68.0, "")
    );
    let b = label(&o, &[]);
    assert_eq!(ink(&draw(&b, Mode::Screen)), Some((0, 0, 1000, 680)));
    // One dot past them, on every side.
    assert_eq!(ink(&draw(&b, Mode::Print)), Some((52, 80, 948, 600)));
}

/// A picture with a red, a white and a clear third, 30 × 10 pt at (20, 20), over black.
fn picture(style: &str) -> Vec<u8> {
    let mut png = vec![];
    let thirds = [[255, 0, 0, 255], [255; 4], [0; 4]];
    image::RgbaImage::from_fn(90, 30, |x, _| image::Rgba(thirds[x as usize / 30]))
        .write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    let under = format!(
        "<draw:rect>{}<pt:pen style=\"NULL\"/><pt:brush style=\"PATTERN\" color=\"#000000\" id=\"1\"/></pt:objectStyle><draw:rectStyle shape=\"RECTANGLE\"/></draw:rect>",
        frame(20.0, 20.0, 30.0, 10.0, "")
    );
    let o = format!("{under}<image:image>{}</pt:objectStyle><image:imageStyle fileName=\"Object0.png\">{style}</image:imageStyle></image:image>", frame(20.0, 20.0, 30.0, 30.0, ""));
    label(&o, &[("Object0.png", &png)])
}

/// The colours of a drawing at 720 dpi, at some points in units.
fn colors(d: &Drawing, at: &[(u32, u32)]) -> Vec<(u8, u8, u8)> {
    let tree = resvg::usvg::Tree::from_str(&d.svg, &Default::default()).unwrap();
    let mut p = resvg::tiny_skia::Pixmap::new(1000, 680).unwrap();
    let k = 1000.0 / tree.size().width();
    let scale = resvg::tiny_skia::Transform::from_scale(k, k);
    resvg::render(&tree, scale, &mut p.as_mut());
    let get = |(x, y): &(u32, u32)| p.pixel(*x, *y).unwrap();
    at.iter()
        .map(|a| (get(a).red(), get(a).green(), get(a).blue()))
        .collect()
}

#[test]
fn pictures_keep_their_colours_on_screen_and_print_in_greys() {
    let (red, white, black) = ((255, 0, 0), (255, 255, 255), (0, 0, 0));
    let place = "<image:orgPos x=\"20pt\" y=\"20pt\" width=\"30pt\" height=\"10pt\"/>";
    // The middle of each third, and a point in the frame but outside `orgPos`.
    let at = [(250, 250), (350, 250), (450, 250), (250, 400)];
    let b = picture(place);
    assert_eq!(
        colors(&draw(&b, Mode::Screen), &at),
        [red, white, black, white]
    );
    let grey = (76, 76, 76);
    assert_eq!(
        colors(&draw(&b, Mode::Print), &at),
        [grey, white, black, white]
    );
    let b = picture(&format!("{place}<image:effect effect=\"MONO\" brightness=\"50\"/><image:transparent flag=\"true\" color=\"#FFFFFF\"/>"));
    let d = draw(&b, Mode::Screen);
    assert_eq!(colors(&d, &at), [grey, black, black, white]);
    assert!(d.warnings.is_empty(), "{:?}", d.warnings);
    let b = picture("<image:effect effect=\"NONE\" brightness=\"70\"/>");
    assert_eq!(
        draw(&b, Mode::Screen).warnings,
        [Warning::Approximate(Approximation::AdjustedPicture)]
    );
}

#[test]
fn bmp_alpha_is_kept() {
    // 2×1: transparent black, then opaque black.
    let mut b = b"BM".to_vec();
    for v in [62u32, 0, 54, 40, 2, 1] {
        b.extend(v.to_le_bytes());
    }
    b.extend([1, 0, 32, 0]);
    b.extend([0; 24]);
    b.extend([0, 0, 0, 0, 0, 0, 0, 255]);
    let o = format!("<image:image>{}</pt:objectStyle><image:imageStyle fileName=\"Object0.bmp\"/></image:image>", frame(10.0, 10.0, 40.0, 20.0, ""));
    let (x0, _, x1, _) = ink(&draw(&label(&o, &[("Object0.bmp", &b)]), Mode::Print)).unwrap();
    assert!((280..=320).contains(&x0) && x1 == 500, "{x0} {x1}");
}

#[test]
fn qr_codes_keep_two_modules_clear() {
    let o = format!(
        "<barcode:barcode>{}</pt:objectStyle><barcode:barcodeStyle protocol=\"QRCODE\" margin=\"true\"/><barcode:qrcodeStyle eccLevel=\"15%\" cellSize=\"1.2pt\"/><pt:data>https://example.com</pt:data></barcode:barcode>",
        frame(10.0, 10.0, 34.8, 34.8, "")
    );
    // Version 2 is 25 modules.
    assert_eq!(
        ink(&draw(&label(&o, &[]), Mode::Screen)),
        Some((124, 124, 424, 424))
    );
}

fn barcode(style: &str, data: &str) -> Vec<u8> {
    let o = format!(
        "<barcode:barcode>{}</pt:objectStyle><barcode:barcodeStyle barWidth=\"0.8pt\" humanReadable=\"false\" margin=\"false\" {style}<pt:data>{data}</pt:data></barcode:barcode>",
        frame(10.0, 10.0, 34.8, 34.8, "")
    );
    label(&o, &[])
}

#[test]
fn data_matrix_codes_keep_two_modules_clear() {
    let style = |more: &str| {
        format!("protocol=\"DATAMATRIX\"/><barcode:datamatrixStyle cellSize=\"1.2pt\" {more}/>")
    };
    // Even if the label says there's no margin.
    let code = |more: &str| ink(&draw(&barcode(&style(more), "ABC"), Mode::Screen));
    assert_eq!(code(""), Some((124, 124, 244, 244)));
    assert_eq!(code("model=\"rectangular\""), Some((124, 124, 340, 220)));
    let d = draw(&barcode(&style(""), &"a".repeat(3000)), Mode::Screen);
    let missing = Missing::InvalidBarcode("DATAMATRIX".into());
    assert_eq!(d.warnings, [Warning::NotDrawn(missing)]);
}

#[test]
fn pdf417_codes_have_flat_modules() {
    let code = |more: &str| {
        let style = format!("protocol=\"PDF417\"/><barcode:pdf417Style width=\"0.8pt\" aspect=\"3\" row=\"4\" column=\"3\" eccLevel=\"0\" {more}/>");
        draw(&barcode(&style, "ABC"), Mode::Screen)
    };
    // 120 modules of 8 units and four rows of 24, two modules in from the corner.
    assert_eq!(ink(&code("")), Some((116, 116, 1000, 212)));
    assert_eq!(ink(&code("model=\"truncate\"")), Some((116, 116, 804, 212)));
    for (more, name) in [
        ("model=\"micro\"", "MicroPDF417"),
        ("joint=\"2\"", "joined PDF417"),
    ] {
        let missing = Missing::Barcode(name.into());
        assert_eq!(code(more).warnings, [Warning::NotDrawn(missing)]);
    }
}

#[test]
fn barcodes_go_where_their_box_is_anchored() {
    let style = "protocol=\"DATAMATRIX\"/><barcode:datamatrixStyle cellSize=\"1.2pt\"/>";
    let at = |anchor: &str| {
        let l = xml(&format!(
            "<barcode:barcode>{}</pt:objectStyle><barcode:barcodeStyle {style}<pt:data>ABC</pt:data></barcode:barcode>",
            frame(10.0, 10.0, 60.0, 40.0, &format!("anchor=\"{anchor}\""))
        ));
        let (x, y, ..) = ink(&draw(&zipped(&l, &[]), Mode::Screen)).unwrap();
        (x, y)
    };
    // The code is 168 units wide, clear part included, in a box of 600 by 400.
    assert_eq!(at("TOPLEFT"), (124, 124));
    assert_eq!(at("CENTER"), (340, 240));
    assert_eq!(at("BOTTOMRIGHT"), (556, 356));
}

#[test]
fn printed_barcodes_are_on_whole_dots() {
    // 11.1 pt is 27.75 dots at 180 dpi, and 11 pt is 27.5.
    let left = |x: f64, mode| {
        let code = "protocol=\"DATAMATRIX\"/><barcode:datamatrixStyle cellSize=\"1.2pt\"/>";
        let mut l = Label::parse(&barcode(code, "ABC")).unwrap();
        l.objects[0].frame.x = x;
        ink(&l.to_svg(&Liberation, mode)).unwrap().0
    };
    assert_eq!(
        (left(111.0, Mode::Screen), left(111.0, Mode::Print)),
        (135, 136)
    );
    assert_eq!(
        (left(110.0, Mode::Screen), left(110.0, Mode::Print)),
        (134, 136)
    );
    assert_eq!(left(109.0, Mode::Print), 132);
}

#[test]
fn backslashes_in_barcodes_are_escapes() {
    let qr = "protocol=\"QRCODE\"/><barcode:qrcodeStyle/>";
    let matrix = "protocol=\"DATAMATRIX\"/><barcode:datamatrixStyle/>";
    let linear = "protocol=\"CODE128\"/>";
    let svg = |style: &str, data: &str| {
        let d = draw(&barcode(style, data), Mode::Screen);
        assert_eq!(d.warnings, []);
        d.svg
    };
    for style in [qr, matrix, linear] {
        assert_eq!(svg(style, "my\\;net"), svg(style, "mynet"));
        assert_ne!(svg(style, "my\\\\net"), svg(style, "mynet"));
        assert_ne!(svg(style, "a\\1b"), svg(style, "ab"));
    }
    assert_eq!(svg(qr, "a\\ab"), svg(qr, "a[FNC1]b"));
    // Without one, linear codes have no room for a tab.
    let d = draw(&barcode(linear, "a&#9;b"), Mode::Screen);
    let missing = Missing::InvalidBarcode("CODE128".into());
    assert_eq!(d.warnings, [Warning::NotDrawn(missing)]);
}

#[test]
fn what_is_missing_is_said() {
    let o = format!(
        "<image:clipart>{}</pt:objectStyle></image:clipart>",
        frame(0.0, 0.0, 9.0, 9.0, "")
    );
    let d = draw(&label(&o, &[]), Mode::Screen);
    assert_eq!(d.warnings, [Warning::NotDrawn(Missing::Clipart)]);
    let other = text("x", 9.0, "FREE", "LEFT", "").replace("Liberation Sans", "Helsinki");
    let d = draw(&label(&other, &[]), Mode::Screen);
    assert_eq!(
        d.warnings,
        [Warning::FontReplaced {
            wanted: "Helsinki".into(),
            used: "Liberation Sans".into()
        }]
    );
}

#[test]
fn letters_and_faces_the_font_lacks_are_said() {
    let missing = Warning::LettersMissing {
        font: "Liberation Sans".into(),
    };
    for (s, expected) in [("日本語", true), ("a😀", true), ("a\tb é&#10;c", false)] {
        let d = draw(&label(&text(s, 9.0, "FREE", "LEFT", ""), &[]), Mode::Screen);
        assert_eq!(d.warnings.contains(&missing), expected, "{s:?}");
    }
    // `Liberation` here has a bold face but no italic.
    let styled = |from, to| {
        let o = text("x", 9.0, "FREE", "LEFT", "").replace(from, to);
        draw(&label(&o, &[]), Mode::Screen).warnings
    };
    assert_eq!(styled("weight=\"400\"", "weight=\"700\""), []);
    assert_eq!(
        styled("italic=\"false\"", "italic=\"true\""),
        [Warning::StyleMissing {
            font: "Liberation Sans".into(),
            bold: false,
            italic: true
        }]
    );
}

#[test]
fn bad_files_are_errors_not_panics() {
    assert!(matches!(Label::parse(b""), Err(Error::Archive(_))));
    assert!(matches!(
        Label::parse(b"PK\x03\x04 nonsense"),
        Err(Error::Archive(_))
    ));
    let deep = format!(
        "{}{}",
        "<pt:group><pt:objectStyle/><pt:objects>".repeat(40),
        "</pt:objects></pt:group>".repeat(40)
    );
    assert_eq!(
        Label::parse(&label(&deep, &[])),
        Err(Error::TooLarge("group depth"))
    );
    let whole = label(&text("hello", 9.0, "FREE", "LEFT", ""), &[]);
    for cut in (0..whole.len()).step_by(7) {
        let _ = Label::parse(&whole[..cut]);
    }
    for v in ["NaN", "inf", "-1e300", "1e300", ""] {
        let odd = text("hi", 9.0, "FIXEDFRAME", "CENTER", "").replace("10pt", &format!("{v}pt"));
        let d = draw(&label(&odd, &[]), Mode::Screen);
        assert!(
            !d.svg.contains("NaN") && !d.svg.contains("inf"),
            "{v}: {}",
            d.svg
        );
    }
}

#[test]
fn a_stand_in_for_helsinki_keeps_its_line_height() {
    let baseline = |family: &str| {
        let q = FontQuery {
            family: family.into(),
            bold: false,
            italic: false,
        };
        brother_line_metrics(&q)
    };
    assert_eq!(
        baseline("HELSINKI Narrow"),
        Some(LineMetrics {
            ascent: 1.035,
            descent: 0.255
        })
    );
    assert_eq!(baseline("Arial"), None);
}

#[test]
fn a_stand_in_for_helsinki_is_not_kerned() {
    let width = |family: &str, s: &str| {
        let o = text(s, 20.0, "AUTOLEN", "LEFT", "").replace("Liberation Sans", family);
        let (left, _, right, _) = ink(&draw(&label(&o, &[]), Mode::Screen)).unwrap();
        right - left
    };
    // "HH" has no kerning in any font, and "AV" does in Liberation Sans.
    assert_eq!(width("Helsinki", "HH"), width("Liberation Sans", "HH"));
    assert!(width("Helsinki", "AVAV") > width("Liberation Sans", "AVAV"));
    assert!(width("Helsinki Narrow", "AVAV") > width("Liberation Sans", "AVAV"));
}

#[cfg(feature = "nimbus")]
#[test]
fn nimbus_sans_is_as_wide_as_helsinki() {
    use skrifa::{instance::*, FontRef, MetadataProvider};
    let query = |family: &str, bold| FontQuery {
        family: family.into(),
        bold,
        italic: false,
    };
    let width = |m: &FontMatch, c| {
        let face = FontRef::from_index((*m.data).as_ref(), m.index).unwrap();
        let glyph = face.charmap().map(c).unwrap();
        let per_em = face.metrics(Size::unscaled(), LocationRef::default());
        let width = face.glyph_metrics(Size::unscaled(), LocationRef::default());
        f64::from(width.advance_width(glyph).unwrap()) / f64::from(per_em.units_per_em)
    };
    for bold in [false, true] {
        let ours = nimbus_sans(&query("Helsinki", bold)).unwrap();
        let narrow = nimbus_sans(&query("helsinki narrow", bold)).unwrap();
        assert_eq!(ours.line, brother_line_metrics(&query("Helsinki", bold)));
        // Liberation Sans has Helsinki's widths too, and narrow letters are 0.82 of them.
        let same = Liberation.find(&query("Helsinki", bold)).unwrap();
        for c in ' '..='~' {
            let expected = width(&same, c);
            assert!((width(&ours, c) - expected).abs() < 0.0011, "{c}");
            assert!((width(&narrow, c) - expected * 0.82).abs() < 0.0021, "{c}");
        }
    }
    assert!(nimbus_sans(&query("Arial", false)).is_none());
}

#[cfg(feature = "nimbus")]
#[test]
fn letters_the_stand_in_lacks_come_from_the_other() {
    struct Both;
    impl FontSource for Both {
        fn find(&self, q: &FontQuery) -> Option<FontMatch> {
            nimbus_sans(q)
        }
        fn find_other(&self, q: &FontQuery) -> Option<FontMatch> {
            Liberation.find(q)
        }
    }
    let used = |s: &str| {
        let o = text(s, 9.0, "FREE", "LEFT", "").replace("Liberation Sans", "Helsinki");
        let l = Label::parse(&label(&o, &[])).unwrap();
        l.to_svg(&Both, Mode::Screen).warnings
    };
    let replaced = |used: &str| Warning::FontReplaced {
        wanted: "Helsinki".into(),
        used: used.into(),
    };
    assert_eq!(used("caf\u{e9} @ 5\u{20ac}"), [replaced("Nimbus Sans")]);
    assert_eq!(used("\u{141}\u{f3}d\u{17a}"), [replaced("Liberation Sans")]);
    // Only a symbol comes from the other by itself.
    let symbol = Warning::LettersReplaced {
        font: "Nimbus Sans".into(),
        used: "Liberation Sans".into(),
    };
    assert_eq!(used("5 k\u{3a9}"), [symbol, replaced("Nimbus Sans")]);
    // Neither has these, so it stays with the first.
    let missing = Warning::LettersMissing {
        font: "Nimbus Sans".into(),
    };
    assert_eq!(used("\u{65e5}"), [missing, replaced("Nimbus Sans")]);
}

#[test]
fn shrinking_starts_from_the_original_size() {
    let height = |size: f64, original: f64, items: &str| {
        let style = format!("<text:textStyle orgPoint=\"{original}pt\" ");
        let t = text("HH", size, "FIXEDFRAME", "LEFT", items);
        let d = draw(
            &label(&t.replace("<text:textStyle ", &style), &[]),
            Mode::Screen,
        );
        let (_, top, _, bottom) = ink(&d).unwrap();
        f64::from(bottom - top)
    };
    let capital = |size: f64| size * 10.0 * 1409.0 / 2048.0;
    let is = |height: f64, size: f64| (height - capital(size)).abs() < 3.0;
    assert!(is(height(8.0, 20.0, ""), 20.0));
    assert!(is(height(8.0, 0.0, ""), 8.0));
    assert!(is(height(12.0, 10.0, ""), 12.0));
    // The largest run gets that size, even if it says it's larger.
    let item = format!(
        "<text:stringItem charLen=\"2\">{}</text:stringItem>",
        font(16.0, 400)
    );
    assert!(is(height(8.0, 10.0, &item), 10.0));
    // It still has to fit: 40 pt high.
    assert!(height(8.0, 90.0, "") < capital(36.0));
}

#[test]
fn minus_one_is_no_underline() {
    let with = |v: &str| {
        let t = text("H", 20.0, "AUTOLEN", "LEFT", "");
        let t = t.replace("underline=\"0\"", &format!("underline=\"{v}\""));
        draw(&label(&t, &[]), Mode::Screen).svg
    };
    assert_eq!(with("-1"), with("0"));
    assert_ne!(with("1"), with("0"));
}

fn date(style: &str, saved: &str) -> Label {
    let object = format!(
        r##"<text:datetime>{}<pt:pen style="NULL"/></pt:objectStyle>{}<text:dateTimeStyle fixedFrame="false" aspectNormal="true" {style}/><text:dateAndTime {saved}/></text:datetime>"##,
        frame(10.0, 10.0, 80.0, 40.0, ""),
        font(9.0, 400)
    );
    Label::parse(&label(&object, &[])).unwrap()
}

#[test]
fn dates_look_like_the_same_words_as_text() {
    let words = |s: &str| {
        let t = text(s, 9.0, "FIXEDFRAME", "LEFT", "");
        draw(&label(&t, &[]), Mode::Screen).svg
    };
    let saved = r#"date="2024-02-31" hour="14" minute="7""#;
    let now = DateTime {
        year: 2026,
        month: 12,
        day: 27,
        hour: 9,
        minute: 30,
        second: 0,
    };
    let at = |l: &Label| l.to_svg_at(&Liberation, Mode::Screen, now);

    // A fixed date is the one saved, and the same whenever it's drawn.
    let l = date(r#"mode="DATE" format="15" atPrint="false""#, saved);
    let d = l.to_svg(&Liberation, Mode::Screen);
    assert_eq!(d.svg, words("2024-03-02"));
    assert_eq!(at(&l), d);
    assert!(!d.shows_now && d.warnings.is_empty());

    // One set at printing shows the moment it's given, and says so.
    let add = r#"atPrint="true" addtion="true" units="DAYS" addPeriod="10""#;
    let l = date(&format!(r#"mode="DATE" format="11" {add}"#), saved);
    let d = at(&l);
    assert_eq!(d.svg, words("Jan. 6, 2027"));
    assert!(d.shows_now && d.warnings.is_empty());
    let d = l.to_svg(&Liberation, Mode::Screen);
    assert_eq!(d.svg, words("Mar. 12, 2024"));
    assert!(!d.shows_now);

    let l = date(r#"mode="TIME" format="4" atPrint="true""#, "");
    assert_eq!(at(&l).svg, words("09:30 AM"));
}

#[test]
fn odd_dates_are_survived() {
    for v in ["", "x", "-1", "99999999999999999999", "2147483647", "NaN"] {
        let style = format!(
            r#"mode="{v}" format="{v}" atPrint="true" addtion="true" units="YEARS" addPeriod="{v}" charSpace="{v}""#
        );
        let l = date(
            &style,
            &format!(r#"date="{v}-{v}-{v}" hour="{v}" minute="{v}""#),
        );
        assert!(
            !l.to_svg(&Liberation, Mode::Print).svg.contains("NaN"),
            "{v}"
        );
    }
}

/// Nimbus Sans, which has the letters of Western Europe, and Liberation Sans for other letters.
#[cfg(feature = "nimbus")]
struct Western;

#[cfg(feature = "nimbus")]
impl FontSource for Western {
    fn find(&self, q: &FontQuery) -> Option<FontMatch> {
        let mut found = nimbus_sans(&FontQuery {
            family: "Helsinki".into(),
            ..q.clone()
        })?;
        found.family = q.family.clone();
        Some(found)
    }
    fn find_letter(&self, q: &FontQuery, letter: char) -> Option<FontMatch> {
        assert!(!letter.is_ascii());
        Liberation.find(q)
    }
}

#[cfg(feature = "nimbus")]
#[test]
fn letters_a_font_lacks_come_from_another() {
    let draw = |s: &str| {
        let xml =
            automatic(&text(s, 12.0, "FREE", "LEFT", "")).replace("Liberation Sans", "Some Sans");
        Label::parse(&zipped(&xml, &[]))
            .unwrap()
            .to_svg(&Western, Mode::Screen)
    };
    let font = || "Some Sans".to_string();
    let replaced = Warning::LettersReplaced {
        font: font(),
        used: "Liberation Sans".into(),
    };
    let missing = Warning::LettersMissing { font: font() };
    assert_eq!(draw("4k \u{b5}").warnings, []);
    // The Greek letter looks like the micro sign, which the font has.
    let (greek, micro) = (draw("4\u{3bc}k"), draw("4\u{b5}k"));
    assert_eq!(greek, micro);
    // An ohm sign that it hasn't, under either number.
    for ohm in ["4\u{3a9}k", "4\u{2126}k"] {
        let d = draw(ohm);
        assert_eq!(d.warnings, std::slice::from_ref(&replaced), "{ohm}");
        assert!(d.width_mm > draw("4k").width_mm + 2.0, "{ohm}");
    }
    // One that neither has, and the other letters stay in their font.
    let lost = draw("4\u{65e5}k").warnings;
    assert_eq!(lost, std::slice::from_ref(&missing));
    assert_eq!(draw("\u{65e5}\u{3a9}").warnings, [missing, replaced]);
    // Things that never show aren't missing.
    assert_eq!(draw("4\u{200b}k\u{feff}\u{a0}").warnings, []);
}

fn words(objects: &str) -> Vec<(String, Source)> {
    let label = Label::parse(&label(objects, &[])).unwrap();
    let words = label.texts(None).into_iter();
    words.map(|w| (w.text, w.source)).collect()
}

#[test]
fn words_come_in_reading_order() {
    let at = |s: &str, x: f64, y: f64, w: f64, h: f64| {
        text(s, 9.0, "FREE", "LEFT", "")
            .replace(&frame(10.0, 10.0, 80.0, 40.0, ""), &frame(x, y, w, h, ""))
    };
    let code = |protocol: &str, data: &str, x: f64, y: f64, size: f64| {
        format!(
            r##"<barcode:barcode>{}</pt:objectStyle><barcode:barcodeStyle protocol="{protocol}" humanReadable="true"/><pt:data>{data}</pt:data></barcode:barcode>"##,
            frame(x, y, size, size, "")
        )
    };
    let read = |objects: &[String]| -> Vec<String> {
        words(&objects.concat()).into_iter().map(|w| w.0).collect()
    };
    // A code on the left, and lines beside it that overlap a little. The last is drawn first.
    let beside = [
        at("three", 45.0, 30.0, 40.0, 13.0),
        at("one", 48.0, 8.0, 40.0, 13.0),
        code("QRCODE", "code", 5.0, 8.0, 36.0),
        at("two", 44.0, 19.0, 40.0, 13.0),
    ];
    assert_eq!(read(&beside), ["code", "one", "two", "three"]);
    // A table: row by row, though the cells of a row aren't quite level.
    let table = [
        at("d", 50.0, 30.0, 30.0, 10.0),
        at("c", 10.0, 31.0, 30.0, 10.0),
        at("b", 50.0, 11.0, 30.0, 10.0),
        at("a", 10.0, 10.0, 30.0, 10.0),
    ];
    assert_eq!(read(&table), ["a", "b", "c", "d"]);
    // Groups don't matter, and neither do things without words.
    let group = format!(
        "<pt:group>{}</pt:objectStyle><pt:objects>{}</pt:objects></pt:group>{}{}",
        frame(5.0, 30.0, 80.0, 20.0, ""),
        at("last", 10.0, 32.0, 30.0, 10.0),
        at("  ", 10.0, 20.0, 30.0, 10.0),
        at("first", 50.0, 8.0, 30.0, 10.0),
    );
    assert_eq!(read(&[group]), ["first", "last"]);
}

#[test]
fn words_are_as_in_the_file() {
    let lines = text("\u{3a9} one&#13;&#10;two", 9.0, "LONGTEXT", "LEFT", "");
    assert_eq!(
        words(&lines),
        [("\u{3a9} one\ntwo".to_string(), Source::Text)]
    );
    let code = format!(
        r##"<barcode:barcode>{}</pt:objectStyle><barcode:barcodeStyle protocol="QRCODE"/><pt:data>a\\b</pt:data></barcode:barcode>"##,
        frame(5.0, 8.0, 40.0, 40.0, "")
    );
    let protocol = "QRCODE".to_string();
    assert_eq!(
        words(&code),
        [("a\\b".to_string(), Source::Barcode { protocol })]
    );
}

/// Liberation Sans, and a picture for each emoji.
struct Smiling;

impl FontSource for Smiling {
    fn find(&self, q: &FontQuery) -> Option<FontMatch> {
        Liberation.find(q)
    }
    fn find_emoji(&self, emoji: &str) -> Option<Emoji> {
        assert!(emoji.starts_with(|c| c > '\u{2000}'), "{emoji}");
        let mut png = Cursor::new(vec![]);
        let red = image::RgbImage::from_pixel(4, 4, image::Rgb([200, 30, 30]));
        red.write_to(&mut png, image::ImageFormat::Png).unwrap();
        Some(Emoji {
            png: png.into_inner(),
            advance: 1.0,
            left: 0.0,
            top: 0.8,
            width: 1.0,
            height: 1.0,
            ascent: 1.0,
            descent: 0.25,
        })
    }
}

#[test]
fn emoji_are_pictures() {
    let draw = |s: &str, fonts: &dyn FontSource| {
        let xml = automatic(&text(s, 20.0, "FREE", "LEFT", ""));
        let label = Label::parse(&zipped(&xml, &[])).unwrap();
        label.to_svg(fonts, Mode::Screen)
    };
    let pictures = |s: &str| draw(s, &Smiling).svg.matches("<image ").count();
    assert_eq!(pictures("ab"), 0);
    assert_eq!(pictures("a\u{1f600}b\u{1f600}"), 2);
    // One with a skin tone, a family, a flag.
    assert_eq!(pictures("\u{1f44d}\u{1f3fd}"), 1);
    assert_eq!(pictures("\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}"), 1);
    assert_eq!(pictures("\u{1f1e8}\u{1f1e6}"), 1);
    // Flags side by side, and half of one.
    assert_eq!(pictures(&"\u{1f1e8}\u{1f1e6}".repeat(3)), 3);
    assert_eq!(pictures("\u{1f1e8}\u{1f1e6}\u{1f1e8}"), 2);
    // As wide as it says: 20 pt, between two gaps of 10 pt.
    let d = draw("\u{1f600}", &Smiling);
    assert_eq!(d.warnings, []);
    assert!(
        (d.width_mm / 25.4 * 72.0 - 40.8).abs() < 0.2,
        "{}",
        d.width_mm
    );
    let warnings = draw("\u{1f600}", &Liberation).warnings;
    assert!(matches!(warnings[..], [Warning::LettersMissing { .. }]));
}
