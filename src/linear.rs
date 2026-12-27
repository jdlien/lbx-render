//! Linear barcodes: from data to bars, measured in modules. Nothing here knows about labels.

/// What a bar does below the others.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Reach {
    Normal,
    /// Goes down between the digits.
    Guard,
    /// Part of the small code beside a book's, which starts lower.
    AddOn,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Bar {
    pub x: f64,
    pub w: f64,
    pub reach: Reach,
}

#[derive(Debug, PartialEq)]
pub(crate) struct Code {
    pub bars: Vec<Bar>,
    /// Modules from the first bar to the end, with any gap after the last character.
    pub width: f64,
    /// What's printed below, check digits and all.
    pub text: String,
}

/// How a label asks for its data to be treated.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Options {
    /// A wide bar, in narrow ones.
    pub wide: f64,
    pub check: bool,
    /// Data is cut to this, or filled up with zeros if `zeros`.
    pub length: Option<usize>,
    pub zeros: bool,
    /// Around a Codabar code.
    pub start_stop: char,
    pub remove_parentheses: bool,
}

/// `None` if this isn't a linear code we know. `Some(None)` if the data doesn't suit it: P-touch
/// Editor shows "Invalid" then, and prints nothing.
pub(crate) fn encode(protocol: &str, data: &str, o: Options) -> Option<Option<Code>> {
    let encoder = match protocol {
        "CODE128" => code128,
        "EAN128" => ean128,
        "CODE39" => code39,
        "CODABAR" => codabar,
        "ITF25" => itf,
        "LASERBARCODE" => laser,
        "EAN13" => ean13,
        "EAN8" => ean8,
        "UPCA" => upca,
        "UPCE" => upce,
        "ISBN2" => |d: &str, _| book(d, 2),
        "ISBN5" => |d: &str, _| book(d, 5),
        _ => return None,
    };
    // Codabar's own letters don't count towards its length.
    let data = if protocol == "CODABAR" {
        data.trim_matches(|c: char| c.is_ascii_alphabetic())
    } else {
        data
    };
    let known = |c: char| c.is_ascii() || FNC1.contains(c);
    if !data.chars().all(known) || data.is_empty() {
        return Some(None);
    }
    let long = data.chars().count();
    let data = match o.length {
        Some(n) if long > n => data.chars().take(n).collect(),
        Some(n) if long < n && o.zeros => format!("{data:0>n$}"),
        Some(n) if long < n => return Some(None),
        _ => data.to_string(),
    };
    Some(encoder(&data, o))
}

#[derive(Default)]
struct Bars {
    bars: Vec<Bar>,
    x: f64,
}

impl Bars {
    /// Widths of bars and spaces by turns, starting with a bar.
    fn put(&mut self, widths: impl IntoIterator<Item = f64>, reach: Reach) {
        self.turns(widths, true, reach);
    }
    fn turns(&mut self, widths: impl IntoIterator<Item = f64>, bar_first: bool, reach: Reach) {
        let mut bar = bar_first;
        for w in widths {
            if bar {
                self.bars.push(Bar {
                    x: self.x,
                    w,
                    reach,
                });
            }
            self.x += w;
            bar = !bar;
        }
    }
    fn done(self, text: impl Into<String>) -> Option<Code> {
        Some(Code {
            bars: self.bars,
            width: self.x,
            text: text.into(),
        })
    }
}

/// "2122" to widths.
fn widths(s: &str) -> impl Iterator<Item = f64> + '_ {
    s.bytes().map(|b| f64::from(b - b'0'))
}

/// The low `n` bits, first to last: wide for 1, narrow for 0.
fn bits(v: u16, n: u32, wide: f64) -> impl Iterator<Item = f64> {
    (0..n)
        .rev()
        .map(move |i| if v >> i & 1 == 1 { wide } else { 1.0 })
}

fn digits(s: &str) -> Option<Vec<usize>> {
    s.bytes()
        .map(|b| b.is_ascii_digit().then(|| usize::from(b - b'0')))
        .collect()
}

fn text(d: &[usize]) -> String {
    d.iter().map(ToString::to_string).collect()
}

/// The usual check digit: every other digit counts three times, from the last.
fn check_digit(d: &[usize]) -> usize {
    let sum: usize = d
        .iter()
        .rev()
        .enumerate()
        .map(|(i, d)| if i % 2 == 0 { 3 * d } else { *d })
        .sum();
    (10 - sum % 10) % 10
}

// ---- Code 128 ----

#[rustfmt::skip]
const CODE128: [&str; 107] = [
    "212222", "222122", "222221", "121223", "121322", "131222", "122213", "122312", "132212", "221213",
    "221312", "231212", "112232", "122132", "122231", "113222", "123122", "123221", "223211", "221132",
    "221231", "213212", "223112", "312131", "311222", "321122", "321221", "312212", "322112", "322211",
    "212123", "212321", "232121", "111323", "131123", "131321", "112313", "132113", "132311", "211313",
    "231113", "231311", "112133", "112331", "132131", "113123", "113321", "133121", "313121", "211331",
    "231131", "213113", "213311", "213131", "311123", "311321", "331121", "312113", "312311", "332111",
    "314111", "221411", "431111", "111224", "111422", "121124", "121421", "141122", "141221", "112214",
    "112412", "122114", "122411", "142112", "142211", "241211", "221114", "413111", "241112", "134111",
    "111242", "121142", "121241", "114212", "124112", "124211", "411212", "421112", "421211", "212141",
    "214121", "412121", "111143", "111341", "131141", "114113", "114311", "411113", "411311", "113141",
    "114131", "311141", "411131", "211412", "211214", "211232", "2331112",
];
const F1: usize = 102;
const SHIFT: usize = 98;
const TO_C: usize = 99;
const TO_B: usize = 100;
const TO_A: usize = 101;
const START_A: usize = 103;
const START_B: usize = 104;
const START_C: usize = 105;
const STOP: usize = 106;

/// An FNC1 in the data. XML can't have this character, so no label has it.
pub(crate) const FNC1: &str = "\u{ffff}";

#[derive(Clone, Copy, PartialEq)]
enum Set {
    A,
    B,
    C,
}

fn code128(data: &str, _: Options) -> Option<Code> {
    code128_with(data, data, false)
}

/// Code 128 that starts by saying it holds GS1 data.
fn ean128(data: &str, o: Options) -> Option<Code> {
    let plain: String = if o.remove_parentheses {
        data.chars().filter(|c| !"()".contains(*c)).collect()
    } else {
        data.into()
    };
    code128_with(&plain, data, true)
}

fn code128_with(data: &str, shown: &str, gs1: bool) -> Option<Code> {
    // Bytes above 127 stand for an FNC1.
    let bytes = data.chars().map(|c| match u8::try_from(c) {
        Ok(c) if c < 128 => Some(c),
        _ => FNC1.starts_with(c).then_some(255),
    });
    let data: Vec<u8> = bytes.collect::<Option<_>>()?;
    if data.is_empty() {
        return None;
    }
    // Set A has control characters and set B small letters. Whichever comes first decides.
    let a_first = |i: usize| {
        let only = |c: &&u8| **c < 32 || (96..128).contains(*c);
        data.get(i..)?.iter().find(only).map(|c| *c < 32)
    };
    let set = |i: usize| match a_first(i) {
        Some(true) => Set::A,
        _ => Set::B,
    };
    let run = |i: usize| data[i..].iter().take_while(|b| b.is_ascii_digit()).count();
    // Four digits or more go in set C, two at a time. Shorter codes are possible, but this is how
    // Brother does it.
    let mut now = if run(0) >= 4 { Set::C } else { set(0) };
    let mut codes = vec![match now {
        Set::A => START_A,
        Set::B => START_B,
        Set::C => START_C,
    }];
    if gs1 {
        codes.push(F1);
    }
    let mut i = 0;
    while i < data.len() {
        let (c, n) = (data[i], run(i));
        if now == Set::C {
            if n >= 2 {
                codes.push(usize::from(c - b'0') * 10 + usize::from(data[i + 1] - b'0'));
                i += 2;
                continue;
            }
            now = set(i);
            codes.push(if now == Set::A { TO_A } else { TO_B });
        } else if n >= 4 && n % 2 == 0 {
            codes.push(TO_C);
            now = Set::C;
            continue;
        }
        let fits = match now {
            Set::A => !(96..128).contains(&c),
            _ => c >= 32,
        };
        if !fits {
            // Just this one, if the next that matters is back in this set.
            let other = if now == Set::A { Set::B } else { Set::A };
            let back = a_first(i + 1).is_some_and(|a| a == (now == Set::A));
            if back {
                codes.push(SHIFT);
            } else {
                codes.push(if other == Set::A { TO_A } else { TO_B });
                now = other;
            }
        }
        codes.push(match c {
            0..=31 => usize::from(c) + 64,
            32..=127 => usize::from(c) - 32,
            _ => F1,
        });
        i += 1;
    }
    let sum: usize = codes.iter().enumerate().map(|(i, c)| i.max(1) * c).sum();
    codes.extend([sum % 103, STOP]);
    let mut b = Bars::default();
    for c in codes {
        b.put(widths(CODE128[c]), Reach::Normal);
    }
    // The digits below leave out what isn't a letter.
    let shown = shown.chars();
    b.done(
        shown
            .filter(|c| !c.is_control() && !FNC1.contains(*c))
            .collect::<String>(),
    )
}

// ---- Code 39 ----

const CODE39: &[u8; 44] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ-. $/+%*";
#[rustfmt::skip]
const CODE39_BITS: [u16; 44] = [
    0x034, 0x121, 0x061, 0x160, 0x031, 0x130, 0x070, 0x025, 0x124, 0x064, 0x109, 0x049, 0x148, 0x019, 0x118,
    0x058, 0x00d, 0x10c, 0x04c, 0x01c, 0x103, 0x043, 0x142, 0x013, 0x112, 0x052, 0x007, 0x106, 0x046, 0x016,
    0x181, 0x0c1, 0x1c0, 0x091, 0x190, 0x0d0, 0x085, 0x184, 0x0c4, 0x0a8, 0x0a2, 0x08a, 0x02a, 0x094,
];

fn code39(data: &str, o: Options) -> Option<Code> {
    let mut shown = data.to_ascii_uppercase();
    let place = |b: u8| CODE39[..43].iter().position(|c| *c == b);
    let places: Vec<usize> = shown.bytes().map(place).collect::<Option<_>>()?;
    if o.check {
        shown.push(char::from(CODE39[places.iter().sum::<usize>() % 43]));
    }
    let shown = format!("*{shown}*");
    let mut b = Bars::default();
    for c in shown.bytes() {
        let i = CODE39.iter().position(|x| *x == c)?;
        b.put(bits(CODE39_BITS[i], 9, o.wide), Reach::Normal);
        b.x += 1.0;
    }
    b.done(shown)
}

// ---- Codabar ----

const CODABAR: &[u8; 20] = b"0123456789-$:/.+ABCD";
#[rustfmt::skip]
const CODABAR_BITS: [u16; 20] = [
    0x03, 0x06, 0x09, 0x60, 0x12, 0x42, 0x21, 0x24, 0x30, 0x48,
    0x0c, 0x18, 0x45, 0x51, 0x54, 0x15, 0x1a, 0x29, 0x0b, 0x0e,
];

fn codabar(data: &str, o: Options) -> Option<Code> {
    let place = |b: u8| CODABAR.iter().position(|c| *c == b);
    let ends = place(o.start_stop as u8).filter(|p| *p >= 16)?;
    let mut places = vec![ends];
    for b in data.bytes() {
        places.push(place(b).filter(|p| *p < 16)?);
    }
    if o.check {
        let sum = places.iter().sum::<usize>() + ends;
        places.push((16 - sum % 16) % 16);
    }
    places.push(ends);
    let mut b = Bars::default();
    for p in &places {
        b.put(bits(CODABAR_BITS[*p], 7, o.wide), Reach::Normal);
        b.x += 1.0;
    }
    b.done(
        places
            .iter()
            .map(|p| char::from(CODABAR[*p]))
            .collect::<String>(),
    )
}

// ---- Interleaved 2 of 5 ----

const ITF: [u16; 10] = [0x06, 0x11, 0x09, 0x18, 0x05, 0x14, 0x0c, 0x03, 0x12, 0x0a];

fn itf(data: &str, o: Options) -> Option<Code> {
    let mut d = digits(data)?;
    if o.check {
        d.push(check_digit(&d));
    }
    if d.len() % 2 == 1 {
        d.insert(0, 0);
    }
    itf_bars(&d, o.wide)
}

/// The code on parcels: 15 digits and the last digit of their sum, always with bars 1 to 3.
fn laser(data: &str, _: Options) -> Option<Code> {
    let mut d = digits(data)?;
    d.truncate(15);
    if d.len() < 15 {
        return None;
    }
    d.push(d.iter().sum::<usize>() % 10);
    itf_bars(&d, 3.0)
}

fn itf_bars(d: &[usize], wide: f64) -> Option<Code> {
    let mut b = Bars::default();
    b.put([1.0; 4], Reach::Normal);
    for pair in d.as_chunks::<2>().0 {
        // One digit in the bars, the next in the spaces between them.
        let (bars, spaces) = (bits(ITF[pair[0]], 5, wide), bits(ITF[pair[1]], 5, wide));
        b.put(bars.zip(spaces).flat_map(|(x, y)| [x, y]), Reach::Normal);
    }
    b.put([wide, 1.0, 1.0], Reach::Normal);
    b.done(text(d))
}

// ---- EAN and UPC ----

/// Widths for the left half, where they start with a space. The right half uses the same ones
/// starting with a bar, and "even" digits are these backwards.
const EAN: [[u8; 4]; 10] = [
    [3, 2, 1, 1],
    [2, 2, 2, 1],
    [2, 1, 2, 2],
    [1, 4, 1, 1],
    [1, 1, 3, 2],
    [1, 2, 3, 1],
    [1, 1, 1, 4],
    [1, 3, 1, 2],
    [1, 2, 1, 3],
    [3, 1, 1, 2],
];
/// Which of the six left digits are even, by the first digit of an EAN-13.
const EAN13_EVEN: [u8; 10] = [0x00, 0x0b, 0x0d, 0x0e, 0x13, 0x19, 0x1c, 0x15, 0x16, 0x1a];
/// The same for UPC-E, by check digit.
const UPCE_EVEN: [u8; 10] = [0x38, 0x34, 0x32, 0x31, 0x2c, 0x26, 0x23, 0x2a, 0x29, 0x25];
/// And for the five digits beside a book's code, by their checksum.
const FIVE_EVEN: [u8; 10] = [0x18, 0x14, 0x12, 0x11, 0x0c, 0x06, 0x03, 0x0a, 0x09, 0x05];

impl Bars {
    fn ean_digit(&mut self, d: usize, even: bool, bar_first: bool, reach: Reach) {
        let mut w = EAN[d].map(f64::from);
        if even {
            w.reverse();
        }
        self.turns(w, bar_first, reach);
    }
    /// `even` has a bit for each digit, the first one highest.
    fn left(&mut self, d: &[usize], even: u8, reach: impl Fn(usize) -> Reach) {
        for (i, x) in d.iter().enumerate() {
            let e = even >> (d.len() - 1 - i) & 1 == 1;
            self.ean_digit(*x, e, false, reach(i));
        }
    }
    fn middle(&mut self) {
        self.turns([1.0; 5], false, Reach::Guard);
    }
}

/// The first `n` digits and their check digit. A check digit in the data is worked out again.
fn with_check(data: &str, n: usize) -> Option<Vec<usize>> {
    let mut d = digits(data)?;
    if d.len() < n {
        return None;
    }
    d.truncate(n);
    d.push(check_digit(&d));
    Some(d)
}

fn ean13(data: &str, _: Options) -> Option<Code> {
    let d = with_check(data, 12)?;
    ean13_bars(&d).done(text(&d))
}

fn ean13_bars(d: &[usize]) -> Bars {
    let mut b = Bars::default();
    b.put([1.0; 3], Reach::Guard);
    b.left(&d[1..7], EAN13_EVEN[d[0]], |_| Reach::Normal);
    b.middle();
    for x in &d[7..] {
        b.ean_digit(*x, false, true, Reach::Normal);
    }
    b.put([1.0; 3], Reach::Guard);
    b
}

fn upca(data: &str, _: Options) -> Option<Code> {
    let d = with_check(data, 11)?;
    let mut b = Bars::default();
    // The first and last digits stand outside, so their bars go all the way down.
    b.put([1.0; 3], Reach::Guard);
    let outer = |yes| if yes { Reach::Guard } else { Reach::Normal };
    b.left(&d[..6], 0, |i| outer(i == 0));
    b.middle();
    for (i, x) in d[6..].iter().enumerate() {
        b.ean_digit(*x, false, true, outer(i == 5));
    }
    b.put([1.0; 3], Reach::Guard);
    b.done(text(&d))
}

fn ean8(data: &str, _: Options) -> Option<Code> {
    let d = with_check(data, 7)?;
    let mut b = Bars::default();
    b.put([1.0; 3], Reach::Guard);
    b.left(&d[..4], 0, |_| Reach::Normal);
    b.middle();
    for x in &d[4..] {
        b.ean_digit(*x, false, true, Reach::Normal);
    }
    b.put([1.0; 3], Reach::Guard);
    b.done(text(&d))
}

/// Takes the first six digits, whatever else there is. The number system is always 0.
fn upce(data: &str, _: Options) -> Option<Code> {
    let mut d = digits(data)?;
    d.truncate(6);
    let [a, b, c, e, f, last] = d[..] else {
        return None;
    };
    // The check digit is that of the UPC-A this is short for.
    let long = match last {
        0..=2 => [0, a, b, last, 0, 0, 0, 0, c, e, f],
        3 => [0, a, b, c, 0, 0, 0, 0, 0, e, f],
        4 => [0, a, b, c, e, 0, 0, 0, 0, 0, f],
        _ => [0, a, b, c, e, f, 0, 0, 0, 0, last],
    };
    let check = check_digit(&long);
    let mut bars = Bars::default();
    bars.put([1.0; 3], Reach::Guard);
    bars.left(&d, UPCE_EVEN[check], |_| Reach::Normal);
    bars.turns([1.0; 6], false, Reach::Guard);
    d.insert(0, 0);
    d.push(check);
    bars.done(text(&d))
}

/// An EAN-13 with two or five more digits beside it.
fn book(data: &str, more: usize) -> Option<Code> {
    let d = digits(data)?;
    if d.len() < 12 + more {
        return None;
    }
    let main = with_check(&data[..12], 12)?;
    let extra = &d[d.len().min(12 + more) - more..][..more];
    let even = if more == 2 {
        ((extra[0] * 10 + extra[1]) % 4) as u8
    } else {
        let sum = extra
            .iter()
            .enumerate()
            .map(|(i, d)| if i % 2 == 0 { 3 * d } else { 9 * d });
        FIVE_EVEN[sum.sum::<usize>() % 10]
    };
    let mut b = ean13_bars(&main);
    b.x += 9.0;
    b.put([1.0, 1.0, 2.0], Reach::AddOn);
    for (i, x) in extra.iter().enumerate() {
        if i > 0 {
            b.turns([1.0, 1.0], false, Reach::AddOn);
        }
        b.ean_digit(*x, even >> (more - 1 - i) & 1 == 1, false, Reach::AddOn);
    }
    b.done(text(&main) + &text(extra))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options(check: bool, wide: f64) -> Options {
        Options {
            wide,
            check,
            length: None,
            zeros: false,
            start_stop: 'B',
            remove_parentheses: true,
        }
    }

    /// Bars and spaces by turns, as P-touch Editor draws them. Protocol, data, check digit, and
    /// the width of a wide bar.
    #[rustfmt::skip]
    const EXPECTED: [(&str, &str, bool, f64, &str); 25] = [
        ("CODE128", "ABC-1234", false, 3.0, "2112141113231311231313211221321131411122321311231311232331112"),
        ("CODE128", "AB12345CD", false, 3.0, "2112141113231311231232211131413121311131231141311313211123132412112331112"),
        ("CODE128", "12", false, 3.0, "2112141232212232113111232331112"),
        ("CODE128", "AB\u{1}2", false, 3.0, "2114121113231311231211242232113321112331112"),
        ("CODE128", "ab\u{1}cd", false, 3.0, "2112141211241214214113111211241411221412212131312331112"),
        ("CODE128", "ab\u{1}\u{2}\u{3}cd", false, 3.0, "2112141211241214213111411211241214211411221141311411221412211131232331112"),
        ("CODE128", "1234\u{1}56", false, 3.0, "2112321122321311233111411211242132122231123123112331112"),
        ("CODE128", "1234\u{ffff}5678", false, 3.0, "2112321122321311231141314111311131413311212411121213222331112"),
        ("CODE128", "12345ab", false, 3.0, "2112321122321311231141312132121211241214213111232331112"),
        ("EAN128", "(01)12345678901231(10)AB", false, 3.0, "2112324111312221221122321311233311212411122141211122322123212213121141311113231311232133112331112"),
        ("CODE39", "AB-1", true, 3.0, "131131311131111311311131131131131111313131131111311131331111131131311"),
        ("CODE39", "a $", false, 2.0, "1211212111211112112112211121111212121111121121211"),
        ("CODABAR", "A12-3A", true, 3.0, "1313113111113311111311311113311133111111313131111313113"),
        ("ITF25", "12345", false, 3.0, "1111131131311313331111311311331131311"),
        ("ITF25", "1234", true, 2.0, "1111121121211212221111211211211221211"),
        ("LASERBARCODE", "982597919074833", false, 3.0, "111113311133111331131131113111331313311131131131133311111113313333131131113131131113311"),
        ("EAN13", "4006381333931", false, 3.0, "11132111123111414113121122211111141114111411311214112221111"),
        ("EAN13", "978316148410", false, 3.0, "11113123121114122214111222111111113212131132222132113211111"),
        ("EAN8", "96385070", false, 3.0, "1113112111414111213111111231321113121132111"),
        ("UPCA", "03600029145", false, 3.0, "11132111411111432113211321111111212231122221113212312122111"),
        ("UPCE", "012345", false, 3.0, "111112322212212141123111231111111"),
        ("UPCE", "654321", false, 3.0, "111411112312311141122122221111111"),
        ("UPCE", "123459", false, 3.0, "111122221221411113213212113111111"),
        ("ISBN2", "97831614841012", false, 3.0, "1111312312111412221411122211111111321213113222213211321111191122221112122"),
        ("ISBN5", "97831614841012345", false, 3.0, "1111312312111412221411122211111111321213113222213211321111191121222112122111141111132111231"),
    ];

    #[test]
    fn bars_match_p_touch_editor() {
        for (protocol, data, check, wide, expected) in EXPECTED {
            let code = encode(protocol, data, options(check, wide))
                .unwrap()
                .unwrap();
            let mut drawn = String::new();
            for (i, b) in code.bars.iter().enumerate() {
                drawn += &b.w.to_string();
                if let Some(next) = code.bars.get(i + 1) {
                    drawn += &(next.x - b.x - b.w).to_string();
                }
            }
            assert_eq!(drawn, expected, "{protocol} {data}");
        }
    }

    #[test]
    fn data_that_does_not_suit_the_code_is_invalid() {
        for (protocol, data) in [
            ("EAN13", "12345"),
            ("EAN13", "40063A1333931"),
            ("ITF25", "12A4"),
            ("CODE39", "A_B"),
            ("CODE128", "é"),
            ("CODE128", ""),
            ("CODABAR", "12X4"),
            ("ISBN2", "978316148410"),
        ] {
            assert_eq!(
                encode(protocol, data, options(false, 3.0)),
                Some(None),
                "{protocol} {data}"
            );
        }
        assert_eq!(encode("MAXICODE", "1", options(false, 3.0)), None);
    }

    #[test]
    fn a_fixed_length_cuts_or_fills() {
        let with = |data: &str, length, zeros| {
            let o = Options {
                length: Some(length),
                zeros,
                ..options(false, 3.0)
            };
            encode("ITF25", data, o).unwrap().map(|c| c.text)
        };
        assert_eq!(with("12", 8, true).as_deref(), Some("00000012"));
        assert_eq!(with("12", 8, false), None);
        assert_eq!(with("1234567890", 8, false).as_deref(), Some("12345678"));
    }
}
