//! Finding fonts.

use crate::limits::{MAX_EMOJI, MAX_LOST_LETTERS};
use crate::script::script;
use crate::warning::{tidy, Warning};
use skrifa::attribute::Style;
use skrifa::outline::pen::ControlBoundsPen;
use skrifa::string::StringId;
use skrifa::{FontRef, MetadataProvider};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// The font a label asks for.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FontQuery {
    pub family: String,
    pub bold: bool,
    pub italic: bool,
}

/// A font file and the face inside it.
#[derive(Clone)]
pub struct FontMatch {
    pub data: Arc<dyn AsRef<[u8]> + Send + Sync>,
    pub index: u32,
    /// The family this really is. Anything but the one asked for gives a warning.
    pub family: String,
    /// Line metrics to use instead of the font's own. A substitute whose lines are a different
    /// height would move the text, and change what shrinks to fit.
    pub line: Option<LineMetrics>,
}

/// Above and below the baseline, as fractions of the font size. Both positive.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LineMetrics {
    pub ascent: f64,
    pub descent: f64,
}

/// Line metrics of the fonts only P-touch Editor has. `None` for any other.
///
/// Arial's letters are as wide as Helsinki's, so with these it lands in the same place.
pub fn brother_line_metrics(query: &FontQuery) -> Option<LineMetrics> {
    if !is_helsinki(&query.family) {
        return None;
    }
    let (ascent, descent) = if query.bold {
        (1.045, 0.240)
    } else {
        (1.035, 0.255)
    };
    Some(LineMetrics { ascent, descent })
}

pub(crate) fn is_helsinki(family: &str) -> bool {
    let is = |name| family.eq_ignore_ascii_case(name);
    is("Helsinki") || is("Helsinki Narrow")
}

/// The stand-in for Helsinki and Helsinki Narrow that comes with this crate: Nimbus Sans, with its
/// digits and symbols fitted to Helsinki's. `None` for any other font.
///
/// It has the letters of Western Europe, in regular and bold. A query for italics gets an upright
/// face.
#[cfg(feature = "nimbus")]
pub fn nimbus_sans(query: &FontQuery) -> Option<FontMatch> {
    let line = Some(brother_line_metrics(query)?);
    let narrow = !query.family.eq_ignore_ascii_case("Helsinki");
    let (family, data): (_, &'static [u8]) = match (narrow, query.bold) {
        (false, false) => (
            "Nimbus Sans",
            include_bytes!("../fonts/NimbusSans-Regular.otf"),
        ),
        (false, true) => (
            "Nimbus Sans",
            include_bytes!("../fonts/NimbusSans-Bold.otf"),
        ),
        (true, false) => (
            "Nimbus Sans Narrow",
            include_bytes!("../fonts/NimbusSansNarrow-Regular.otf"),
        ),
        (true, true) => (
            "Nimbus Sans Narrow",
            include_bytes!("../fonts/NimbusSansNarrow-Bold.otf"),
        ),
    };
    Some(FontMatch {
        data: Arc::new(data),
        index: 0,
        family: family.into(),
        line,
    })
}

/// The picture of an emoji. Sizes are fractions of the font size.
#[derive(Clone, PartialEq)]
pub struct Emoji {
    pub png: Vec<u8>,
    /// From here to the next letter.
    pub advance: f64,
    /// Where the picture starts, from the letter's origin.
    pub left: f64,
    /// Its upper edge, above the baseline.
    pub top: f64,
    pub width: f64,
    pub height: f64,
    /// What a line with it needs above the baseline, and below.
    pub ascent: f64,
    pub descent: f64,
}

/// Where fonts come from. Implement it to use a host program's own font store.
///
/// One source can serve several labels at once, on different threads.
pub trait FontSource: Send + Sync {
    /// The nearest face, or a substitute, or `None` if there's nothing to draw with.
    fn find(&self, query: &FontQuery) -> Option<FontMatch>;

    /// Another substitute, for text with letters that the one from [`find`](Self::find) lacks.
    fn find_other(&self, _query: &FontQuery) -> Option<FontMatch> {
        None
    }

    /// A font with a letter that the one for the text lacks. The letter is taken from it, and the
    /// rest of the text isn't.
    fn find_letter(&self, query: &FontQuery, _letter: char) -> Option<FontMatch> {
        self.find_other(query)
    }

    /// The picture of an emoji, which can be several characters. Without it, emoji are outlines from
    /// a font that has them, or missing.
    fn find_emoji(&self, _emoji: &str) -> Option<Emoji> {
        None
    }

    /// One of P-touch Editor's own drawings, such as `Frame45.rom`, for fancy borders. Without them
    /// those are left out, with a warning.
    fn artwork(&self, _name: &str) -> Option<Arc<dyn AsRef<[u8]> + Send + Sync>> {
        None
    }
}

/// The faces one drawing uses.
pub(crate) struct Faces<'f> {
    source: &'f dyn FontSource,
    /// By query, and whether it's the other substitute.
    found: HashMap<(FontQuery, bool), Option<FontMatch>>,
    /// Fonts that letters were taken from, by the query and the script they were for.
    helpers: Vec<(FontQuery, u32, FontMatch)>,
    emoji: HashMap<String, Option<Arc<Emoji>>>,
    /// Letters that no font has.
    lost: HashSet<(FontQuery, char)>,
    /// Those that have been used, so their warnings have been given.
    used: HashSet<(FontQuery, bool)>,
}

impl<'f> Faces<'f> {
    pub fn new(source: &'f dyn FontSource) -> Self {
        Faces {
            source,
            found: HashMap::new(),
            helpers: vec![],
            emoji: HashMap::new(),
            lost: HashSet::new(),
            used: HashSet::new(),
        }
    }

    pub fn artwork(&self, name: &str) -> Option<Arc<dyn AsRef<[u8]> + Send + Sync>> {
        self.source.artwork(name)
    }

    fn look_up(&mut self, query: &FontQuery, other: bool) -> Option<FontMatch> {
        let source = self.source;
        let found = self.found.entry((query.clone(), other));
        let found = found.or_insert_with(|| match other {
            false => source.find(query),
            true => source.find_other(query),
        });
        found.clone()
    }

    pub fn emoji(&mut self, word: &str) -> Option<Arc<Emoji>> {
        if let Some(known) = self.emoji.get(word) {
            return known.clone();
        }
        if self.emoji.len() >= MAX_EMOJI {
            return None;
        }
        let found = self.source.find_emoji(word).map(Arc::new);
        self.emoji.insert(word.into(), found.clone());
        found
    }

    /// The other font that has the most of these letters. `None` if there's none with any.
    pub fn letters(&mut self, query: &FontQuery, mut letters: String) -> Option<FontMatch> {
        letters.retain(|c| !is_invisible(c));
        let mut best: Option<(usize, FontMatch)> = None;
        let kind = letters.chars().next().map_or(0, script);
        let known = self.helpers.iter().filter(|h| h.0 == *query && h.1 == kind);
        let mut known: Vec<FontMatch> = known.map(|h| h.2.clone()).collect();
        let all = letters.chars().count();
        // Letters that none of the fonts so far has.
        let mut rest = letters.clone();
        loop {
            for m in known.drain(..) {
                let has = drawn_by(&m);
                let n = letters.chars().filter(|c| has(*c)).count();
                rest.retain(|c| !has(c));
                drop(has);
                if n > best.as_ref().map_or(0, |b| b.0) {
                    best = Some((n, m));
                }
            }
            if best.as_ref().is_some_and(|b| b.0 == all) {
                break;
            }
            let Some(next) = rest.chars().next() else {
                break;
            };
            match self.letter(query, next, kind) {
                Some(m) => known.push(m),
                None => rest.retain(|c| c != next),
            }
        }
        best.map(|b| b.1)
    }

    /// Another font for one letter that none of the helpers has.
    fn letter(&mut self, query: &FontQuery, letter: char, kind: u32) -> Option<FontMatch> {
        let key = (query.clone(), letter);
        if self.lost.len() >= MAX_LOST_LETTERS || self.lost.contains(&key) {
            return None;
        }
        let found = self.source.find_letter(query, letter);
        let Some(m) = found.filter(|m| drawn_by(m)(letter)) else {
            self.lost.insert(key);
            return None;
        };
        self.helpers.push((query.clone(), kind, m.clone()));
        Some(m)
    }

    /// The face for some text, and the first time, what's wrong with it.
    pub fn get(&mut self, query: FontQuery, text: &str) -> (Option<FontMatch>, Vec<Warning>) {
        let first = self.look_up(&query, false);
        let replaced = |m: &&FontMatch| !m.family.eq_ignore_ascii_case(&query.family);
        let lacks = first.as_ref().filter(replaced).map(|m| lacking(m, text));
        let other = match lacks {
            Some(n) if n > 0 => self
                .look_up(&query, true)
                .filter(|other| lacking(other, text) < n),
            _ => None,
        };
        let is_other = other.is_some();
        let m = other.or(first);
        let mut warnings = vec![];
        if !self.used.insert((query.clone(), is_other)) {
            return (m, warnings);
        }
        match &m {
            Some(m) => {
                if replaced(&m) {
                    warnings.push(Warning::FontReplaced {
                        wanted: tidy(&query.family),
                        used: tidy(&m.family),
                    });
                }
                let (bold, italic) = style(m);
                let (bold, italic) = (query.bold && !bold, query.italic && !italic);
                if bold || italic {
                    warnings.push(Warning::StyleMissing {
                        font: tidy(&m.family),
                        bold,
                        italic,
                    });
                }
            }
            None => warnings.push(Warning::FontMissing {
                wanted: tidy(&query.family),
            }),
        }
        (m, warnings)
    }
}

/// Tells whether a face has a letter, with something to see. Some have empty ones.
pub(crate) fn drawn_by(m: &FontMatch) -> impl Fn(char) -> bool + '_ {
    let face = FontRef::from_index((*m.data).as_ref(), m.index).ok();
    let face = face.map(|f| (f.charmap(), f.outline_glyphs()));
    move |letter| {
        let glyph = face
            .as_ref()
            .and_then(|(map, outlines)| outlines.get(map.map(letter)?));
        glyph.is_some_and(|g| {
            let mut ink = ControlBoundsPen::new();
            crate::text::draw(&g, &mut ink);
            ink.bounding_box().is_some()
        })
    }
}

/// The same letter under another number, which some fonts have instead.
pub(crate) fn twin(letter: char) -> Option<char> {
    const TWINS: [(char, char); 6] = [
        // Greek letters, and the symbols that look like them: ohm, micro and increment.
        ('\u{3a9}', '\u{2126}'),
        ('\u{3bc}', '\u{b5}'),
        ('\u{394}', '\u{2206}'),
        // Angstrom and kelvin.
        ('\u{c5}', '\u{212b}'),
        ('K', '\u{212a}'),
        // A hyphen that doesn't let lines break.
        ('-', '\u{2011}'),
    ];
    TWINS.iter().find_map(|&(a, b)| match letter {
        l if l == a => Some(b),
        l if l == b => Some(a),
        _ => None,
    })
}

/// Characters that show nothing by themselves, in any font.
pub(crate) fn is_invisible(c: char) -> bool {
    c.is_whitespace()
        || c.is_control()
        || matches!(c, '\u{ad}' | '\u{61c}' | '\u{115f}' | '\u{1160}' | '\u{180b}'..='\u{180f}'
            | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}'
            | '\u{2800}' | '\u{3164}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}'
            | '\u{e0000}'..='\u{e0fff}')
}

/// How many letters of the text a face doesn't have.
fn lacking(m: &FontMatch, text: &str) -> usize {
    let letters = text.chars().filter(|c| !c.is_control());
    match FontRef::from_index((*m.data).as_ref(), m.index) {
        Ok(face) => {
            let map = face.charmap();
            letters.filter(|c| map.map(*c).is_none()).count()
        }
        Err(_) => letters.count(),
    }
}

/// Whether a face is bold, and whether it's italic. Goes by name as well as by the font's own
/// numbers, because Brother's bold faces don't all say they are bold.
fn is_styled(name: &str, weight: f32, slanted: bool) -> (bool, bool) {
    let name = name.to_ascii_lowercase();
    let has = |part| name.contains(part);
    (
        weight >= 600.0 || has("bold"),
        slanted || has("italic") || has("oblique"),
    )
}

fn style(m: &FontMatch) -> (bool, bool) {
    let Ok(face) = FontRef::from_index((*m.data).as_ref(), m.index) else {
        return (false, false);
    };
    let name = face
        .localized_strings(StringId::POSTSCRIPT_NAME)
        .english_or_first()
        .map_or(String::new(), |n| n.to_string());
    let a = face.attributes();
    is_styled(&name, a.weight.value(), a.style != Style::Normal)
}

#[cfg(feature = "system-fonts")]
pub use system::SystemFonts;

#[cfg(feature = "system-fonts")]
mod system {
    use super::*;
    use crate::artwork::FILES;
    use crate::resource::{self, Key};
    use std::collections::VecDeque;
    use std::path::{Path, PathBuf};
    use std::sync::{Mutex, OnceLock, Weak};

    /// Tried in order when a family is missing.
    const SUBSTITUTES: [&str; 5] = [
        "Arial",
        "Liberation Sans",
        "Helvetica",
        "DejaVu Sans",
        "Noto Sans",
    ];

    const NARROW: [&str; 2] = ["Arial Narrow", "Liberation Sans Narrow"];

    /// Where to look for a letter that a font lacks, by script: on a Mac, where they're the ones that
    /// P-touch Editor takes, on Windows, and on Linux.
    fn helpers(letter: char) -> [&'static [&'static str]; 3] {
        match u32::from(letter) {
            // Greek.
            0x370..=0x3ff | 0x1f00..=0x1fff => [
                &["Helvetica"],
                &["Arial", "Segoe UI"],
                &["Liberation Sans", "DejaVu Sans", "Noto Sans"],
            ],
            // Cyrillic.
            0x400..=0x52f | 0x1c80..=0x1c8f | 0x2de0..=0x2dff | 0xa640..=0xa69f => [
                &["Verdana", "Helvetica"],
                &["Verdana", "Segoe UI"],
                &["Liberation Sans", "DejaVu Sans", "Noto Sans"],
            ],
            // Armenian.
            0x530..=0x58f => [
                &["Mshtakan"],
                &["Segoe UI", "Sylfaen"],
                &["Noto Sans Armenian", "DejaVu Sans"],
            ],
            // Hebrew.
            0x590..=0x5ff | 0xfb1d..=0xfb4f => [
                &["Arial Hebrew"],
                &["Arial", "Segoe UI"],
                &["Noto Sans Hebrew", "Liberation Sans", "DejaVu Sans"],
            ],
            // Arabic, and Syriac.
            0x600..=0x77f | 0x870..=0x8ff | 0xfb50..=0xfdff | 0xfe70..=0xfefc => [
                &["Arial", "Geeza Pro"],
                &["Arial", "Segoe UI", "Estrangelo Edessa"],
                &["Noto Sans Arabic", "DejaVu Sans", "Noto Naskh Arabic"],
            ],
            // Devanagari.
            0x900..=0x97f => [
                &["Devanagari MT"],
                &["Nirmala UI"],
                &["Noto Sans Devanagari", "Lohit Devanagari"],
            ],
            // Bengali.
            0x980..=0x9ff => [
                &["Bangla Sangam MN"],
                &["Nirmala UI"],
                &["Noto Sans Bengali", "Lohit Bengali"],
            ],
            // Gurmukhi.
            0xa00..=0xa7f => [
                &["Gurmukhi MN"],
                &["Nirmala UI"],
                &["Noto Sans Gurmukhi", "Lohit Gurmukhi"],
            ],
            // Gujarati.
            0xa80..=0xaff => [
                &["Gujarati Sangam MN"],
                &["Nirmala UI"],
                &["Noto Sans Gujarati", "Lohit Gujarati"],
            ],
            // Odia.
            0xb00..=0xb7f => [
                &["Oriya Sangam MN"],
                &["Nirmala UI"],
                &["Noto Sans Oriya", "Lohit Odia"],
            ],
            // Tamil.
            0xb80..=0xbff => [
                &["Tamil Sangam MN"],
                &["Nirmala UI"],
                &["Noto Sans Tamil", "Lohit Tamil"],
            ],
            // Telugu.
            0xc00..=0xc7f => [
                &["Telugu Sangam MN"],
                &["Nirmala UI"],
                &["Noto Sans Telugu", "Lohit Telugu"],
            ],
            // Kannada.
            0xc80..=0xcff => [
                &["Kannada Sangam MN"],
                &["Nirmala UI"],
                &["Noto Sans Kannada", "Lohit Kannada"],
            ],
            // Malayalam.
            0xd00..=0xd7f => [
                &["Malayalam Sangam MN"],
                &["Nirmala UI"],
                &["Noto Sans Malayalam", "Lohit Malayalam"],
            ],
            // Sinhala.
            0xd80..=0xdff => [
                &["Sinhala Sangam MN"],
                &["Nirmala UI"],
                &["Noto Sans Sinhala"],
            ],
            // Thai.
            0xe00..=0xe7f => [
                &["Sukhumvit Set", "Thonburi"],
                &["Leelawadee UI", "Tahoma"],
                &["Noto Sans Thai", "Loma"],
            ],
            // Lao.
            0xe80..=0xeff => [&["Lao Sangam MN"], &["Leelawadee UI"], &["Noto Sans Lao"]],
            // Tibetan.
            0xf00..=0xfff => [
                &["Kailasa"],
                &["Microsoft Himalaya"],
                &["Noto Serif Tibetan", "Noto Sans Tibetan"],
            ],
            // Burmese.
            0x1000..=0x109f => [
                &["Myanmar Sangam MN"],
                &["Myanmar Text"],
                &["Noto Sans Myanmar"],
            ],
            // Georgian.
            0x10a0..=0x10ff | 0x1c90..=0x1cbf | 0x2d00..=0x2d2f => [
                &["Menlo", "Helvetica"],
                &["Segoe UI", "Sylfaen"],
                &["Noto Sans Georgian", "DejaVu Sans"],
            ],
            // Korean.
            0x1100..=0x11ff | 0x3130..=0x318f | 0xa960..=0xa97f | 0xac00..=0xd7ff => [
                &["Apple SD Gothic Neo"],
                &["Malgun Gothic"],
                &["Noto Sans CJK KR", "Noto Sans KR", "NanumGothic"],
            ],
            // Ethiopic.
            0x1200..=0x139f => [&["Kefa III", "Kefa"], &["Ebrima"], &["Noto Sans Ethiopic"]],
            // Cherokee, and Canadian syllables.
            0x13a0..=0x167f => [
                &["Euphemia UCAS", "Plantagenet Cherokee", "Galvji"],
                &["Gadugi"],
                &["Noto Sans Cherokee", "Noto Sans Canadian Aboriginal"],
            ],
            // Khmer.
            0x1780..=0x17ff => [
                &["Khmer Sangam MN"],
                &["Leelawadee UI"],
                &["Noto Sans Khmer"],
            ],
            // Mongolian.
            0x1800..=0x18af => [
                &["Noto Sans Mongolian"],
                &["Mongolian Baiti"],
                &["Noto Sans Mongolian"],
            ],
            // Chinese and Japanese. Which of them a text is in shows by which font has all its letters.
            0x2e80..=0x9fff
            | 0xf900..=0xfaff
            | 0xfe30..=0xfe4f
            | 0xff00..=0xffef
            | 0x20000..=0x3ffff => [
                &["AXIS Cond ProN", "Hiragino Sans", "Hiragino Sans GB"],
                &[
                    "AXIS Cond ProN",
                    "Yu Gothic",
                    "Meiryo",
                    "MS Gothic",
                    "Microsoft YaHei",
                    "Microsoft JhengHei",
                ],
                &[
                    "Noto Sans CJK JP",
                    "Noto Sans CJK SC",
                    "Noto Sans JP",
                    "Noto Sans SC",
                    "WenQuanYi Zen Hei",
                ],
            ],
            // Emoji, where there are no pictures of them.
            0x1f000..=0x1faff => [&[], &["Segoe UI Emoji"], &["Noto Emoji", "Symbola"]],
            _ => [&[], &[], &[]],
        }
    }

    /// The same for everything else, and for what those lack.
    const ANY: [&str; 16] = [
        "Helvetica",
        "Lucida Grande",
        "Zapf Dingbats",
        "Arial",
        "Liberation Sans",
        "DejaVu Sans",
        "Noto Sans",
        "Segoe UI",
        "Segoe UI Symbol",
        "STIX Two Text",
        "Apple Symbols",
        "Noto Sans Symbols",
        "Noto Sans Symbols 2",
        "Noto Sans Symbols2",
        "Segoe UI Emoji",
        "Arial Unicode MS",
    ];

    /// Fonts of pictures. They can be very large, so they're never read as a whole.
    const EMOJI: [&str; 2] = [APPLE, "Noto Color Emoji"];
    const APPLE: &str = "Apple Color Emoji";

    /// How much lower Apple's emoji sit than their font says.
    const APPLE_LOWER: f64 = 0.128;

    /// Pixels across. More than any printer has dots for a letter on a label.
    const EMOJI_PIXELS: f64 = 160.0;

    /// Font files to hold on to between drawings. The largest system fonts pass this by themselves,
    /// and are read again for the next label.
    const KEEP_BYTES: usize = 16 << 20;

    /// Font files already read: all that are in use, and the last few that were.
    #[derive(Default)]
    struct Files {
        known: HashMap<PathBuf, Weak<Vec<u8>>>,
        /// Latest last.
        recent: VecDeque<Arc<Vec<u8>>>,
    }

    impl Files {
        fn get(&mut self, path: &Path) -> Option<Arc<Vec<u8>>> {
            let data = self.known.get(path)?.upgrade()?;
            self.keep(&data);
            Some(data)
        }

        fn keep(&mut self, data: &Arc<Vec<u8>>) {
            self.recent.retain(|d| !Arc::ptr_eq(d, data));
            self.recent.push_back(data.clone());
            while self.recent.iter().map(|d| d.len()).sum::<usize>() > KEEP_BYTES {
                self.recent.pop_front();
            }
        }
    }

    /// P-touch Editor's own fonts, read where they're installed, then the system's.
    ///
    /// Nothing is read until the first label needs it, and the system's fonts only if Brother's
    /// don't have the family. Use [`SystemFonts::shared`] unless there's a reason not to.
    #[derive(Default)]
    pub struct SystemFonts {
        app: OnceLock<fontdb::Database>,
        system: OnceLock<fontdb::Database>,
        /// Leave P-touch Editor's drawings out too.
        no_app: bool,
        files: Mutex<Files>,
    }

    impl SystemFonts {
        /// Finds P-touch Editor's fonts, if it's installed, and the system's. Takes a moment, so keep it, or use [`SystemFonts::shared`].
        pub fn new() -> Self {
            Self::default()
        }

        /// The one for the whole program, so the fonts are only listed once.
        pub fn shared() -> &'static Self {
            static SHARED: OnceLock<SystemFonts> = OnceLock::new();
            SHARED.get_or_init(Self::new)
        }

        /// The system's fonts only, as on a computer without P-touch Editor.
        pub fn without_app() -> Self {
            let s = SystemFonts {
                no_app: true,
                ..Self::default()
            };
            let _ = s.app.set(fontdb::Database::new());
            s
        }

        /// Reads without holding the lock, so a slow disk holds up one label, not all of them. Two
        /// labels may then read the same file at once, which only costs time.
        fn read(
            &self,
            path: &Path,
            load: impl FnOnce(&Path) -> Option<Vec<u8>>,
        ) -> Option<Arc<Vec<u8>>> {
            let files = || self.files.lock().unwrap_or_else(|e| e.into_inner());
            let known = files().get(path);
            if known.is_some() {
                return known;
            }
            let data = Arc::new(load(path)?);
            let mut files = files();
            files.known.insert(path.into(), Arc::downgrade(&data));
            files.keep(&data);
            Some(data)
        }

        fn app(&self) -> &fontdb::Database {
            self.app.get_or_init(|| {
                let mut db = fontdb::Database::new();
                app_font_dirs().iter().for_each(|d| db.load_fonts_dir(d));
                db
            })
        }

        fn system(&self) -> &fontdb::Database {
            self.system.get_or_init(|| {
                let mut db = fontdb::Database::new();
                db.load_system_fonts();
                db
            })
        }

        /// The first of the system's substitutes there is.
        fn substitute(&self, q: &FontQuery) -> Option<FontMatch> {
            let narrow = q.family.to_ascii_lowercase().contains("narrow");
            let narrow = NARROW.iter().filter(|_| narrow);
            narrow.chain(&SUBSTITUTES).find_map(|s| {
                let near = FontQuery {
                    family: s.to_string(),
                    ..q.clone()
                };
                let mut found = self.load(pick(self.system(), &near)?, s.to_string())?;
                found.line = brother_line_metrics(q);
                Some(found)
            })
        }

        fn load(&self, face: &fontdb::FaceInfo, family: String) -> Option<FontMatch> {
            let data = match &face.source {
                fontdb::Source::Binary(d) => d.clone(),
                fontdb::Source::File(path) | fontdb::Source::SharedFile(path, _) => {
                    self.read(path, whole)?
                }
            };
            Some(FontMatch {
                data,
                index: face.index,
                family,
                line: None,
            })
        }
    }

    #[cfg(feature = "nimbus")]
    use super::nimbus_sans as stand_in;

    #[cfg(not(feature = "nimbus"))]
    fn stand_in(_: &FontQuery) -> Option<FontMatch> {
        None
    }

    impl FontSource for SystemFonts {
        fn find(&self, q: &FontQuery) -> Option<FontMatch> {
            if let Some(f) = pick(self.app(), q) {
                return self.load(f, q.family.clone());
            }
            if let Some(f) = pick(self.system(), q) {
                return self.load(f, q.family.clone());
            }
            // Two fonts of pictures aren't installed on Windows, only kept with the drawings.
            let kept = FONTS_IN_DLL.iter();
            let kept = kept.filter(|(family, _)| family.eq_ignore_ascii_case(&q.family));
            if let Some(data) = kept
                .map(|(_, name)| *name)
                .next()
                .and_then(|n| self.artwork(n))
            {
                return Some(FontMatch {
                    data,
                    index: 0,
                    family: q.family.clone(),
                    line: None,
                });
            }
            // Nimbus Sans has no italics here, so other fonts go first for those.
            let ours = || stand_in(q);
            let upright = ours().filter(|_| !q.italic);
            upright.or_else(|| self.substitute(q)).or_else(ours)
        }

        fn find_other(&self, q: &FontQuery) -> Option<FontMatch> {
            stand_in(q).and_then(|_| self.substitute(q))
        }

        fn find_letter(&self, q: &FontQuery, letter: char) -> Option<FontMatch> {
            // Arial has a large sister, which P-touch Editor takes with it.
            let arial = q.family.eq_ignore_ascii_case("Arial") && script(letter) > 6;
            let sister = ["Arial Unicode MS"].into_iter().filter(|_| arial);
            let own = helpers(letter).into_iter().flatten().copied();
            let families = sister.chain(own).chain(ANY);
            families.into_iter().find_map(|family| {
                let near = FontQuery {
                    family: family.into(),
                    ..q.clone()
                };
                let face = pick(self.app(), &near).or_else(|| pick(self.system(), &near))?;
                let found = self.load(face, near.family)?;
                let has = drawn_by(&found)(letter);
                has.then_some(found)
            })
        }

        fn find_emoji(&self, emoji: &str) -> Option<Emoji> {
            EMOJI.iter().find_map(|family| {
                let query = FontQuery {
                    family: family.to_string(),
                    bold: false,
                    italic: false,
                };
                let system = self.system();
                let face = pick(system, &query)?;
                let read =
                    |data: &[u8], index| crate::emoji::read(data, index, emoji, EMOJI_PIXELS);
                let mut found = system.with_face_data(face.id, read)??;
                if *family == APPLE {
                    found.top -= APPLE_LOWER;
                }
                Some(found)
            })
        }

        fn artwork(&self, name: &str) -> Option<Arc<dyn AsRef<[u8]> + Send + Sync>> {
            // Only names this crate knows: never a path out of a label.
            let (name, id) = *FILES.iter().find(|(n, _)| *n == name)?;
            if self.no_app {
                None
            } else if cfg!(target_os = "macos") {
                Some(self.read(&Path::new(MAC_ARTWORK).join(name), whole)?)
            } else {
                let found = windows_versions().find_map(|dir| {
                    let dll = dir.join(WINDOWS_ARTWORK);
                    // The path is only a name to remember it by.
                    self.read(&dll.join(name), |_| from_dll(&dll, name, id))
                });
                Some(found?)
            }
        }
    }

    const FONTS_IN_DLL: [(&str, &str); 2] = [
        ("PTC Dingbats2", "PtcDingbats2.otf"),
        ("PTC Dingbats3", "PtcDingbats3.otf"),
    ];
    const WINDOWS_ARTWORK: &str = "lbxcore.Win32.dll";
    const MAC_ARTWORK: &str = "/Applications/P-touch Editor.app/Contents/Frameworks/BRLBXWrapperMac.framework/Versions/A/Resources/lbxdata.bundle";

    /// Where P-touch Editor keeps the fonts it doesn't install system-wide. Fixed local folders
    /// only: this runs while somebody waits for a label.
    fn app_font_dirs() -> Vec<PathBuf> {
        if cfg!(target_os = "macos") {
            return vec!["/Applications/P-touch Editor.app/Contents/Frameworks/BRLBXWrapperMac.framework/Versions/A/Resources/fonts.bundle".into()];
        }
        // On Windows, Helsinki and most others are in the system's folder. These are the rest.
        let dirs = windows_versions().map(|v| v.join("Fonts"));
        dirs.filter(|d| d.is_dir()).collect()
    }

    /// The folders P-touch Editor is installed in on Windows, newest version first.
    fn windows_versions() -> impl Iterator<Item = PathBuf> {
        let programs = ["ProgramFiles(x86)", "ProgramFiles"];
        let programs = programs.into_iter().filter(|_| cfg!(windows));
        let programs = programs.filter_map(std::env::var_os);
        programs.flat_map(|p| versions_in(Path::new(&p)))
    }

    /// `Brother\P-touch Editor\6` and the like, for each version there is.
    fn versions_in(programs: &Path) -> Vec<PathBuf> {
        let versions = std::fs::read_dir(programs.join("Brother").join("P-touch Editor"));
        let versions = versions.into_iter().flatten().take(20);
        let mut dirs: Vec<_> = versions.filter_map(|v| Some(v.ok()?.path())).collect();
        dirs.sort_by(|a, b| b.cmp(a));
        dirs
    }

    fn whole(path: &Path) -> Option<Vec<u8>> {
        std::fs::read(path).ok()
    }

    /// One of P-touch Editor's drawings out of its DLL. That's only read, never loaded.
    fn from_dll(dll: &Path, name: &str, id: u32) -> Option<Vec<u8>> {
        let kind = match name.rsplit_once('.')?.1 {
            "bmp" => resource::BITMAP,
            "otf" => resource::DATA,
            _ => Key::Name("ROM"),
        };
        resource::find(&mut std::fs::File::open(dll).ok()?, kind, Key::Id(id))
    }

    /// The closest face of a family.
    fn pick<'a>(db: &'a fontdb::Database, q: &FontQuery) -> Option<&'a fontdb::FaceInfo> {
        db.faces()
            .filter(|f| {
                f.families
                    .iter()
                    .any(|(n, _)| n.eq_ignore_ascii_case(&q.family))
            })
            .min_by_key(|f| {
                let slanted = f.style != fontdb::Style::Normal;
                let (bold, italic) = is_styled(&f.post_script_name, f32::from(f.weight.0), slanted);
                let weight = if q.bold { 700 } else { 400 };
                (
                    italic != q.italic,
                    bold != q.bold,
                    f.weight.0.abs_diff(weight),
                )
            })
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// A letter of each script.
        const SCRIPTS: &str = "ΩжՀשعनকਕકକதకಕമකกກཀကქ한አᏣក中カ简";

        #[test]
        fn there_is_a_font_for_every_script_on_every_system() {
            for letter in SCRIPTS.chars() {
                assert!(helpers(letter).iter().all(|h| !h.is_empty()), "{letter}");
            }
        }

        #[cfg(target_os = "macos")]
        #[test]
        fn a_mac_has_every_script() {
            let query = FontQuery {
                family: "Helsinki".into(),
                bold: false,
                italic: false,
            };
            for letter in SCRIPTS.chars() {
                let found = SystemFonts::shared().find_letter(&query, letter);
                assert!(found.is_some(), "{letter}");
            }
        }

        #[test]
        fn windows_versions_are_found_newest_first() {
            let root = std::env::temp_dir().join(format!("lbx-render-{}", std::process::id()));
            let editor = root.join("Brother").join("P-touch Editor");
            for v in ["5", "6", "7"] {
                std::fs::create_dir_all(editor.join(v)).unwrap();
            }
            let found = versions_in(&root);
            std::fs::remove_dir_all(&root).unwrap();
            assert_eq!(found, ["7", "6", "5"].map(|v| editor.join(v)));
            assert!(versions_in(&root).is_empty());
        }

        #[test]
        fn a_file_in_use_is_shared_and_large_ones_are_let_go() {
            let fonts = SystemFonts::new();
            let dir = std::env::temp_dir();
            let write = |name: &str, len: usize| {
                let path = dir.join(format!("lbx-render-{}-{name}", std::process::id()));
                std::fs::write(&path, vec![0; len]).unwrap();
                path
            };
            let (small, large) = (write("small", 9), write("large", KEEP_BYTES + 1));
            let a = fonts.read(&small, whole).unwrap();
            assert!(Arc::ptr_eq(&a, &fonts.read(&small, whole).unwrap()));
            let b = fonts.read(&large, whole).unwrap();
            assert!(Arc::ptr_eq(&b, &fonts.read(&large, whole).unwrap()));
            // Only this test still holds it.
            assert_eq!(Arc::strong_count(&b), 1);
            for path in [small, large] {
                std::fs::remove_file(path).unwrap();
            }
        }
    }
}
