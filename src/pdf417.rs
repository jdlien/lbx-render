//! PDF417 codes, with the choices the standard leaves open made the way Brother makes them: the
//! shape, how data is packed, and how much error correction there is.

use crate::pdf417_patterns::PATTERNS;

/// What a label asks for. `None` is left to us.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Options {
    pub rows: Option<usize>,
    pub cols: Option<usize>,
    pub level: Option<u32>,
    /// Without the marks at the right end.
    pub truncated: bool,
}

/// The most codewords in one code, and the most rows and columns.
const MOST: usize = 928;
const MOST_ROWS: usize = 90;
const MOST_COLS: usize = 30;
/// More letters than fit, whatever they are.
const LONGEST: usize = 2_710;

const START: u32 = 0b1_1111_1110_1010_1000;
const STOP: u32 = 0b11_1111_1010_0010_1001;

const TEXT: u16 = 900;
const BYTES: u16 = 901;
const NUMBER: u16 = 902;
/// One byte, and then back to text.
const ONE_BYTE: u16 = 913;
/// Bytes, a multiple of six.
const SIXES: u16 = 924;
const PAD: u16 = 900;

/// Modules per row, and whether each is dark, row by row. `None` if there's nothing to encode or
/// it doesn't fit.
pub(crate) fn encode(data: &[u8], o: Options) -> Option<(usize, Vec<bool>)> {
    if data.is_empty() || data.len() > LONGEST {
        return None;
    }
    let packed = pack(data);
    // With its own length in front.
    let needed = packed.len() + 1;
    let mut level = o.level.unwrap_or(match data.len() {
        0..=80 => 2,
        81..=320 => 3,
        321..=640 => 4,
        _ => 5,
    });
    let (rows, cols) = shape(needed + (2 << level), o)?;
    let all = rows * cols;
    if all > MOST {
        return None;
    }
    // Room to spare goes to error correction first.
    while level < 8 && needed + (4 << level) <= all {
        level += 1;
    }
    let mut words = vec![(all - (2 << level)) as u16];
    words.extend(packed);
    words.resize(all - (2 << level), PAD);
    correct(&mut words, 2 << level);

    let width = 17 * cols + if o.truncated { 35 } else { 69 };
    let mut dark = Vec::with_capacity(rows * width);
    let mut put = |v: u32, n: u32| dark.extend((0..n).rev().map(|i| v >> i & 1 == 1));
    for (r, row) in words.chunks(cols).enumerate() {
        let set = &PATTERNS[r % 3];
        // Each row says a third of what a scanner has to know about the shape.
        let facts = [
            (rows - 1) / 3,
            level as usize * 3 + (rows - 1) % 3,
            cols - 1,
        ];
        let mark = |i: usize| (r / 3 * 30 + facts[i % 3]) as u16;
        let pattern = |v: u16| 1 << 16 | u32::from(set[usize::from(v)]) << 1;
        put(START, 17);
        put(pattern(mark(r)), 17);
        for v in row {
            put(pattern(*v), 17);
        }
        if o.truncated {
            put(1, 1);
        } else {
            put(pattern(mark(r + 2)), 17);
            put(STOP, 18);
        }
    }
    Some((width, dark))
}

/// Rows and columns with room for so many codewords.
fn shape(needed: usize, o: Options) -> Option<(usize, usize)> {
    if o.rows.is_some_and(|r| r > MOST_ROWS) || o.cols.is_some_and(|c| c > MOST_COLS) {
        return None;
    }
    let rows_for = |c: usize| needed.div_ceil(c).max(3);
    match (o.rows, o.cols) {
        (Some(r), Some(c)) => (r * c >= needed).then_some((r, c)),
        (Some(r), None) => Some((r, needed.div_ceil(r))).filter(|s| s.1 <= MOST_COLS),
        (None, Some(c)) => Some((rows_for(c), c)).filter(|s| s.0 <= MOST_ROWS),
        // As close as possible to 28% as high as it's wide, if rows were three modules high. They
        // needn't be.
        (None, None) => (1..=MOST_COLS)
            .map(|c| (rows_for(c), c))
            .filter(|(r, c)| *r <= MOST_ROWS && r * c <= MOST)
            .min_by(|a, b| {
                let off = |(r, c): &(usize, usize)| {
                    let width = 17 * c + if o.truncated { 35 } else { 69 };
                    ((300 * r).abs_diff(28 * width), width)
                };
                let ((a, wide_a), (b, wide_b)) = (off(a), off(b));
                (a * wide_b).cmp(&(b * wide_a))
            }),
    }
}

/// Places in this list are the values in the sub-mode for digits. A space is 26.
const MIXED: &[u8] = b"0123456789&\r\t,:#-.$/+%*=^";
/// And in the one for punctuation.
const PUNCTUATION: &[u8] = b";<>@[\\]_`~!\r\t,:\n-.$/\"|*()?{}'";

fn place(list: &[u8], c: u8) -> Option<u8> {
    list.iter().position(|l| *l == c).map(|i| i as u8)
}

fn is_text(c: u8) -> bool {
    matches!(c, b'\t' | b'\n' | b'\r' | b' '..=b'~')
}

fn run(data: &[u8], f: impl Fn(u8) -> bool) -> usize {
    data.iter().take_while(|c| f(**c)).count()
}

fn pack(data: &[u8]) -> Vec<u16> {
    let mut out = vec![];
    let mut mode = TEXT;
    let mut case = Case::Upper;
    let mut at = 0;
    while let rest @ [_, ..] = &data[at..] {
        let digits = run(rest, |c| c.is_ascii_digit());
        let text = run(rest, is_text);
        // Digits alone between other things need fewer to be worth a change of mode.
        let alone = digits == text && digits >= if mode == TEXT { 8 } else { 5 };
        if digits >= 14 || alone {
            out.push(NUMBER);
            number(&rest[..digits], &mut out);
            mode = NUMBER;
            at += digits;
        } else if text >= 5 || text == rest.len() {
            // Up to the next long number.
            let mut n = 0;
            while n < text {
                let digits = run(&rest[n..], |c| c.is_ascii_digit());
                if digits >= 14 {
                    break;
                }
                n += digits.max(1);
            }
            if mode != TEXT {
                out.push(TEXT);
                (mode, case) = (TEXT, Case::Upper);
            }
            case = letters(&rest[..n], case, n == rest.len(), &mut out);
            at += n;
        } else {
            // Up to the next piece of text that's worth it.
            let more =
                |n: usize| rest.len() > n && run(&rest[n..][..5.min(rest.len() - n)], is_text) < 5;
            let mut n = 1;
            while more(n) {
                n += 1;
            }
            let bytes = &rest[..n];
            if let ([c], TEXT) = (bytes, mode) {
                out.extend([ONE_BYTE, u16::from(*c)]);
            } else {
                mode = if n % 6 == 0 { SIXES } else { BYTES };
                out.push(mode);
                let (sixes, left) = bytes.as_chunks::<6>();
                for six in sixes {
                    let mut v = six.iter().fold(0, |v, c| v << 8 | u64::from(*c));
                    let mut five = [0; 5];
                    for w in five.iter_mut().rev() {
                        *w = (v % 900) as u16;
                        v /= 900;
                    }
                    out.extend(five);
                }
                out.extend(left.iter().map(|c| u16::from(*c)));
            }
            at += n;
        }
    }
    out
}

/// Digits, up to 44 at a time, as one long number with a 1 in front.
fn number(digits: &[u8], out: &mut Vec<u16>) {
    for part in digits.chunks(44) {
        let mut value = vec![1u32];
        value.extend(part.iter().map(|d| u32::from(d - b'0')));
        let start = out.len();
        while value.iter().any(|d| *d > 0) {
            let mut rest = 0;
            for d in &mut value {
                let v = rest * 10 + *d;
                (*d, rest) = (v / 900, v % 900);
            }
            out.push(rest as u16);
        }
        out[start..].reverse();
    }
}

/// The sub-modes of text.
#[derive(Clone, Copy, PartialEq)]
enum Case {
    Upper,
    Lower,
    Mixed,
    Punctuation,
}

/// Text, two values to a codeword. `last` if nothing comes after it. Says which sub-mode it ends in.
fn letters(text: &[u8], mut case: Case, last: bool, out: &mut Vec<u16>) -> Case {
    use Case::*;
    let mut values: Vec<u8> = Vec::with_capacity(2 * text.len());
    let mut at = 0;
    while let rest @ [c, ..] = &text[at..] {
        let c = *c;
        // Written as it is, in the sub-mode we're in?
        let plain = match (case, c) {
            (Upper | Lower | Mixed, b' ') => Some(26),
            (Upper, b'A'..=b'Z') => Some(c - b'A'),
            (Lower, b'a'..=b'z') => Some(c - b'a'),
            (Mixed, _) => place(MIXED, c),
            (Punctuation, _) => place(PUNCTUATION, c),
            _ => None,
        };
        if let Some(v) = plain {
            values.push(v);
            at += 1;
            continue;
        }
        if case == Punctuation {
            values.push(29);
            case = Upper;
            continue;
        }
        match place(PUNCTUATION, c) {
            Some(v) => {
                // A few are shifted one by one.
                let n = run(rest, |c| place(PUNCTUATION, c).is_some());
                if n >= 4 || (case == Mixed && last && n == rest.len()) {
                    if case != Mixed {
                        values.push(28);
                    }
                    values.push(25);
                    case = Punctuation;
                } else {
                    values.extend([29, v]);
                    at += 1;
                }
            }
            None if c.is_ascii_lowercase() => {
                values.push(27);
                case = Lower;
            }
            None if c.is_ascii_uppercase() => {
                if case == Mixed {
                    values.push(28);
                    case = Upper;
                } else if run(rest, |c| c == b' ' || c.is_ascii_uppercase()) >= 5 {
                    values.extend([28, 28]);
                    case = Upper;
                } else {
                    values.extend([27, c - b'A']);
                    at += 1;
                }
            }
            None => {
                values.push(28);
                case = Mixed;
            }
        }
    }
    let pair = |p: &[u8]| 30 * u16::from(p[0]) + u16::from(p.get(1).copied().unwrap_or(29));
    out.extend(values.chunks(2).map(pair));
    // The filler for an odd number also leaves the sub-mode for punctuation.
    if case == Punctuation && values.len() % 2 == 1 {
        case = Upper;
    }
    case
}

/// Adds so many codewords of error correction: Reed-Solomon, counting to 929.
fn correct(words: &mut Vec<u16>, extra: usize) {
    const P: u32 = 929;
    // The product of (x - 3^i), without its first 1.
    let mut factors = vec![0u32; extra];
    let mut root = 1;
    for i in 1..=extra {
        root = root * 3 % P;
        for j in (0..i).rev() {
            let before = if j == 0 { 1 } else { factors[j - 1] };
            factors[j] = (factors[j] + (P - before) * root) % P;
        }
    }
    let mut rest = vec![0u32; extra + 1];
    for w in words.iter() {
        let f = (u32::from(*w) + rest[0]) % P;
        for j in 0..extra {
            rest[j] = (rest[j + 1] + (P - f) * factors[j]) % P;
        }
    }
    words.extend(rest[..extra].iter().map(|v| ((P - v) % P) as u16));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Codes as P-touch Editor draws them: data, rows, columns and error correction if they're
    /// fixed, truncated, then modules across, rows, and a hash (FNV-1a) of the modules.
    #[test]
    #[rustfmt::skip]
    fn codes_match_p_touch_editor() {
        let digits = "0123456789".repeat(10);
        let words = "PDF417 ".repeat(30);
        for (data, rows, cols, level, truncated, width, high, expected) in [
            ("ABC", None, None, None, false, 86, 11, 0x56d1d943117207a9),
            ("HELLO WORLD 12", None, None, None, false, 103, 9, 0x6e2241db8191af95),
            ("Hello, World! 100%", None, None, None, false, 103, 11, 0x53d71d8606bd8096),
            ("oSpFaoGGkGOGMjOUkuEi", None, None, None, false, 120, 9, 0x62420c36f0c20554),
            ("It costs $12.50 (or so): \"cheap\"?!", None, None, None, false, 120, 11, 0xe59f362aca5c7417),
            ("78002999", None, None, None, false, 103, 7, 0xc703377ae7c91025),
            ("ABC78002999946135280ABC", None, None, None, false, 103, 11, 0x748535a2b9d38e49),
            ("A\u{e9}B", None, None, None, false, 103, 7, 0x4d80f09eb19a5a48),
            ("\u{e9}\u{e8}\u{fc}\u{df}\u{e7}\u{f1}\u{e9} caf\u{e9} 12345", None, None, None, false, 120, 9, 0x9c6604bdd7982a43),
            (&digits, None, None, None, false, 137, 14, 0x6e64348958f513d3),
            (&words, None, None, None, false, 205, 19, 0x5f9941bfd2143f0d),
            ("ABC", Some(5), None, Some(0), false, 86, 5, 0x8d97f2fd1223be36),
            ("ABC", None, Some(6), Some(4), false, 171, 6, 0x07ec6304c005a431),
            ("ABC", Some(9), Some(4), None, false, 137, 9, 0x193f031f433fcef8),
            ("HELLO WORLD 12", None, None, None, true, 86, 6, 0xe8753e59e4e89ecb),
        ] {
            let data: Vec<u8> = data.chars().map(|c| c as u8).collect();
            let options = Options { rows, cols, level, truncated };
            let (n, dark) = encode(&data, options).unwrap();
            assert_eq!((n, dark.len() / n), (width, high));
            let hash = dark.iter().fold(0xcbf29ce484222325, |h: u64, d| {
                (h ^ u64::from(*d)).wrapping_mul(0x100000001b3)
            });
            assert_eq!(hash, expected, "{data:?}");
        }
    }

    #[test]
    fn filler_leaves_punctuation() {
        // Two latches and five signs are an odd number of values, so a filler follows. After it,
        // the capitals need no latch.
        let odd = pack(b";;;;;\xe9AAAAAA");
        assert_eq!(odd, [865, 0, 0, 29, ONE_BYTE, 233, 0, 0, 0]);
        let even = pack(b";;;;;;\xe9AAAAAA");
        assert_eq!(even, [865, 0, 0, 0, ONE_BYTE, 233, 870, 0, 0, 29]);
    }

    #[test]
    fn what_does_not_fit_is_refused() {
        let of = |n: usize, o: Options| encode(&vec![b'A'; n], o).map(|(w, d)| (w, d.len() / w));
        let o = Options::default();
        assert_eq!(of(0, o), None);
        assert!(of(1_600, o).is_some());
        assert_eq!(of(1_900, o), None);
        assert_eq!(of(50_000, o), None);
        let fixed = |rows, cols| Options { rows, cols, ..o };
        assert_eq!(of(3, fixed(Some(2), Some(2))), None);
        assert_eq!(of(3, fixed(Some(91), None)), None);
        assert_eq!(of(3, fixed(None, Some(31))), None);
        assert_eq!(of(3, fixed(Some(usize::MAX), Some(usize::MAX))), None);
        assert_eq!(of(3, fixed(Some(90), Some(30))), None);
    }

    #[test]
    fn any_data_is_encoded() {
        let kinds: [&[u8]; 7] = [b"AB", b"ab", b"12", b";<", b",-", &[200, 255], &[0, 31]];
        for a in kinds {
            for b in kinds {
                for n in 1..50 {
                    let data: Vec<u8> = (0..n)
                        .map(|i| if i % 17 < n / 3 { a } else { b }[i % 2])
                        .collect();
                    assert!(encode(&data, Options::default()).is_some());
                }
            }
        }
    }
}
