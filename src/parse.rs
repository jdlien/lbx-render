//! `label.xml` to [`Label`].

use crate::archive::{self, Archive, Error};
use crate::date::DateTime;
use crate::length::METRE;
use crate::limits::*;
use crate::model::*;
use roxmltree::Node;

impl Label {
    /// Reads a whole `.lbx` file.
    pub fn parse(bytes: &[u8]) -> Result<Label, Error> {
        let archive = archive::open(bytes)?;
        crate::guard::check(&archive.xml)?;
        let options = roxmltree::ParsingOptions {
            nodes_limit: MAX_XML_NODES,
            ..Default::default()
        };
        let doc = roxmltree::Document::parse_with_options(&archive.xml, options).map_err(|e| {
            // Only the place: roxmltree's own message can quote the file.
            Error::Xml(format!("bad XML at {}", e.pos()))
        })?;
        let find = |name: &str| doc.descendants().find(|n| is(n, name));

        let paper = find("paper").ok_or_else(|| Error::Xml("no paper size".into()))?;
        // Even empty labels have a list. Without one, whatever there is would be left out silently.
        let objects = find("objects").ok_or_else(|| Error::Xml("no list of objects".into()))?;
        let landscape = paper.attribute("orientation") == Some("landscape");
        let mut reader = Reader {
            archive: &archive,
            objects: 0,
            points: 0,
            text: 0,
        };
        Ok(Label {
            paper: read_paper(paper, landscape)?,
            background: find("backGround").map(|b| Background {
                area: rect(b),
                fill: fill(
                    b.attribute("brushStyle"),
                    b.attribute("brushId"),
                    b.attribute("color"),
                ),
            }),
            objects: reader.objects(objects, 0)?,
        })
    }
}

fn read_paper(p: Node, landscape: bool) -> Result<Paper, Error> {
    // Width is always across the tape, and the margins are named for portrait.
    let get = |k| units(p.attribute(k));
    let (mut w, mut h) = (get("width"), get("height"));
    let (mut left, mut top, mut right, mut bottom) = (
        get("marginLeft"),
        get("marginTop"),
        get("marginRight"),
        get("marginBottom"),
    );
    if landscape {
        std::mem::swap(&mut w, &mut h);
        (left, top, right, bottom) = (top, right, bottom, left);
    }
    // Drawings of tiny labels are enlarged, and whatever is on them along with that.
    if w < MIN_PAPER || h < MIN_PAPER {
        return Err(Error::Xml("the paper is smaller than 1 mm".into()));
    }
    let printer = p.attribute("printerName").map(name);
    // A file can ask for tape that its printer doesn't take. It gets the nearest that does. But wide
    // labels can also be split across several strips of tape.
    let strips = p.attribute("split").and_then(|n| n.parse().ok());
    let tapes = crate::printer::tapes(printer.as_deref()).filter(|_| strips.unwrap_or(1) <= 1);
    if let Some((narrowest, widest)) = tapes {
        let across = if landscape { &mut h } else { &mut w };
        *across = across.clamp(narrowest, widest);
    }
    let auto_length = match p.attribute("autoLength") {
        Some(v) => v == "true",
        // Tape is, if the file doesn't say.
        None => crate::printer::is_tape(printer.as_deref()) || w.max(h) >= METRE,
    };
    Ok(Paper {
        width: w,
        height: h,
        landscape,
        auto_length: auto_length && crate::printer::shortest(printer.as_deref()).is_some(),
        printable: Rect {
            x: left,
            y: top,
            w: (w - left - right).max(0.0),
            h: (h - top - bottom).max(0.0),
        },
        color: color(p.attribute("paperColor"), Color::WHITE),
        ink: color(p.attribute("paperInk"), Color::BLACK),
        monochrome: p.attribute("monochromeDisplay") != Some("false"),
        printer,
    })
}

struct Reader<'a> {
    archive: &'a Archive,
    objects: usize,
    points: usize,
    text: usize,
}

impl Reader<'_> {
    fn objects(&mut self, parent: Node, depth: usize) -> Result<Vec<Object>, Error> {
        if depth > MAX_GROUP_DEPTH {
            return Err(Error::TooLarge("group depth"));
        }
        let mut out = vec![];
        for n in parent.children().filter(Node::is_element) {
            self.objects += 1;
            if self.objects > MAX_OBJECTS {
                return Err(Error::TooLarge("number of objects"));
            }
            // Everything drawable has an objectStyle.
            let Some(style) = kid(n, "objectStyle") else {
                continue;
            };
            let pen =
                kid(style, "pen").filter(|p| !matches!(p.attribute("style"), None | Some("NULL")));
            let brush = kid(style, "brush");
            out.push(Object {
                frame: rect(style),
                angle: number(style.attribute("angle")),
                pen: pen.map(|p| Pen {
                    width: units(p.attribute("widthX")),
                    color: color(p.attribute("color"), Color::BLACK),
                    dash: match p.attribute("style") {
                        Some("INSIDEFRAME" | "SOLID") => Dash::Solid,
                        Some("DASH") => Dash::Dash,
                        Some("DOT") => Dash::Dot,
                        Some("DASHDOT") => Dash::DashDot,
                        Some("DASHDOTDOT") => Dash::DashDotDot,
                        _ => Dash::Other,
                    },
                    inside: p.attribute("style") == Some("INSIDEFRAME"),
                }),
                fill: brush.map_or(Fill::None, |b| {
                    fill(
                        b.attribute("style"),
                        b.attribute("id"),
                        b.attribute("color"),
                    )
                }),
                inverted: style.attribute("ropMode") == Some("NOTCOPYPEN"),
                flipped: !matches!(style.attribute("flip"), None | Some("NONE")),
                kind: self.kind(n, rect(style), depth)?,
            });
        }
        Ok(out)
    }

    fn kind(&mut self, n: Node, frame: Rect, depth: usize) -> Result<Kind, Error> {
        let other = || Kind::Other(name(n.tag_name().name()));
        Ok(match n.tag_name().name() {
            "text" => Kind::Text(self.text(n)?),
            "arrangetext" => match self.curved(n)? {
                Some(t) => Kind::Curved(t),
                None => other(),
            },
            "image" => Kind::Picture(self.picture(n, frame)),
            "rect" => {
                let s = kid(n, "rectStyle");
                let get = |k| units(s.and_then(|s| s.attribute(k))) / 2.0;
                match s.and_then(|s| s.attribute("shape")) {
                    Some("ELLIPSE") => Kind::Ellipse,
                    Some("ROUNDRECTANGLE") => Kind::Rectangle {
                        rx: get("roundnessX"),
                        ry: get("roundnessY"),
                    },
                    _ => Kind::Rectangle { rx: 0.0, ry: 0.0 },
                }
            }
            "poly" => {
                let s = kid(n, "polyStyle");
                let get = |k| s.and_then(|s| s.attribute(k)).unwrap_or("");
                let ends = [get("arrowBegin"), get("arrowEnd")];
                let head = |end: &str| match end {
                    "ARROW1" => 1,
                    "ARROW2" => 2,
                    "ARROW3" => 3,
                    _ => 0,
                };
                // A line has two ends, whatever else is in the file.
                let (closed, most) = match get("shape") {
                    "LINE" => (false, 2),
                    "POLYLINE" => (false, usize::MAX),
                    _ => (true, usize::MAX),
                };
                let points = n
                    .descendants()
                    .find(|d| is(d, "polyLinePoints"))
                    .and_then(|p| p.attribute("points"));
                let mut points: Vec<_> = points
                    .unwrap_or("")
                    .split_whitespace()
                    .take(MAX_POINTS + 1)
                    .filter_map(|p| {
                        p.split_once(',')
                            .map(|(x, y)| (units(Some(x)), units(Some(y))))
                    })
                    .collect();
                self.points += points.len();
                if points.len() > MAX_POINTS || self.points > MAX_LABEL_POINTS {
                    return Ok(Kind::Oversize);
                }
                if points.len() < 2 {
                    return Ok(other());
                }
                points.truncate(most);
                // The points are where they were first drawn. The frame says where that is now.
                if let Some(from) = s.and_then(|s| kid(s, "polyOrgPos")).map(rect) {
                    let map = |v: f64, from: (f64, f64), to: (f64, f64)| {
                        let k = if from.1 > 0.0 { to.1 / from.1 } else { 1.0 };
                        (to.0 + (v - from.0) * k).clamp(-MAX_COORD, MAX_COORD)
                    };
                    for p in &mut points {
                        p.0 = map(p.0, (from.x, from.w), (frame.x, frame.w));
                        p.1 = map(p.1, (from.y, from.h), (frame.y, frame.h));
                    }
                }
                Kind::Line {
                    points,
                    closed,
                    square_ends: !ends.contains(&"ROUND"),
                    arrows: (head(ends[0]), head(ends[1])),
                }
            }
            "barcode" => self.barcode(n)?,
            "symbol" => {
                let get = |k| kid(n, "symbolStyle").and_then(|s| s.attribute(k));
                Kind::Symbol {
                    font: name(get("fontName").unwrap_or("")),
                    code: get("code").and_then(|c| c.parse().ok()).unwrap_or(0),
                }
            }
            "clipart" => {
                // "BEC,OFFICE,47,CD-ROM2", or "FONT,PTC Dingbats2,57345,2" for a letter of a font.
                // The set goes by its category's number, whatever it's called here.
                let style = kid(n, "clipartStyle");
                let full = style.and_then(|s| s.attribute("originalName"));
                let mut parts = full.unwrap_or("").split(',');
                let (kind, set, number) = (parts.next(), parts.next(), parts.next());
                let category = style.and_then(|s| kid(s, "category"));
                Kind::Clipart(Clipart {
                    category: category
                        .and_then(|c| c.attribute("categoryId"))
                        .and_then(|c| c.parse().ok())
                        .unwrap_or(0),
                    number: number.and_then(|n| n.parse().ok()).unwrap_or(0),
                    font: set.filter(|_| kind == Some("FONT")).map(name),
                })
            }
            "datetime" => Kind::Date(date(n, frame)),
            "table" => {
                let grid = kid(n, "gridPosition");
                let lines = |k| -> Vec<f64> {
                    let list = grid.and_then(|g| g.attribute(k)).unwrap_or("");
                    let list = list.split_whitespace().take(MAX_TABLE_LINES + 1);
                    list.map(|v| units(Some(v))).collect()
                };
                let (columns, rows) = (lines("x"), lines("y"));
                if columns.len().max(rows.len()) > MAX_TABLE_LINES {
                    return Ok(other());
                }
                let mut cells = vec![];
                let all = kid(n, "cells").into_iter().flat_map(|c| c.children());
                for c in all.filter(|c| is(c, "cell")) {
                    self.objects += 1;
                    if self.objects > MAX_OBJECTS {
                        return Err(Error::TooLarge("number of objects"));
                    }
                    let get = |k| c.attribute(k).and_then(|v| v.parse::<usize>().ok());
                    let brush = kid(c, "brush");
                    let get_brush = |k| brush.and_then(|b| b.attribute(k));
                    cells.push(Cell {
                        column: get("addressX").unwrap_or(1).saturating_sub(1),
                        row: get("addressY").unwrap_or(1).saturating_sub(1),
                        across: get("spanX").unwrap_or(1),
                        down: get("spanY").unwrap_or(1),
                        fill: fill(get_brush("style"), get_brush("id"), get_brush("color")),
                    });
                }
                let pen = kid(n, "objectStyle").and_then(|s| kid(s, "pen"));
                Kind::Table(Table {
                    columns,
                    rows,
                    cells,
                    line: units(pen.and_then(|p| p.attribute("widthX"))),
                })
            }
            "picture" => {
                let get = |k| kid(n, "pictureStyle").and_then(|s| s.attribute(k));
                let parts = get("value").unwrap_or("").split_whitespace();
                let mut parts = parts.map(|p| p.parse().unwrap_or(0));
                let mut part = || parts.next().unwrap_or(0);
                Kind::Character(Character {
                    category: name(get("category").unwrap_or("")),
                    parts: [part(), part()],
                })
            }
            "frame" => {
                let get = |k| kid(n, "frameStyle").and_then(|s| s.attribute(k));
                Kind::Frame(Frame {
                    category: name(get("category").unwrap_or("")),
                    style: get("style").and_then(|s| s.parse().ok()).unwrap_or(0),
                    stretch_middle: get("stretchCenter") == Some("true"),
                })
            }
            "group" => match kid(n, "objects") {
                Some(o) => Kind::Group(self.objects(o, depth + 1)?),
                None => Kind::Group(vec![]),
            },
            _ => other(),
        })
    }

    /// `None` for curves of other kinds, or if something it needs is missing.
    fn curved(&mut self, n: Node) -> Result<Option<CurvedText>, Error> {
        let text = self.data(n)?;
        let get = |tag, k| kid(n, tag).and_then(|t| t.attribute(k));
        let curve = |tag| {
            let shape = kid(n, tag)?.children().find(Node::is_element)?;
            kid(shape, "objectStyle").map(rect)
        };
        let parts = (
            kid(n, "ptFontInfo"),
            curve("guideLine"),
            curve("subLine"),
            get("arrangeTextStyle", "category"),
        );
        let (Some(style), Some(guide), Some(outer), Some("CIRCLE")) = parts else {
            return Ok(None);
        };
        let place = |k| number(get("arrangeTextPosition", k));
        let how = |k| get("arrangeTextStyle", k).unwrap_or("");
        Ok(Some(CurvedText {
            text,
            style: text_style(style),
            guide,
            outer,
            from: place("beginOfRange"),
            to: place("endOfRange"),
            horizontal: horizontal(how("alignment")),
            vertical: vertical(how("verticalAlignment")),
            direction: match how("orient") {
                "1" => Direction::Inward,
                "2" => Direction::Upright,
                "3" => Direction::Sideways,
                _ => Direction::Outward,
            },
            reversed: how("reverse") == "true",
            char_space: number(Some(how("charGap"))),
            char_width: match number(Some(how("charWidth"))) {
                w if w > 0.0 => w,
                _ => 100.0,
            },
            offset: place("offsetFromBaseline"),
        }))
    }

    fn data(&mut self, n: Node) -> Result<String, Error> {
        let s = kid(n, "data").and_then(|d| d.text()).unwrap_or("");
        self.text += s.len();
        if self.text > MAX_TEXT {
            return Err(Error::TooLarge("text"));
        }
        Ok(s.to_string())
    }

    fn text(&mut self, n: Node) -> Result<Text, Error> {
        let data = self.data(n)?;
        let base = n
            .descendants()
            .find(|d| is(d, "ptFontInfo"))
            .map(text_style);
        let get = |tag, k| kid(n, tag).and_then(|t| t.attribute(k)).unwrap_or("");

        // Each stringItem styles the next `charLen` UTF-16 units, counting \r\n as stored.
        let units16: Vec<u16> = data.encode_utf16().collect();
        let (mut runs, mut at): (Vec<(TextStyle, String)>, usize) = (vec![], 0);
        let mut push = |style: TextStyle, s: &[u16]| {
            let s = String::from_utf16_lossy(s);
            match runs.last_mut() {
                Some((last, t)) if *last == style => t.push_str(&s),
                _ => runs.push((style, s)),
            }
        };
        let mut last = base.clone();
        for item in n.children().filter(|c| is(c, "stringItem")) {
            let len = item
                .attribute("charLen")
                .and_then(|c| c.parse::<usize>().ok())
                .unwrap_or(0);
            let end = at.saturating_add(len).min(units16.len());
            if let Some(style) = kid(item, "ptFontInfo").map(text_style) {
                last = Some(style);
            }
            if let (Some(style), true) = (&last, end > at) {
                push(style.clone(), &units16[at..end]);
            }
            at = end;
        }
        if let (Some(style), true) = (last, at < units16.len()) {
            push(style, &units16[at..]);
        }
        for i in 0..runs.len() {
            // A style can change between \r and \n.
            let joined =
                runs[i].1.ends_with('\r') && runs.get(i + 1).is_some_and(|r| r.1.starts_with('\n'));
            if joined {
                runs[i].1.pop();
            }
            runs[i].1 = runs[i].1.replace("\r\n", "\n").replace('\r', "\n");
        }

        let control = get("textControl", "control");
        Ok(Text {
            runs,
            horizontal: horizontal(get("textAlign", "horizontalAlignment")),
            vertical: vertical(get("textAlign", "verticalAlignment")),
            fixed: matches!(control, "FIXEDFRAME" | "LONGTEXTFIXED"),
            shrink: control == "LONGTEXTFIXED" || get("textControl", "shrink") == "true",
            full_size: match control {
                "FIXEDFRAME" => {
                    let size = base.as_ref().map_or(0.0, |b| b.size);
                    units(Some(get("textStyle", "orgPoint"))).max(size)
                }
                _ => 0.0,
            },
            stretch: get("textControl", "aspectNormal") == "false",
            wrap: control == "LONGTEXT" || get("textControl", "autoLF") == "true",
            stacked: get("textStyle", "vertical") == "true",
            line_space: number(Some(get("textStyle", "lineSpace"))),
            char_space: number(Some(get("textStyle", "charSpace"))),
        })
    }

    fn picture(&mut self, n: Node, frame: Rect) -> Picture {
        let style = kid(n, "imageStyle");
        let part = |name| style.and_then(|s| kid(s, name));
        let get = |name, k| part(name).and_then(|p| p.attribute(k));
        let on = |name| get(name, "flag") == Some("true");
        let effect = get("effect", "effect");
        let changed = |k| get("effect", k).is_some_and(|v| v != "50");
        Picture {
            data: style
                .and_then(|s| s.attribute("fileName"))
                .and_then(|f| self.archive.files.get(f))
                .cloned(),
            area: part("orgPos").map_or(frame, rect),
            mono: effect == Some("MONO"),
            transparent: on("transparent")
                .then(|| color(get("transparent", "color"), Color::WHITE)),
            trimmed: on("trimming"),
            adjusted: !matches!(effect, None | Some("NONE" | "MONO"))
                || changed("brightness")
                || changed("contrast"),
        }
    }

    fn barcode(&mut self, n: Node) -> Result<Kind, Error> {
        let s = kid(n, "barcodeStyle");
        let get = |k| s.and_then(|s| s.attribute(k));
        let on = |k| get(k) == Some("true");
        let qr = |k| kid(n, "qrcodeStyle").and_then(|q| q.attribute(k));
        let pdf = |k| kid(n, "pdf417Style").and_then(|p| p.attribute(k));
        let count = |k| pdf(k).and_then(|v| v.parse().ok()).filter(|v| *v > 0);
        let dm = |k| kid(n, "datamatrixStyle").and_then(|d| d.attribute(k));
        Ok(Kind::Barcode(Barcode {
            protocol: name(get("protocol").unwrap_or("")),
            data: self.data(n)?,
            anchor: match kid(n, "objectStyle").and_then(|o| o.attribute("anchor")) {
                Some("TOP") => (0.5, 0.0),
                Some("TOPRIGHT") => (1.0, 0.0),
                Some("LEFT") => (0.0, 0.5),
                Some("CENTER") => (0.5, 0.5),
                Some("RIGHT") => (1.0, 0.5),
                Some("BOTTOMLEFT") => (0.0, 1.0),
                Some("BOTTOM") => (0.5, 1.0),
                Some("BOTTOMRIGHT") => (1.0, 1.0),
                _ => (0.0, 0.0),
            },
            margin: on("margin"),
            bar_width: units(get("barWidth")),
            wide: if get("barRatio") == Some("1:2") {
                2.0
            } else {
                3.0
            },
            human_readable: on("humanReadable"),
            text_align: match get("humanReadableAlignment") {
                Some("CENTER") => Horizontal::Center,
                Some("RIGHT") => Horizontal::Right,
                Some("JUSTIFY") => Horizontal::Justify,
                _ => Horizontal::Left,
            },
            check_digit: on("checkDigit"),
            length: get("lengths")
                .filter(|_| get("autoLengths") == Some("false"))
                .and_then(|l| l.parse().ok())
                .filter(|l| (1..=MAX_TEXT).contains(l)),
            zero_fill: on("zeroFill"),
            same_length: on("sameLengthBar"),
            bearer_bars: on("bearerBar"),
            start_stop: get("startstopCode")
                .and_then(|c| c.chars().next())
                .unwrap_or('A'),
            remove_parentheses: on("removeParentheses"),
            // P-touch Editor goes by the exact words here: to it, "0.80pt" isn't "0.8pt".
            cell: match qr("cellSize").or(dm("cellSize")) {
                Some("0.8pt") => 8.0,
                Some("1.2pt") => 12.0,
                Some("2pt") => 20.0,
                Some("2.4pt") => 24.0,
                _ => 16.0,
            },
            qr_level: match qr("eccLevel") {
                Some("7%") => QrLevel::L,
                Some("25%") => QrLevel::Q,
                Some("30%") => QrLevel::H,
                _ => QrLevel::M,
            },
            qr_version: qr("version").and_then(|v| v.parse().ok()),
            qr_model: if qr("model") == Some("1") { 1 } else { 2 },
            pdf_module: units(pdf("width")),
            pdf_aspect: pdf("aspect")
                .map_or(0.0, |a| number(Some(a)))
                .clamp(0.0, 100.0) as u32,
            pdf_rows: count("row"),
            pdf_cols: count("column"),
            pdf_level: pdf("eccLevel")
                .and_then(|v| v.parse().ok())
                .filter(|v| *v <= 8),
            pdf_model: match (pdf("model"), pdf("joint")) {
                (Some("micro"), _) => PdfModel::Micro,
                (_, Some(n)) if !matches!(n, "0" | "1") => PdfModel::Joined,
                (Some("truncate"), _) => PdfModel::Truncated,
                _ => PdfModel::Standard,
            },
            dm_rectangle: dm("model") == Some("rectangular"),
            dm_fnc1: dm("fnc01") == Some("true"),
            dm_macro: match dm("macro") {
                Some("05") => Some(5),
                Some("06") => Some(6),
                _ => None,
            },
        }))
    }
}

fn text_style(info: Node) -> TextStyle {
    let (font, ext) = (kid(info, "logFont"), kid(info, "fontExt"));
    let font = |k| font.and_then(|f| f.attribute(k));
    let ext = |k| ext.and_then(|f| f.attribute(k));
    // -1 is off, too.
    let positive = |v: Option<&str>| number(v) > 0.0;
    TextStyle {
        family: name(font("name").unwrap_or("")),
        bold: number(font("weight")) >= 600.0,
        italic: font("italic") == Some("true"),
        size: units(ext("size")).max(0.0),
        color: color(ext("textColor"), Color::BLACK),
        underline: positive(ext("underline")),
        strikeout: positive(ext("strikeout")),
        effect: match ext("effect") {
            None | Some("NOEFFECT") => Effect::None,
            Some("OUTLINE") => Effect::Outline,
            Some("SHADOW") => Effect::Shadow,
            Some("SURROUND") => Effect::Surround,
            Some(e) => Effect::Other(name(e)),
        },
    }
}

fn date(n: Node, frame: Rect) -> Date {
    let style = kid(n, "dateTimeStyle");
    let get = |k| style.and_then(|s| s.attribute(k)).unwrap_or("");
    let is = |k| get(k) == "true";
    let saved = kid(n, "dateAndTime");
    let saved = |k| saved.and_then(|s| s.attribute(k)).unwrap_or("");
    // Without a date it's the first day of 1900, like Brother's.
    let mut day = saved("date").split('-').map(|p| p.parse::<u32>().ok());
    let mut part = |default| day.next().flatten().unwrap_or(default).min(9999);
    let (year, month, day) = (part(1900), part(1), part(1));
    let clock = |k| saved(k).parse::<u32>().map_or(0, |v| v.min(59));

    let fixed = is("fixedFrame");
    let stretch = get("aspectNormal") == "false";
    let mut look = kid(n, "ptFontInfo").map(text_style);
    if let (Some(look), true, false) = (&mut look, fixed, stretch) {
        // Fills its box, even if that takes a larger size.
        look.size = look.size.max(frame.h).max(frame.w);
    }
    Date {
        text: Text {
            runs: look.into_iter().map(|l| (l, String::new())).collect(),
            horizontal: horizontal(get("horizontalAlignment")),
            vertical: vertical(get("verticalAlignment")),
            fixed: true,
            shrink: fixed || stretch,
            full_size: 0.0,
            stretch,
            wrap: false,
            stacked: is("vertical"),
            line_space: 0.0,
            char_space: number(Some(get("charSpace"))),
        },
        is_time: get("mode") == "TIME",
        format: get("format").parse().unwrap_or(0),
        saved: DateTime {
            year: year as i32,
            month,
            day,
            hour: clock("hour"),
            minute: clock("minute"),
            second: 0,
        },
        at_printing: is("atPrint"),
        // Brother's own spelling.
        add: match is("addtion") {
            true => get("addPeriod").parse().unwrap_or(0),
            false => 0,
        },
        unit: match get("units") {
            "HOURS" => Unit::Hours,
            "DAYS" => Unit::Days,
            "WEEKS" => Unit::Weeks,
            "MONTHS" => Unit::Months,
            "YEARS" => Unit::Years,
            _ => Unit::Minutes,
        },
    }
}

fn horizontal(name: &str) -> Horizontal {
    match name {
        "CENTER" => Horizontal::Center,
        "RIGHT" => Horizontal::Right,
        "JUSTIFY" => Horizontal::Justify,
        "EQUALLEN" => Horizontal::EqualLength,
        _ => Horizontal::Left,
    }
}

fn vertical(name: &str) -> Vertical {
    match name {
        "CENTER" => Vertical::Center,
        "BOTTOM" => Vertical::Bottom,
        _ => Vertical::Top,
    }
}

fn fill(style: Option<&str>, id: Option<&str>, ink: Option<&str>) -> Fill {
    let id = id.and_then(|i| i.parse().ok()).unwrap_or(0);
    match (style, id) {
        (Some("PATTERN"), 0) => Fill::Paper,
        (Some("SOLID"), _) | (Some("PATTERN"), 1) => Fill::Solid(color(ink, Color::BLACK)),
        (Some("PATTERN"), n) => Fill::Pattern(n, color(ink, Color::BLACK)),
        (None | Some("" | "NULL" | "HOLLOW"), _) => Fill::None,
        // Something new: grey, with a warning.
        _ => Fill::Pattern(0, color(ink, Color::BLACK)),
    }
}

/// A name from the file, cut to a sensible length. Each piece of text carries its own copy.
fn name(s: &str) -> String {
    let mut end = s.len().min(MAX_NAME);
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    s[..end].to_string()
}

fn is(n: &Node, name: &str) -> bool {
    n.tag_name().name() == name
}

fn kid<'a, 'i>(n: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    n.children().find(|c| is(c, name))
}

fn rect(n: Node) -> Rect {
    let get = |k| units(n.attribute(k));
    Rect {
        x: get("x"),
        y: get("y"),
        w: get("width").max(0.0),
        h: get("height").max(0.0),
    }
}

fn number(s: Option<&str>) -> f64 {
    let v = s.and_then(|s| s.trim().parse::<f64>().ok()).unwrap_or(0.0);
    if v.is_finite() {
        v.clamp(-MAX_COORD, MAX_COORD)
    } else {
        0.0
    }
}

/// "12.3pt" to 123.0.
fn units(s: Option<&str>) -> f64 {
    let v = number(s.map(|s| s.trim().trim_end_matches("pt"))) * 10.0;
    v.clamp(-MAX_COORD, MAX_COORD)
}

fn color(s: Option<&str>, default: Color) -> Color {
    s.and_then(|s| s.strip_prefix('#'))
        .filter(|h| h.len() == 6)
        .and_then(|h| u32::from_str_radix(h, 16).ok())
        .map_or(default, |v| Color((v >> 16) as u8, (v >> 8) as u8, v as u8))
}
