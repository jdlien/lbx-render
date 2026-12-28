//! Damaged and hostile labels. An error or an odd drawing is fine; a panic or a hang isn't.

use lbx_render::*;
use std::io::{Cursor, Write};
use std::sync::Arc;

struct Liberation;

impl FontSource for Liberation {
    fn find(&self, _: &FontQuery) -> Option<FontMatch> {
        let data: &'static [u8] = include_bytes!("fonts/LiberationSans-Regular.ttf");
        Some(FontMatch {
            data: Arc::new(data),
            index: 0,
            family: "Liberation Sans".into(),
            line: None,
        })
    }
}

const LABEL: &str = r##"<pt:document xmlns:pt="p" xmlns:style="s" xmlns:text="t" xmlns:draw="d" xmlns:image="i" xmlns:barcode="b"><pt:body><style:sheet><style:paper width="68pt" height="100pt" marginLeft="8.4pt" marginTop="5.6pt" marginRight="8.4pt" marginBottom="5.6pt" orientation="landscape" paperColor="#FFFFFF" printerName="Brother PT-P710BT"/><pt:objects>
<text:text><pt:objectStyle x="10pt" y="10pt" width="80pt" height="40pt" angle="90"><pt:pen style="NULL"/><pt:brush style="NULL"/></pt:objectStyle><text:ptFontInfo><text:logFont name="Arial" italic="false" weight="400"/><text:fontExt effect="OUTLINE" underline="1" strikeout="1" size="20pt" textColor="#000000"/></text:ptFontInfo><text:textControl control="FIXEDFRAME" shrink="true" autoLF="true"/><text:textAlign horizontalAlignment="CENTER" verticalAlignment="CENTER"/><text:textStyle vertical="true" charSpace="5" lineSpace="10"/><pt:data>Hé&#10;y 😀</pt:data><text:stringItem charLen="3"><text:ptFontInfo><text:logFont name="Arial" italic="true" weight="700"/><text:fontExt effect="OUTLINE" size="9pt"/></text:ptFontInfo></text:stringItem></text:text>
<barcode:barcode><pt:objectStyle x="1pt" y="1pt" width="30pt" height="30pt"/><barcode:barcodeStyle protocol="QRCODE" margin="true"/><barcode:qrcodeStyle eccLevel="15%" cellSize="1.2pt"/><pt:data>https://example.com</pt:data></barcode:barcode>
<pt:group><pt:objectStyle x="1pt" y="1pt" width="30pt" height="30pt"/><pt:objects><draw:rect><pt:objectStyle x="5pt" y="5pt" width="9pt" height="9pt"><pt:pen style="INSIDEFRAME" widthX="1pt" widthY="1pt" color="#000000"/><pt:brush style="PATTERN" id="5"/></pt:objectStyle><draw:rectStyle shape="ROUNDRECTANGLE" roundnessX="3pt" roundnessY="3pt"/></draw:rect><draw:poly><pt:objectStyle x="5pt" y="5pt" width="9pt" height="9pt"><pt:pen style="INSIDEFRAME" widthX="1pt" color="#000000"/></pt:objectStyle><draw:polyStyle shape="LINE"><draw:polyLinePoints points="5pt,5pt 9pt,9pt"/></draw:polyStyle></draw:poly></pt:objects></pt:group>
<image:image><pt:objectStyle x="1pt" y="1pt" width="30pt" height="30pt"/><image:imageStyle fileName="a.bmp"/></image:image></pt:objects></style:sheet></pt:body></pt:document>"##;

fn bmp() -> Vec<u8> {
    let mut b = b"BM".to_vec();
    for v in [62u32, 0, 54, 40, 2, 1] {
        b.extend(v.to_le_bytes());
    }
    b.extend([1, 0, 32, 0]);
    b.extend([0; 24]);
    b.extend([0, 0, 0, 0, 0, 0, 0, 255]);
    b
}

fn zipped(xml: &[u8], bmp: &[u8]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(Cursor::new(vec![]));
    let o = zip::write::SimpleFileOptions::default();
    for (name, data) in [("label.xml", xml), ("a.bmp", bmp)] {
        zip.start_file(name, o).unwrap();
        zip.write_all(data).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

/// Whether it parsed. The SVG has to be one resvg accepts.
fn survives(bytes: &[u8]) -> bool {
    let Ok(label) = Label::parse(bytes) else {
        return false;
    };
    for mode in [Mode::Screen, Mode::Print] {
        let d = label.to_svg(&Liberation, mode);
        assert!(
            !d.svg.contains("NaN") && !d.svg.contains("inf"),
            "{}",
            d.svg
        );
        resvg::usvg::Tree::from_str(&d.svg, &Default::default()).unwrap();
    }
    true
}

struct Random(u64);
impl Random {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
}

#[test]
fn odd_values_are_survived() {
    const ODD: [&str; 14] = [
        "",
        "0",
        "0pt",
        "-1",
        "-50pt",
        "1e308pt",
        "-1e308",
        "NaN",
        "inf",
        "4000000pt",
        "0.0000001pt",
        "99999999999",
        "x\u{e9}",
        "#12\u{e9}4",
    ];
    // Every attribute value in the file, by its place.
    let quotes: Vec<usize> = LABEL.match_indices('"').map(|(i, _)| i).collect();
    let values: Vec<(usize, usize)> = quotes
        .chunks(2)
        .map(|q| (q[0] + 1, q[1]))
        .filter(|v| !LABEL[..v.0].ends_with(":pt=\"") && v.0 > 200)
        .collect();
    let mut parsed = 0;
    for &(a, b) in &values {
        for odd in ODD {
            let xml = format!("{}{odd}{}", &LABEL[..a], &LABEL[b..]);
            parsed += u32::from(survives(&zipped(xml.as_bytes(), &bmp())));
        }
    }
    // The undamaged label reaches every kind of object.
    let whole = Label::parse(&zipped(LABEL.as_bytes(), &bmp())).unwrap();
    let drawing = whole.to_svg(&Liberation, Mode::Screen);
    let skipped = |w: &&Warning| matches!(w, Warning::NotDrawn(_));
    assert_eq!(drawing.warnings.iter().find(skipped), None);
    for part in ["<image", "<rect", "stroke-width", "matrix(0 1 -1 0", "Q"] {
        assert!(drawing.svg.contains(part), "no {part}");
    }
    assert!(
        parsed as usize > values.len() * ODD.len() / 2,
        "only {parsed} parsed, so this tests little"
    );
}

#[test]
fn words_of_crowded_labels_are_read_in_time() {
    let object = |i: usize| {
        let (x, y) = (i * 7919 % 997, i * 104_729 % 991);
        format!(
            r#"<text:text><pt:objectStyle x="{x}pt" y="{y}pt" width="9pt" height="9pt"/><text:ptFontInfo><text:logFont name="Arial"/><text:fontExt size="9pt"/></text:ptFontInfo><pt:data>{i}</pt:data></text:text>"#
        )
    };
    for n in [400, 9_000] {
        let (start, end) = LABEL.split_at(LABEL.find("<pt:objects>").unwrap() + 12);
        let objects: String = (0..n).map(object).collect();
        let end = &end[end.find("</pt:objects></style:sheet>").unwrap()..];
        let xml = format!("{start}{objects}{end}");
        let started = std::time::Instant::now();
        let label = Label::parse(&zipped(xml.as_bytes(), &bmp())).unwrap();
        assert_eq!(label.texts(None).len(), n);
        assert!(started.elapsed().as_secs() < 5);
    }
}

/// The label with something in front of its objects.
fn with(xml: &str) -> Vec<u8> {
    let xml = LABEL.replacen("<pt:objects>", &format!("{xml}<pt:objects>"), 1);
    zipped(xml.as_bytes(), &bmp())
}

#[test]
fn crowded_tags_are_refused_at_once() {
    let started = std::time::Instant::now();
    let attributes: String = (0..500_000).map(|i| format!(" a{i}=\"\"")).collect();
    let nested: String = (0..100_000)
        .map(|i| format!("<a xmlns:n{i}=\"u\">"))
        .collect();
    for xml in [
        format!("<a{attributes}/>"),
        nested + &"</a>".repeat(100_000),
    ] {
        assert!(matches!(Label::parse(&with(&xml)), Err(Error::TooLarge(_))));
    }
    // Many spaces, quotes and other signs take no longer.
    for filler in [" ", "x ", "\"=\" ", "< ", "<!--", "<![CDATA["] {
        let _ = Label::parse(&with(&format!("<a {}", filler.repeat(1_000_000))));
    }
    assert!(started.elapsed().as_secs() < 5);
}

/// Liberation Sans, and the same large picture for every emoji.
struct Grinning(Vec<u8>);

impl FontSource for Grinning {
    fn find(&self, q: &FontQuery) -> Option<FontMatch> {
        Liberation.find(q)
    }
    fn find_emoji(&self, _: &str) -> Option<Emoji> {
        Some(Emoji {
            png: self.0.clone(),
            advance: 1.0,
            left: 0.0,
            top: 1.0,
            width: 1.0,
            height: 1.0,
            ascent: 1.0,
            descent: 0.0,
        })
    }
}

#[test]
fn emoji_do_not_make_huge_drawings() {
    let mut random = Random(5);
    let noise = image::RgbImage::from_fn(160, 160, |_, _| {
        image::Rgb([0; 3].map(|_: u8| random.below(256) as u8))
    });
    let mut png = Cursor::new(vec![]);
    noise.write_to(&mut png, image::ImageFormat::Png).unwrap();
    let xml = LABEL.replace("Hé&#10;y 😀", &"😀".repeat(10_000));
    let label = Label::parse(&zipped(xml.as_bytes(), &bmp())).unwrap();
    let d = label.to_svg(&Grinning(png.into_inner()), Mode::Screen);
    assert!(d.svg.len() < 12 << 20, "{}", d.svg.len());
    let oversize = Warning::NotDrawn(Missing::OversizePicture);
    assert!(d.warnings.contains(&oversize));
}

#[test]
fn tape_too_wide_for_the_printer_is_replaced() {
    let width = |printer: &str, width: &str, orientation: &str| {
        let xml = LABEL
            .replace("PT-P710BT", printer)
            .replace("68pt", width)
            .replace("landscape", orientation);
        let label = Label::parse(&zipped(xml.as_bytes(), &bmp())).unwrap();
        let d = label.to_svg(&Liberation, Mode::Screen);
        let across = if orientation == "landscape" {
            d.height_mm
        } else {
            d.width_mm
        };
        (across * 10.0).round() / 10.0
    };
    for orientation in ["landscape", "portrait"] {
        assert_eq!(width("PT-P710BT", "68pt", orientation), 24.0);
        // It takes up to 18 mm.
        assert_eq!(width("PT-1230PC", "68pt", orientation), 18.1);
        assert_eq!(width("PT-1230PC", "33.6pt", orientation), 11.9);
        assert_eq!(width("PT-1230PC", "9.6pt", orientation), 5.9);
        // Four strips of 24 mm, side by side.
        let split = "221.6pt\" split=\"4";
        assert_eq!(width("PT-P710BT", split, orientation), 78.2);
        assert_eq!(width("PT-P710BT", "221.6pt", orientation), 24.0);
        // Special tapes in between, and unknown printers, keep the file's width.
        assert_eq!(width("PT-9500PC", "48pt", orientation), 16.9);
        assert_eq!(width("PT-0000", "200pt", orientation), 70.6);
    }
}

#[test]
fn a_file_without_a_list_of_objects_is_refused() {
    let parse = |xml: &str| Label::parse(&zipped(xml.as_bytes(), &bmp()));
    let stray = LABEL
        .replace("<pt:objects>", "")
        .replace("</pt:objects>", "");
    assert!(matches!(parse(&stray), Err(Error::Xml(_))));
    let start = LABEL.find("<pt:objects>").unwrap();
    let end = LABEL.rfind("</pt:objects>").unwrap() + "</pt:objects>".len();
    let empty = format!("{}<pt:objects/>{}", &LABEL[..start], &LABEL[end..]);
    let drawn = parse(&empty).unwrap().to_svg(&Liberation, Mode::Screen);
    assert_eq!(drawn.warnings, []);
}

#[test]
fn paper_smaller_than_any_tape_is_refused() {
    let paper = |width: &str, length: &str, auto: bool| {
        let xml = LABEL
            .replace("68pt", width)
            .replace("100pt", length)
            .replace(
                "<style:paper ",
                &format!("<style:paper autoLength=\"{auto}\" "),
            );
        Label::parse(&zipped(xml.as_bytes(), &bmp()))
    };
    for tiny in ["0.00001pt", "0pt", "2.7pt", "-9pt"] {
        assert!(paper(tiny, "100pt", false).is_err(), "{tiny}");
        assert!(paper("68pt", tiny, false).is_err(), "{tiny}");
    }
    assert!(paper("9.6pt", "3pt", false).is_ok());
    // An automatic length isn't shorter either, whatever the margins.
    let label = paper("68pt", "100pt", true).unwrap();
    assert!(label.to_svg(&Liberation, Mode::Screen).width_mm > 0.9);
}

#[test]
fn an_automatic_length_is_never_negative() {
    let auto = |s: &str| s.replace("<style:paper ", r#"<style:paper autoLength="true" "#);
    for margin in ["-400000pt", "-1pt", "0pt", "400000pt"] {
        let xml = auto(LABEL)
            .replace("8.4pt", margin)
            .replace("5.6pt", margin)
            .replace(r#"x="1pt""#, r#"x="-90pt""#)
            .replace(r#"x="10pt""#, r#"x="-900pt""#);
        assert!(survives(&zipped(xml.as_bytes(), &bmp())), "{margin}");
    }
}

#[test]
fn damaged_bytes_are_survived() {
    let mut r = Random(0x9e37_79b9_7f4a_7c15);
    for _ in 0..1500 {
        let (mut xml, mut picture) = (LABEL.as_bytes().to_vec(), bmp());
        for _ in 0..=r.below(3) {
            let (i, v) = (r.below(xml.len()), r.below(96) as u8 + 32);
            xml[i] = v;
            let (i, v) = (r.below(picture.len()), r.below(256) as u8);
            picture[i] = v;
        }
        survives(&zipped(&xml, &picture));
        let mut whole = zipped(LABEL.as_bytes(), &bmp());
        let (i, v) = (r.below(whole.len()), r.below(256) as u8);
        whole[i] = v;
        survives(&whole);
        whole.truncate(i);
        survives(&whole);
    }
}

/// A stack overflow can't be caught, and takes the host program down with it. Host programs also
/// draw on worker threads, which have small stacks.
#[test]
fn deep_nesting_fits_a_small_stack() {
    let nest = |open: &str, close: &str, n: usize| {
        let (a, b) = LABEL.split_at(LABEL.find("<text:text>").unwrap());
        zipped(
            format!("{a}{}{}{b}", open.repeat(n), close.repeat(n)).as_bytes(),
            &[],
        )
    };
    let group = (
        "<pt:group><pt:objectStyle/><pt:objects>",
        "</pt:objects></pt:group>",
    );
    let files = [
        nest("<a>", "</a>", 200_000),
        nest(group.0, group.1, 50_000),
        nest(group.0, group.1, 15),
        nest("<a>", "", 200_000),
    ];
    let small = std::thread::Builder::new().stack_size(512 << 10);
    let results = small.spawn(move || {
        files.map(|f| {
            Label::parse(&f)
                .map(|l| l.to_svg(&Liberation, Mode::Screen))
                .is_ok()
        })
    });
    let results = results.unwrap().join().unwrap();
    assert!(!results[1] && results[2] && !results[3], "{results:?}");
}

#[test]
fn entities_do_not_multiply() {
    let xml = format!(
        "<!DOCTYPE a [<!ENTITY a \"aaaaaaaaaa\"><!ENTITY b \"&a;&a;&a;&a;&a;&a;&a;&a;\">]>{LABEL}"
    );
    assert!(!survives(&zipped(xml.as_bytes(), &[])));
}

#[test]
fn one_picture_used_thousands_of_times_stops_early() {
    let mut big = bmp();
    let side = 2000u32;
    big[18..22].copy_from_slice(&side.to_le_bytes());
    big[22..26].copy_from_slice(&side.to_le_bytes());
    big.resize(54 + (side * side * 4) as usize, 255);
    let one = r#"<image:image><pt:objectStyle x="1pt" y="1pt" width="30pt" height="30pt"/><image:imageStyle fileName="a.bmp"/></image:image>"#;
    let xml = LABEL.replace(one, &one.repeat(5000));
    assert_ne!(xml, LABEL);
    let d = Label::parse(&zipped(xml.as_bytes(), &big))
        .unwrap()
        .to_svg(&Liberation, Mode::Screen);
    assert!(d
        .warnings
        .contains(&Warning::NotDrawn(Missing::OversizePicture)));
    assert!(d.svg.matches("<image").count() <= 16);
}

#[test]
fn warnings_and_errors_never_quote_the_label() {
    let xml = LABEL
        .replace("QRCODE", "MAXICODE")
        .replace("OUTLINE", "WAVY");
    let d = Label::parse(&zipped(xml.as_bytes(), &[]))
        .unwrap()
        .to_svg(&Liberation, Mode::Screen);
    let e = Label::parse(&zipped(
        LABEL.replace("</pt:data>", "</secret>").as_bytes(),
        &[],
    ))
    .unwrap_err();
    let said = format!("{:?} {e:?} {e}", d.warnings);
    assert!(said.contains("MAXICODE") && said.contains("WAVY"), "{said}");
    assert!(
        !said.contains("example.com") && !said.contains("secret"),
        "{said}"
    );
}

const QR: &str = r#"<barcode:barcode><pt:objectStyle x="1pt" y="1pt" width="30pt" height="30pt"/><barcode:barcodeStyle protocol="QRCODE" margin="true"/><barcode:qrcodeStyle eccLevel="15%" cellSize="1.2pt"/><pt:data>https://example.com</pt:data></barcode:barcode>"#;

fn drawn(xml: &str) -> Drawing {
    Label::parse(&zipped(xml.as_bytes(), &bmp()))
        .unwrap()
        .to_svg(&Liberation, Mode::Screen)
}

/// Host programs can't interrupt a drawing, so a small file mustn't make a huge one.
#[test]
fn small_files_do_not_make_huge_drawings() {
    assert!(LABEL.contains(QR));
    let turned = QR.replace("height=\"30pt\"", "height=\"30pt\" angle=\"45\"");
    let letters = "@".repeat(48_000);
    let data = "Hé&#10;y 😀";
    for xml in [
        LABEL.replace(
            QR,
            &turned.replace("https://example.com", "a").repeat(9_900),
        ),
        LABEL.replace(data, &letters),
        LABEL
            .replace(data, &letters)
            .replace("vertical=\"true\"", "vertical=\"false\""),
    ] {
        let d = drawn(&xml);
        assert!(d.svg.len() < 17 << 20, "{}", d.svg.len());
        assert!(d.warnings.contains(&Warning::NotDrawn(Missing::Remainder)));
        resvg::usvg::Tree::from_str(&d.svg, &Default::default()).unwrap();
    }
}

#[test]
fn warnings_are_capped_and_keep_the_worst() {
    let text = |i| {
        format!(
            r#"<text:text><pt:objectStyle x="1pt" y="1pt" width="9pt" height="9pt"/><text:ptFontInfo><text:logFont name="Font {i}" weight="400"/><text:fontExt size="9pt"/></text:ptFontInfo><pt:data>a</pt:data></text:text>"#
        )
    };
    let many: String = (0..9_000).map(text).collect();
    let clipart = r#"<image:clipart><pt:objectStyle/></image:clipart>"#;
    let d = drawn(&LABEL.replace(QR, &(many + clipart)));
    assert!(d.warnings.len() < 100, "{}", d.warnings.len());
    assert_eq!(d.warnings.last(), Some(&Warning::More));
    assert!(d.warnings.contains(&Warning::NotDrawn(Missing::Clipart)));
}

#[test]
fn lines_with_too_many_corners_are_left_out() {
    let points = "5pt,5pt 9pt,9pt";
    let i = LABEL.find("<draw:poly>").unwrap();
    let j = LABEL.find("</draw:poly>").unwrap() + "</draw:poly>".len();
    let lines = |points_per_line: usize, n: usize| {
        let line = LABEL[i..j].replace(points, &"5pt,5pt ".repeat(points_per_line));
        let d = drawn(&format!("{}{}{}", &LABEL[..i], line.repeat(n), &LABEL[j..]));
        let said = d.warnings.contains(&Warning::NotDrawn(Missing::Remainder));
        (d.svg.matches("<polyline").count(), said)
    };
    assert_eq!(lines(1_000, 10), (10, false));
    assert_eq!(lines(1_001, 1), (0, true));
    assert_eq!(lines(1_000, 12), (10, true));
    assert_eq!(lines(2_000_000, 1), (0, true));
}

/// These are cheap to write and dear to draw.
#[test]
fn dashes_patterns_and_clips_run_out() {
    let i = LABEL.find("<draw:rect>").unwrap();
    let j = LABEL.find("</draw:rect>").unwrap() + "</draw:rect>".len();
    let rect = &LABEL[i..j];
    let drawn_with = |object: &str, n: usize| drawn(&LABEL.replace(rect, &object.repeat(n)));

    let dashed = rect
        .replace("INSIDEFRAME", "DOT")
        .replace("width=\"9pt\"", "width=\"390000pt\"");
    let d = drawn_with(&dashed, 100);
    assert!(d.svg.matches("dasharray").count() < 10);
    assert!(d
        .warnings
        .contains(&Warning::Approximate(Approximation::LineStyle)));

    let d = drawn_with(rect, 3_000);
    assert!(d.svg.matches("<pattern").count() <= 1_000);
    assert!(d.warnings.contains(&Warning::NotDrawn(Missing::Remainder)));

    let text = r#"<text:text><pt:objectStyle x="1pt" y="1pt" width="9pt" height="9pt"/><text:ptFontInfo><text:logFont name="Arial"/><text:fontExt size="20pt"/></text:ptFontInfo><text:textControl control="FIXEDFRAME"/><pt:data>aaa</pt:data></text:text>"#;
    let d = drawn_with(text, 3_000);
    assert!(d.svg.contains("<clipPath") && d.svg.matches("<clipPath").count() <= 1_000);
    resvg::usvg::Tree::from_str(&d.svg, &Default::default()).unwrap();
}

/// Every piece of text carries its font's name.
#[test]
fn a_huge_font_name_is_not_copied_for_every_line() {
    let xml = LABEL
        .replace(
            "name=\"Arial\"",
            &format!("name=\"{}\"", "é".repeat(3 << 20)),
        )
        .replace("Hé&#10;y 😀", &"a&#10;".repeat(20_000));
    let d = drawn(&xml);
    assert!(d.warnings.iter().all(|w| w.to_string().len() < 400));
}

#[test]
fn borders_are_drawn_or_warned_about() {
    let frame = |category: &str, style: &str, width: &str| {
        let object = format!(
            r##"<draw:frame><pt:objectStyle x="9pt" y="9pt" width="{width}" height="40pt"><pt:pen style="INSIDEFRAME" color="#FF0000"/></pt:objectStyle><draw:frameStyle category="{category}" style="{style}" stretchCenter="true"/></draw:frame></pt:objects></style:sheet>"##
        );
        let i = LABEL.find("<text:text>").unwrap();
        let end = "</pt:body></pt:document>";
        drawn(&format!("{}{object}{end}", &LABEL[..i]))
    };
    let missing = |d: &Drawing| d.warnings.contains(&Warning::NotDrawn(Missing::Frame));
    // Simple ones are part of this crate. The rest come from P-touch Editor's files.
    let d = frame("SIMPLE", "5", "80pt");
    assert!(d.warnings.is_empty() && d.svg.contains("evenodd"));
    for (category, style) in [
        ("SIMPLE", "12"),
        ("THIN", "0"),
        ("SPECIAL", "4"),
        ("../../secret", "0"),
        ("", ""),
        ("SPECIAL", "99999999999999999999"),
    ] {
        assert!(
            missing(&frame(category, style, "80pt")),
            "{category} {style}"
        );
    }
    // A border as long as a label can be stops at the drawing's own limit.
    let d = frame("SIMPLE", "9", "400000pt");
    assert!(d.svg.len() < 20 << 20);
    assert!(d.warnings.contains(&Warning::NotDrawn(Missing::Remainder)));
}

#[test]
fn pictures_from_elsewhere_are_warned_about() {
    let i = LABEL.find("<text:text>").unwrap();
    let with = |object: &str| {
        let end = "</pt:objects></style:sheet></pt:body></pt:document>";
        drawn(&format!("{}{object}{end}", &LABEL[..i])).warnings
    };
    let place = r#"<pt:objectStyle x="9pt" y="9pt" width="40pt" height="40pt" angle="90"/>"#;
    let clipart = |name: &str, category: &str| {
        with(&format!(
            r#"<image:clipart>{place}<image:clipartStyle originalName="{name}"><image:category categoryId="{category}"/></image:clipartStyle></image:clipart>"#
        ))
    };
    let missing = [Warning::NotDrawn(Missing::Clipart)];
    for (name, category) in [
        ("BEC,OFFICE,47,x", "211"),
        ("BEC,OFFICE,4700000000000,x", "9999999999999"),
        ("FONT,No Such Font,65,2", "300"),
        ("", ""),
    ] {
        assert_eq!(clipart(name, category), missing, "{name} {category}");
    }
    for (category, value) in [
        ("HEADBODY", "51 0"),
        ("FACECHILD", "4294967295 x"),
        ("../../secret", "1 1"),
        ("", ""),
    ] {
        let character = format!(
            r#"<image:picture>{place}<image:pictureStyle category="{category}" value="{value}"/></image:picture>"#
        );
        assert_eq!(with(&character), missing, "{category} {value}");
    }
    // Another font's letter would be the wrong picture.
    let symbol = format!(
        r#"<draw:symbol>{place}<draw:symbolStyle fontName="PT Dingbats 1" code="42"/></draw:symbol>"#
    );
    assert_eq!(with(&symbol), [Warning::NotDrawn(Missing::Symbol)]);
    let symbol = symbol.replace("PT Dingbats 1", "Liberation Sans");
    assert_eq!(with(&symbol), []);
}

/// A label with one table on it, 80 by 40 pt.
fn table(grid: &str, cells: &str, pen: &str) -> Drawing {
    let i = LABEL.find("<text:text>").unwrap();
    let start = LABEL[..i].replacen("<pt:document ", "<pt:document xmlns:table=\"x\" ", 1);
    drawn(&format!(
        r##"{start}<table:table><pt:objectStyle x="10pt" y="10pt" width="80pt" height="40pt"><pt:pen style="{pen}" widthX="1pt" color="#000000"/></pt:objectStyle><table:gridPosition {grid}/><table:cells>{cells}</table:cells></table:table></pt:objects></style:sheet></pt:body></pt:document>"##
    ))
}

fn cell(column: usize, row: usize, across: usize, down: usize) -> String {
    format!(r#"<table:cell addressX="{column}" addressY="{row}" spanX="{across}" spanY="{down}"/>"#)
}

#[test]
fn table_lines_stop_at_wide_cells() {
    let grid = r#"x="0pt 20pt 40pt" y="0pt 20pt""#;
    // Pens of 1 pt are drawn 12 units wide for this printer, and stay inside the box.
    let d = table(grid, "", "INSIDEFRAME");
    assert!(d.warnings.is_empty(), "{:?}", d.warnings);
    let lines = "M106.00 100.00V500.00M500.00 100.00V500.00M894.00 100.00V500.00\
                 M100.00 106.00H900.00M100.00 494.00H900.00";
    assert!(d.svg.contains(lines), "{}", d.svg);
    let d = table(grid, &cell(1, 1, 2, 1), "INSIDEFRAME");
    assert!(!d.svg.contains("M500.00") && d.svg.contains("M894.00"));
    assert!(!table(grid, "", "NULL").svg.contains("M106.00"));
}

#[test]
fn odd_tables_are_warned_about() {
    let many = |n: usize| vec!["1pt"; n].join(" ");
    let overlapping = cell(1, 1, 9, 9).repeat(9);
    let grid = r#"x="0pt 1pt 2pt 3pt" y="0pt 1pt 2pt 3pt""#;
    for (grid, cells) in [
        ("", ""),
        (r#"x="0pt" y="0pt""#, ""),
        (r#"x="0pt 0pt" y="0pt 0pt""#, ""),
        (r#"x="0pt 30pt 20pt" y="0pt 9pt""#, ""),
        (&format!(r#"x="{}" y="0pt 9pt""#, many(100_000)), ""),
        (grid, &overlapping),
    ] {
        let d = table(grid, cells, "INSIDEFRAME");
        let missing = [Warning::NotDrawn(Missing::Table)];
        assert_eq!(d.warnings, missing, "{}", &grid[..grid.len().min(60)]);
    }
    // Cells outside the grid are ignored.
    let far = cell(0, usize::MAX, usize::MAX, 0) + &cell(99, 99, 1, 1);
    assert!(table(grid, &far, "INSIDEFRAME").warnings.is_empty());
}
