//! Which way text runs, and which letters belong together.

use unicode_bidi::{BidiInfo, Level};

/// The direction level of each byte: odd ones run from right to left. `None` if all of it runs from
/// left to right, like most text.
///
/// P-touch Editor's lines always start at the left, whatever their first letter is.
pub(crate) fn levels(text: &str) -> Option<Vec<u8>> {
    let turns = |c: char| {
        matches!(c, '\u{590}'..='\u{8ff}' | '\u{200f}' | '\u{202b}' | '\u{202e}' | '\u{2067}'
            | '\u{fb1d}'..='\u{fdff}' | '\u{fe70}'..='\u{fefc}' | '\u{10800}'..='\u{10fff}'
            | '\u{1e800}'..='\u{1efff}')
    };
    if !text.chars().any(turns) {
        return None;
    }
    let info = BidiInfo::new(text, Some(Level::ltr()));
    Some(info.levels.iter().map(|l| l.number()).collect())
}

/// Puts the pieces of a line, each with its level, in the order they're seen in.
pub(crate) fn reorder<T>(pieces: &mut [T], level: impl Fn(&T) -> u8) {
    let highest = pieces.iter().map(&level).max().unwrap_or(0);
    for l in (1..=highest).rev() {
        let mut i = 0;
        while i < pieces.len() {
            let n = pieces[i..].iter().take_while(|p| level(p) >= l).count();
            pieces[i..i + n].reverse();
            i += n + 1;
        }
    }
}

/// Letters that are shaped together and look best in one font. 0 is for Latin letters, digits,
/// signs and everything else.
pub(crate) fn script(c: char) -> u32 {
    match u32::from(c) {
        0x370..=0x3ff | 0x1f00..=0x1fff => 1,
        0x400..=0x52f | 0x1c80..=0x1c8f | 0x2de0..=0x2dff | 0xa640..=0xa69f => 2,
        0x530..=0x58f | 0xfb13..=0xfb17 => 3,
        0x590..=0x5ff | 0xfb1d..=0xfb4f => 4,
        0x600..=0x6ff | 0x750..=0x77f | 0x870..=0x8ff | 0xfb50..=0xfdff | 0xfe70..=0xfefc => 5,
        // One each for the scripts of South and Southeast Asia.
        n @ 0x700..=0x109f => 0x100 + n / 0x80,
        0x10a0..=0x10ff | 0x1c90..=0x1cbf | 0x2d00..=0x2d2f => 6,
        0x1100..=0x11ff | 0x3130..=0x318f | 0xa960..=0xa97f | 0xac00..=0xd7ff => 7,
        n @ (0x1200..=0x1cff | 0xa800..=0xabff) => 0x200 + n / 0x80,
        0x2e80..=0x312f | 0x3190..=0x9fff | 0xf900..=0xfaff | 0xfe30..=0xfe4f | 0xff00..=0xffef => {
            8
        }
        0x20000..=0x3ffff => 8,
        n @ 0x10000..=0x1cfff => 0x1000 + n / 0x100,
        _ => 0,
    }
}

/// Whether a character changes the word before it, and so has to be in the same font. Two letters
/// of a country make a flag.
pub(crate) fn joins(word: &str, c: char) -> bool {
    let flag = |c| matches!(c, '\u{1f1e6}'..='\u{1f1ff}');
    let mut letters = word.chars();
    word.ends_with('\u{200d}')
        || (flag(c) && letters.next().is_some_and(flag) && letters.next().is_none())
        || matches!(c, '\u{200d}' | '\u{300}'..='\u{36f}' | '\u{1ab0}'..='\u{1aff}'
            | '\u{1dc0}'..='\u{1dff}' | '\u{20d0}'..='\u{20ff}' | '\u{fe00}'..='\u{fe0f}'
            | '\u{fe20}'..='\u{fe2f}' | '\u{1f3fb}'..='\u{1f3ff}' | '\u{e0020}'..='\u{e007f}')
}

/// Whether a line may break between two letters without a space or a hyphen there: beside Chinese,
/// Japanese, Korean, and the scripts of Southeast Asia that have no spaces. Any sign can start the
/// next line, as in P-touch Editor.
pub(crate) fn may_break(before: char, after: char) -> bool {
    let wide = |c| {
        matches!(script(c), 7 | 8)
            || matches!(c, '\u{e00}'..='\u{eff}' | '\u{1000}'..='\u{109f}' | '\u{1780}'..='\u{17ff}')
    };
    (wide(before) || wide(after)) && !after.is_whitespace()
}

/// Whether to show a letter as a picture if there's one: most emoji, and signs that ask for it.
pub(crate) fn is_emoji(word: &str) -> bool {
    // Those of the older signs that are pictures unless something says they aren't.
    const PICTURES: &str = "⌚⌛⏩⏪⏫⏬⏰⏳◽◾☔☕♈♉♊♋♌♍♎♏♐♑♒♓♿⚓⚡⚪⚫⚽⚾⛄⛅⛎⛔⛪⛲⛳⛵⛺⛽✅✊✋✨❌❎❓❔❕❗➕➖➗➰➿⬛⬜⭐⭕";
    !word.contains('\u{fe0e}')
        && word.chars().any(|c| match c {
            '\u{fe0f}' | '\u{20e3}' | '\u{1f000}'..='\u{1faff}' => true,
            '\u{2300}'..='\u{2bff}' => PICTURES.contains(c),
            _ => false,
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The words of a line as they're seen, from left to right. Those that run the other way are in
    /// brackets.
    fn seen(text: &str) -> String {
        let levels = levels(text).unwrap_or(vec![0; text.len()]);
        let mut pieces: Vec<(u8, String)> = vec![];
        for (i, c) in text.char_indices() {
            match pieces.last_mut() {
                Some((l, s)) if *l == levels[i] => s.push(c),
                _ => pieces.push((levels[i], c.into())),
            }
        }
        reorder(&mut pieces, |p| p.0);
        let show = |(l, s): (u8, String)| if l % 2 == 1 { format!("[{s}]") } else { s };
        pieces.into_iter().map(show).collect()
    }

    #[test]
    fn numbers_are_never_turned() {
        assert_eq!(seen("Rack 42 (ab)"), "Rack 42 (ab)");
        let (peace, world) = (
            "\u{5e9}\u{5dc}\u{5d5}\u{5dd}",
            "\u{5e2}\u{5d5}\u{5dc}\u{5dd}",
        );
        assert_eq!(
            seen(&format!("{peace} {world}")),
            format!("[{peace} {world}]")
        );
        assert_eq!(seen(&format!("{peace} 123")), format!("123[{peace} ]"));
        assert_eq!(
            seen(&format!("Rack {peace} 42 (ab)")),
            format!("Rack 42[{peace} ] (ab)")
        );
        // A line starts at the left, even with a word that runs from the right.
        assert_eq!(
            seen(&format!("{peace} Rack 42")),
            format!("[{peace}] Rack 42")
        );
        let (number, digits) = ("\u{631}\u{642}\u{645}", "\u{661}\u{662}\u{663}");
        assert_eq!(
            seen(&format!("{number} {digits} 456")),
            format!("456[ ]{digits}[{number} ]")
        );
    }

    #[test]
    fn lines_break_between_letters_that_need_no_spaces() {
        let lines = |text: &str| {
            let mut out = String::new();
            let mut before = None;
            for c in text.chars() {
                if before.is_some_and(|b| may_break(b, c)) {
                    out.push('|');
                }
                out.push(c);
                before = Some(c);
            }
            out
        };
        assert_eq!(lines("room 2nd"), "room 2nd");
        assert_eq!(lines("日本、語"), "日|本|、|語");
        assert_eq!(lines("「日」(A)本"), "「|日|」|(A)|本");
        assert_eq!(lines("기가 A"), "기|가 A");
    }

    #[test]
    fn signs_are_emoji_if_they_ask_for_it() {
        for (word, emoji) in [
            ("\u{1f600}", true),
            ("\u{26a1}", true),
            ("\u{26a1}\u{fe0e}", false),
            ("\u{2714}", false),
            ("\u{2714}\u{fe0f}", true),
            ("1\u{fe0f}\u{20e3}", true),
            ("1", false),
        ] {
            assert_eq!(is_emoji(word), emoji, "{word}");
        }
    }
}
