//! Finding fonts.

use crate::limits::MAX_LOST_LETTERS;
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
    /// Fonts that letters were taken from, by the query they were for.
    helpers: Vec<(FontQuery, FontMatch)>,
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

    /// The other font that has the most of these letters. `None` if there's none with any.
    pub fn letters(&mut self, query: &FontQuery, mut letters: String) -> Option<FontMatch> {
        letters.retain(|c| !is_invisible(c));
        let mut best: Option<(usize, FontMatch)> = None;
        let mut known: Vec<FontMatch> = self.helpers_for(query).cloned().collect();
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
            match self.letter(query, next) {
                Some(m) => known.push(m),
                None => rest.retain(|c| c != next),
            }
        }
        best.map(|b| b.1)
    }

    fn helpers_for<'a>(&'a self, query: &'a FontQuery) -> impl Iterator<Item = &'a FontMatch> {
        let known = self.helpers.iter();
        known.filter(move |(q, _)| q == query).map(|(_, m)| m)
    }

    /// Another font for one letter that none of the helpers has.
    fn letter(&mut self, query: &FontQuery, letter: char) -> Option<FontMatch> {
        let key = (query.clone(), letter);
        if self.lost.len() >= MAX_LOST_LETTERS || self.lost.contains(&key) {
            return None;
        }
        let found = self.source.find_letter(query, letter);
        let Some(m) = found.filter(|m| drawn_by(m)(letter)) else {
            self.lost.insert(key);
            return None;
        };
        self.helpers.push((query.clone(), m.clone()));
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

    /// Where to look for a letter that a font lacks.
    const HELPERS: [&str; 15] = [
        "Helvetica",
        "Zapf Dingbats",
        "Lucida Grande",
        "Arial",
        "Liberation Sans",
        "DejaVu Sans",
        "Noto Sans",
        "Segoe UI",
        "Segoe UI Symbol",
        "Apple Symbols",
        "Noto Sans Symbols",
        "Noto Sans Symbols 2",
        "Noto Sans Symbols2",
        "Segoe UI Emoji",
        "Arial Unicode MS",
    ];

    /// The same for Chinese, Japanese and Korean. These files are large.
    const EASTERN: [&str; 12] = [
        "Hiragino Sans",
        "Yu Gothic",
        "Meiryo",
        "MS Gothic",
        "Noto Sans CJK JP",
        "Microsoft YaHei",
        "Noto Sans CJK SC",
        "Malgun Gothic",
        "Apple SD Gothic Neo",
        "Noto Sans CJK KR",
        "Hiragino Sans GB",
        "Arial Unicode MS",
    ];

    fn is_eastern(c: char) -> bool {
        matches!(c, '\u{1100}'..='\u{11ff}' | '\u{2e80}'..='\u{9fff}' | '\u{a960}'..='\u{a97f}'
            | '\u{ac00}'..='\u{d7ff}' | '\u{f900}'..='\u{faff}' | '\u{ff00}'..='\u{ffef}'
            | '\u{20000}'..='\u{3ffff}')
    }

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
            let app = self.app.get_or_init(|| {
                let mut db = fontdb::Database::new();
                app_font_dirs().iter().for_each(|d| db.load_fonts_dir(d));
                db
            });
            if let Some(f) = pick(app, q) {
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
            let families: &[&str] = if is_eastern(letter) {
                &EASTERN
            } else {
                &HELPERS
            };
            families.iter().find_map(|family| {
                let near = FontQuery {
                    family: family.to_string(),
                    ..q.clone()
                };
                let found = self.load(pick(self.system(), &near)?, near.family)?;
                let has = drawn_by(&found)(letter);
                has.then_some(found)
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
