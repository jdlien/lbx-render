//! DataMatrix codes (ECC 200), with the choices the standard leaves open made the way Brother
//! makes them: when to change between the six ways of writing data, and how to end them.

/// Rows, columns, regions down and across, codewords of data and of error correction, and the
/// blocks those are shared between.
struct Size(usize, usize, usize, usize, usize, usize, usize);

const SQUARES: [Size; 24] = [
    Size(10, 10, 1, 1, 3, 5, 1),
    Size(12, 12, 1, 1, 5, 7, 1),
    Size(14, 14, 1, 1, 8, 10, 1),
    Size(16, 16, 1, 1, 12, 12, 1),
    Size(18, 18, 1, 1, 18, 14, 1),
    Size(20, 20, 1, 1, 22, 18, 1),
    Size(22, 22, 1, 1, 30, 20, 1),
    Size(24, 24, 1, 1, 36, 24, 1),
    Size(26, 26, 1, 1, 44, 28, 1),
    Size(32, 32, 2, 2, 62, 36, 1),
    Size(36, 36, 2, 2, 86, 42, 1),
    Size(40, 40, 2, 2, 114, 48, 1),
    Size(44, 44, 2, 2, 144, 56, 1),
    Size(48, 48, 2, 2, 174, 68, 1),
    Size(52, 52, 2, 2, 204, 84, 2),
    Size(64, 64, 4, 4, 280, 112, 2),
    Size(72, 72, 4, 4, 368, 144, 4),
    Size(80, 80, 4, 4, 456, 192, 4),
    Size(88, 88, 4, 4, 576, 224, 4),
    Size(96, 96, 4, 4, 696, 272, 4),
    Size(104, 104, 4, 4, 816, 336, 6),
    Size(120, 120, 6, 6, 1050, 408, 6),
    Size(132, 132, 6, 6, 1304, 496, 8),
    Size(144, 144, 6, 6, 1558, 620, 10),
];
const RECTANGLES: [Size; 6] = [
    Size(8, 18, 1, 1, 5, 7, 1),
    Size(8, 32, 1, 2, 10, 11, 1),
    Size(12, 26, 1, 1, 16, 14, 1),
    Size(12, 36, 1, 2, 22, 18, 1),
    Size(16, 36, 1, 2, 32, 24, 1),
    Size(16, 48, 1, 2, 49, 28, 1),
];
/// The most letters that can fit: digits, two to a codeword.
const LONGEST: usize = 2 * 1558;

// Characters are numbers up to 255, and these.
pub(crate) const FNC1: u16 = 256;
pub(crate) const MACRO_05: u16 = 257;
pub(crate) const MACRO_06: u16 = 258;

/// Ways of writing data. `Text` is `C40` with the cases swapped.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Ascii,
    C40,
    Text,
    X12,
    Edifact,
    Base256,
}
use Mode::*;

const UNLATCH: u8 = 254;
const PAD: u8 = 129;

/// Modules per row, and whether each is dark, row by row. `None` if there's nothing to encode or
/// it doesn't fit.
pub(crate) fn encode(data: &[u16], rectangle: bool) -> Option<(usize, Vec<bool>)> {
    if data.is_empty() || data.len() > LONGEST {
        return None;
    }
    let sizes: &[Size] = if rectangle { &RECTANGLES } else { &SQUARES };
    let mut w = Writer {
        data,
        at: 0,
        out: vec![],
        sizes,
    };
    w.write()?;
    let size = w.size(0)?;
    let mut out = w.out;
    if out.len() < size.4 {
        out.push(PAD);
    }
    while out.len() < size.4 {
        let v = usize::from(PAD) + 149 * (out.len() + 1) % 253 + 1;
        out.push(if v > 254 { v - 254 } else { v } as u8);
    }
    correct(&mut out, size);
    Some((size.1, modules(&out, size)))
}

struct Writer<'a> {
    data: &'a [u16],
    at: usize,
    out: Vec<u8>,
    sizes: &'static [Size],
}

impl Writer<'_> {
    /// The smallest size with room for `more` codewords.
    fn size(&self, more: usize) -> Option<&'static Size> {
        self.sizes.iter().find(|s| s.4 >= self.out.len() + more)
    }

    /// Room left if `more` codewords are the last.
    fn room(&self, more: usize) -> Option<usize> {
        self.size(more).map(|s| s.4 - self.out.len() - more)
    }

    fn write(&mut self) -> Option<()> {
        while self.at < self.data.len() {
            let rest = &self.data[self.at..];
            let mode = match next_mode(self.data, self.at, Ascii) {
                _ if digits(rest).is_some() => Ascii,
                // Good for most of what follows, but not for this.
                X12 if !rest.iter().take(3).all(|c| in_x12(*c)) => Ascii,
                Edifact if !rest.iter().take(4).all(|c| in_edifact(*c)) => Ascii,
                mode => mode,
            };
            match mode {
                Ascii => self.ascii(1),
                C40 | Text | X12 => {
                    self.out.push(match mode {
                        C40 => 230,
                        X12 => 238,
                        _ => 239,
                    });
                    self.threes(mode)?;
                }
                Edifact => {
                    self.out.push(240);
                    self.edifact();
                }
                Base256 => {
                    self.out.push(231);
                    self.base256();
                }
            }
            // Too long already.
            self.size(0)?;
        }
        Some(())
    }

    /// The next `n` characters, or pairs of digits.
    fn ascii(&mut self, n: usize) {
        for _ in 0..n {
            let rest = &self.data[self.at..];
            let Some(&c) = rest.first() else { return };
            if let Some(pair) = digits(rest) {
                self.out.push(130 + pair);
                self.at += 2;
                continue;
            }
            match c {
                FNC1 => self.out.push(232),
                MACRO_05 => self.out.push(236),
                MACRO_06 => self.out.push(237),
                128..=255 => self.out.extend([235, (c - 127) as u8]),
                _ => self.out.push(c as u8 + 1),
            }
            self.at += 1;
        }
    }

    /// Back to ASCII, though not if the code is full after `more` codewords.
    fn unlatch(&mut self, more: usize) -> Option<()> {
        if self.room(more)? > 0 {
            self.out.push(UNLATCH);
        }
        Some(())
    }

    /// C40, Text and X12: three values in two codewords.
    fn threes(&mut self, mode: Mode) -> Option<()> {
        let mut values: Vec<u8> = Vec::with_capacity(8);
        loop {
            while let [a, b, c, ..] = values[..] {
                self.three([a, b, c]);
                values.drain(..3);
            }
            let rest = &self.data[self.at..];
            match (values.len(), rest) {
                (0, []) => return self.unlatch(0),
                // The last one is shorter by itself.
                (0, [c]) if *c < 128 => {
                    self.unlatch(1)?;
                    self.ascii(1);
                    return Some(());
                }
                (0, _) if next_mode(self.data, self.at, mode) != mode => {
                    self.out.push(UNLATCH);
                    return Some(());
                }
                // Half a letter is left. Brother writes the plain letter again.
                (1, []) => {
                    let last = self.data.last().map_or(0, |c| (c & 127) as u8);
                    self.unlatch(1)?;
                    self.out.push(last + 1);
                    return Some(());
                }
                (_, []) => {
                    self.three([values[0], values[1], 0]);
                    return self.unlatch(0);
                }
                _ => {}
            }
            if mode == X12 {
                let three = rest.get(..3).filter(|t| t.iter().all(|c| in_x12(*c)));
                let Some(three) = three else {
                    self.out.push(UNLATCH);
                    if rest.len() < 3 {
                        self.ascii(rest.len());
                    }
                    return Some(());
                };
                values.extend(three.iter().map(|c| match *c as u8 {
                    b'\r' => 0,
                    b'*' => 1,
                    b'>' => 2,
                    b' ' => 3,
                    c @ b'0'..=b'9' => c - b'0' + 4,
                    c => c.wrapping_sub(b'A').wrapping_add(14),
                }));
                self.at += 3;
            } else {
                let (v, n) = values_of(rest[0], mode == Text);
                values.extend(&v[..n]);
                self.at += 1;
            }
        }
    }

    fn three(&mut self, v: [u8; 3]) {
        let v = v.map(u16::from);
        self.out
            .extend((1600 * v[0] + 40 * v[1] + v[2] + 1).to_be_bytes());
    }

    /// Four characters in three codewords.
    fn edifact(&mut self) {
        loop {
            let rest = &self.data[self.at..];
            // In the last two codewords, the last two characters are written plainly.
            if rest.len() <= 2 {
                let codewords = match digits(rest) {
                    Some(_) => 1,
                    None => rest
                        .iter()
                        .map(|c| 1 + usize::from((128..256).contains(c)))
                        .sum(),
                };
                if self.room(codewords).is_some_and(|r| r + codewords <= 2) {
                    return self.ascii(rest.len());
                }
            }
            let n = rest.len().min(4);
            if !rest[..n].iter().all(|c| in_edifact(*c)) {
                self.out.push(31 << 2);
                return;
            }
            let mut four = [0; 4];
            for (v, c) in four.iter_mut().zip(rest) {
                *v = u32::from(*c) & 63;
            }
            if n < 4 {
                four[n] = 31;
            }
            let bits = four.iter().fold(0, |b, v| b << 6 | v).to_be_bytes();
            self.out.extend(&bits[1..][..(n + 1).min(3)]);
            self.at += n;
            if n < 4 {
                return;
            }
            if self.at < self.data.len() && next_mode(self.data, self.at, Edifact) != Edifact {
                self.out.push(31 << 2);
                return;
            }
        }
    }

    /// Bytes, after how many there are.
    fn base256(&mut self) {
        let start = self.at;
        self.at += 1;
        while self.at < self.data.len() && next_mode(self.data, self.at, Base256) == Base256 {
            self.at += 1;
        }
        let bytes = &self.data[start..self.at];
        let n = bytes.len();
        // 0 is up to the end of the code.
        let to_end = self.at == self.data.len() && self.room(n + 1) == Some(0);
        let length = match n {
            _ if to_end => vec![0],
            0..=249 => vec![n],
            _ => vec![249 + n / 250, n % 250],
        };
        let bytes = bytes.iter().map(|c| match *c {
            FNC1 => 232,
            // The standard has no macros here. Brother writes this.
            MACRO_05 | MACRO_06 => 255,
            c => usize::from(c),
        });
        for v in length.into_iter().chain(bytes) {
            let v = v + 149 * (self.out.len() + 1) % 255 + 1;
            self.out.push((v % 256) as u8);
        }
    }
}

/// The number that two digits make.
fn digits(rest: &[u16]) -> Option<u8> {
    let digit = |i: usize| {
        let c = u8::try_from(*rest.get(i)?).ok()?;
        c.is_ascii_digit().then(|| c - b'0')
    };
    Some(10 * digit(0)? + digit(1)?)
}

fn in_x12(c: u16) -> bool {
    matches!(
        u8::try_from(c),
        Ok(b'\r' | b'*' | b'>' | b' ' | b'0'..=b'9' | b'A'..=b'Z')
    )
}

fn in_edifact(c: u16) -> bool {
    (32..=94).contains(&c)
}

/// A character's values in C40 or Text, and how many there are.
fn values_of(c: u16, text: bool) -> ([u8; 4], usize) {
    let Ok(c) = u8::try_from(c) else {
        return ([1, 27, 0, 0], 2);
    };
    if c > 127 {
        let (v, n) = values_of(u16::from(c - 128), text);
        return ([1, 30, v[0], v[1]], n + 2);
    }
    let short = |v| ([v, 0, 0, 0], 1);
    let long = |set, v| ([set, v, 0, 0], 2);
    match c {
        b' ' => short(3),
        b'0'..=b'9' => short(c - b'0' + 4),
        b'A'..=b'Z' if !text => short(c - b'A' + 14),
        b'a'..=b'z' if text => short(c - b'a' + 14),
        0..=31 => long(0, c),
        b'!'..=b'/' => long(1, c - b'!'),
        b':'..=b'@' => long(1, c - b':' + 15),
        b'['..=b'_' => long(1, c - b'[' + 22),
        b'A'..=b'Z' => long(2, c - b'A' + 1),
        _ => long(2, c - b'`'),
    }
}

/// The best way to go on from `at`, by the standard's look-ahead. Counts are twelfths of a
/// codeword.
fn next_mode(data: &[u16], at: usize, now: Mode) -> Mode {
    const ORDER: [Mode; 6] = [Ascii, C40, Text, X12, Edifact, Base256];
    let mut n: [u32; 6] = if now == Ascii {
        [0, 12, 12, 12, 12, 15]
    } else {
        [12, 24, 24, 24, 24, 27]
    };
    if now != Ascii {
        n[now as usize] = 0;
    }
    let least = |n: &[u32; 6], but: &[Mode]| {
        let others = ORDER.iter().filter(|m| !but.contains(m));
        others.map(|m| n[*m as usize]).min().unwrap_or(0)
    };
    for (i, &c) in data[at..].iter().enumerate() {
        let extended = (128..256).contains(&c);
        let plain = u8::try_from(c).ok();
        n[0] = if plain.is_some_and(|c| c.is_ascii_digit()) {
            n[0] + 6
        } else {
            n[0].div_ceil(12) * 12 + if extended { 24 } else { 12 }
        };
        n[1] += 8 * values_of(c, false).1 as u32;
        n[2] += 8 * values_of(c, true).1 as u32;
        n[3] += match extended {
            _ if in_x12(c) => 8,
            true => 52,
            false => 40,
        };
        n[4] += match extended {
            _ if in_edifact(c) => 9,
            true => 51,
            false => 39,
        };
        n[5] += if c == FNC1 { 48 } else { 12 };
        if c > FNC1 {
            // Macros can't go in these at all.
            n[1..5].iter_mut().for_each(|n| *n += 12_000);
        }
        if i < 3 {
            continue;
        }
        if n[0] + 12 <= least(&n, &[Ascii]) {
            return Ascii;
        }
        if n[5] + 12 <= n[0] || n[5] + 12 < least(&n, &[Ascii, Base256]) {
            return Base256;
        }
        for m in [Edifact, Text, X12] {
            if n[m as usize] + 12 < least(&n, &[m]) {
                return m;
            }
        }
        if n[1] + 12 < least(&n, &[C40, X12]) {
            if n[1] < n[3] {
                return C40;
            }
            if n[1] == n[3] {
                // As good, unless something comes that only X12 has.
                let mut rest = data[at + i + 1..].iter();
                let first = rest.find(|c| !in_x12(**c) || [13, 42, 62].contains(*c));
                return if first.is_some_and(|c| in_x12(*c)) {
                    X12
                } else {
                    C40
                };
            }
        }
    }
    // It all ends before there's a winner.
    let n = n.map(|n| n.div_ceil(12));
    if n[now as usize] <= least(&n, &[now]) {
        return now;
    }
    if n[0] <= least(&n, &[Ascii]) {
        return Ascii;
    }
    let best = [Base256, Edifact, Text, X12];
    best.into_iter()
        .find(|m| n[*m as usize] < least(&n, &[*m]))
        .unwrap_or(C40)
}

/// Adds the Reed-Solomon codewords.
fn correct(out: &mut Vec<u8>, size: &Size) {
    let Size(.., data, extra, blocks) = *size;
    let mut power = [0u8; 510];
    let mut log = [0usize; 256];
    let mut v = 1u16;
    for i in 0..255 {
        (power[i], power[i + 255]) = (v as u8, v as u8);
        log[usize::from(v)] = i;
        v <<= 1;
        if v > 255 {
            v ^= 301;
        }
    }
    let times = |a: u8, b: usize| match a {
        0 => 0,
        _ => power[log[usize::from(a)] + b],
    };
    let each = extra / blocks;
    // The product of (x + 2^i), without its first 1.
    let mut factors = vec![0u8; each];
    for i in 1..=each {
        for j in (0..i).rev() {
            let before = match j {
                0 => 1,
                _ => factors[j - 1],
            };
            factors[j] ^= times(before, i);
        }
    }
    out.resize(data + extra, 0);
    for b in 0..blocks {
        let mut rest = vec![0u8; each + 1];
        for i in (b..data).step_by(blocks) {
            let f = out[i] ^ rest[0];
            for j in 0..each {
                rest[j] = rest[j + 1];
                if f != 0 && factors[j] != 0 {
                    rest[j] ^= times(factors[j], log[usize::from(f)]);
                }
            }
        }
        for (i, v) in rest[..each].iter().enumerate() {
            out[data + b + i * blocks] = *v;
        }
    }
}

/// Where the bits go: the edges of each region, and the codewords in L shapes in between.
fn modules(codewords: &[u8], size: &Size) -> Vec<bool> {
    let Size(rows, cols, down, across, ..) = *size;
    let (h, w) = (rows / down, cols / across);
    let inside = place(codewords, rows - 2 * down, cols - 2 * across);
    let mut dark = Vec::with_capacity(rows * cols);
    for y in 0..rows {
        for x in 0..cols {
            let (i, j) = (y % h, x % w);
            dark.push(if j == 0 || i == h - 1 {
                true
            } else if i == 0 {
                j % 2 == 0
            } else if j == w - 1 {
                i % 2 == 1
            } else {
                inside[(y - 2 * (y / h) - 1) * (cols - 2 * across) + x - 2 * (x / w) - 1]
            });
        }
    }
    dark
}

/// The standard's walk up and down the diagonals.
fn place(codewords: &[u8], rows: usize, cols: usize) -> Vec<bool> {
    let (h, w) = (rows as isize, cols as isize);
    let mut cells: Vec<Option<bool>> = vec![None; rows * cols];
    let mut words = codewords.iter();
    // Bits from the highest, at places that may be past an edge and come back in on the other.
    let mut put = |cells: &mut Vec<Option<bool>>, at: [(isize, isize); 8]| {
        let word = words.next().copied().unwrap_or(0);
        for (bit, (mut r, mut c)) in at.into_iter().enumerate() {
            if r < 0 {
                r += h;
                c += 4 - (h + 4) % 8;
            }
            if c < 0 {
                c += w;
                r += 4 - (w + 4) % 8;
            }
            if let Some(cell) = cells.get_mut((r * w + c) as usize) {
                *cell = Some(word >> (7 - bit) & 1 == 1);
            }
        }
    };
    let shape = |r: isize, c: isize| {
        [
            (2, 2),
            (2, 1),
            (1, 2),
            (1, 1),
            (1, 0),
            (0, 2),
            (0, 1),
            (0, 0),
        ]
        .map(|(i, j)| (r - i, c - j))
    };
    let free = |cells: &[Option<bool>], r: isize, c: isize| cells[(r * w + c) as usize].is_none();
    let (b, e) = (h - 1, w - 1);
    let (mut r, mut c) = (4, 0);
    while r < h || c < w {
        // Four corners are special.
        if r == h && c == 0 {
            let corner = [
                (b, 0),
                (b, 1),
                (b, 2),
                (0, e - 1),
                (0, e),
                (1, e),
                (2, e),
                (3, e),
            ];
            put(&mut cells, corner);
        }
        if r == h - 2 && c == 0 && w % 4 != 0 {
            let top = [(0, e - 3), (0, e - 2), (0, e - 1), (0, e), (1, e)];
            let [q, s, t, u, v] = top;
            put(&mut cells, [(b - 2, 0), (b - 1, 0), (b, 0), q, s, t, u, v]);
        }
        if r == h - 2 && c == 0 && w % 8 == 4 {
            let side = [(0, e - 1), (0, e), (1, e), (2, e), (3, e)];
            let [q, s, t, u, v] = side;
            put(&mut cells, [(b - 2, 0), (b - 1, 0), (b, 0), q, s, t, u, v]);
        }
        if r == h + 4 && c == 2 && w % 8 == 0 {
            let top = [
                (0, e - 2),
                (0, e - 1),
                (0, e),
                (1, e - 2),
                (1, e - 1),
                (1, e),
            ];
            let [q, s, t, u, v, x] = top;
            put(&mut cells, [(b, 0), (b, e), q, s, t, u, v, x]);
        }
        loop {
            if r < h && c >= 0 && free(&cells, r, c) {
                put(&mut cells, shape(r, c));
            }
            (r, c) = (r - 2, c + 2);
            if r < 0 || c >= w {
                break;
            }
        }
        (r, c) = (r + 1, c + 3);
        loop {
            if r >= 0 && c < w && free(&cells, r, c) {
                put(&mut cells, shape(r, c));
            }
            (r, c) = (r + 2, c - 2);
            if r >= h || c < 0 {
                break;
            }
        }
        (r, c) = (r + 3, c + 1);
    }
    // Some sizes leave four modules in the last corner.
    let corner = |i: usize| {
        let (y, x) = (i / cols, i % cols);
        (rows - 1 - y) == (cols - 1 - x)
    };
    let cells = cells.into_iter().enumerate();
    cells.map(|(i, v)| v.unwrap_or_else(|| corner(i))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chars(s: &str) -> Vec<u16> {
        s.chars().map(|c| c as u16).collect()
    }

    fn rows(data: &[u16], rectangle: bool) -> Vec<u32> {
        let (n, dark) = encode(data, rectangle).unwrap();
        let row = |r: &[bool]| r.iter().fold(0, |v, d| v << 1 | u32::from(*d));
        dark.chunks(n).map(row).collect()
    }

    /// Rows of modules as P-touch Editor draws them.
    #[test]
    #[rustfmt::skip]
    fn codes_match_p_touch_editor() {
        // ASCII, C40, Text, EDIFACT, X12 and bytes.
        for (data, expected) in [
            ("ABCDEF 123456", vec![
                0xaaaa, 0xb02f, 0x86b0, 0xb101, 0x9cb2, 0x84e3, 0xb820, 0x915b, 0xbc50, 0xc8eb, 0xc114, 0xc427,
                0xccee, 0x9315, 0xb85a, 0xffff,
            ]),
            ("HELLO WORLD 12", vec![
                0xaaaa, 0xca3f, 0x880c, 0xe9fd, 0xb9ca, 0xa1b7, 0xaed4, 0x81af, 0x9192, 0xe3f1, 0xdc3c, 0xc37d,
                0xe3bc, 0xb0dd, 0x85a2, 0xffff,
            ]),
            ("hello world", vec![
                0xaaaa, 0xca3f, 0x882c, 0xe937, 0xf8b4, 0xe4c7, 0xa874, 0x9937, 0x9e1e, 0xfa85, 0xd000, 0x9add,
                0xfb6c, 0x90ed, 0xa59a, 0xffff,
            ]),
            ("PRICE: $12.50/KG", vec![
                0x2aaaa, 0x2a1c1, 0x20632, 0x257ef, 0x2beae, 0x2ba09, 0x200a8, 0x249db, 0x26e26, 0x25101, 0x37a74,
                0x2f057, 0x2b7b0, 0x38aef, 0x351b2, 0x317b1, 0x2c7fa, 0x3ffff,
            ]),
            ("ABC>DEF*GHI 123", vec![
                0xaaaa, 0xa4c7, 0xb3e8, 0x9fd7, 0xd7c4, 0xb1af, 0xf754, 0xe0af, 0xb16e, 0xc3f3, 0xe1e2, 0xc4fb,
                0xc360, 0xa665, 0xb51a, 0xffff,
            ]),
            ("\u{e9}\u{e8}\u{fc}\u{df}\u{80}", vec![
                0x2aaa, 0x22e9, 0x3bf0, 0x26b1, 0x245a, 0x39c9, 0x2296, 0x3f27, 0x255c, 0x37d7, 0x28f6, 0x3ad1,
                0x3350, 0x3fff,
            ]),
        ] {
            assert_eq!(rows(&chars(data), false), expected, "{data}");
        }
        assert_eq!(
            rows(&chars("AB-12"), true),
            [0x2aaaa, 0x2e3d3, 0x22dde, 0x2c45b, 0x28fd8, 0x2275b, 0x2b658, 0x3ffff]
        );
        assert_eq!(
            rows(&[&[MACRO_05], &chars("ABC")[..]].concat(), false),
            [0xaaa, 0xac7, 0x8a4, 0xa1d, 0xd30, 0xa6b, 0xd70, 0xf95, 0xe58, 0xb35, 0x842, 0xfff]
        );
        assert_eq!(
            rows(&[&[FNC1], &chars("01012345678901")[..]].concat(), false),
            [
                0x2aaa, 0x3379, 0x2230, 0x2ea7, 0x3fe6, 0x2169, 0x3bc4, 0x3bc7, 0x3884, 0x2cd1, 0x2192, 0x285d,
                0x3308, 0x3fff,
            ]
        );
    }

    /// Every size, full of digits: a hash (FNV-1a) of the modules P-touch Editor draws.
    #[test]
    #[rustfmt::skip]
    fn sizes_match_p_touch_editor() {
        let hashes: [u64; 30] = [
            0x227b12c927c6708c, 0xe72a46ba9e54d038, 0xca4a495409162d2c, 0x3128ea1d02531926, 0xe8cc7413bd04e593,
            0x4debe163d362a906, 0x66c01f655518db82, 0xdb55b3f704d26031, 0x56da7be252cd52e9, 0x325a4de6f90d4c7c,
            0xff54a6d0db4d290e, 0x4a54856216c95241, 0x15958af1536d7544, 0xa92328f5efd02d9f, 0x711e6c770f1dd542,
            0x9823f9b81240bc16, 0x18fe1e2bed3c4ae9, 0x0dc8773b1bf47e45, 0xc63a3beccec26e29, 0x5478b9d3ede4d4c5,
            0x72ad4b449f2456a8, 0x2df37d6ba9a0e841, 0x85f6aecc4a7a702d, 0xd40d2d78834184bf, 0x6cb9521be4aeb539,
            0xa29287014cc9ad20, 0x928447830330d254, 0x8057c39fa16d0e73, 0xb50ee0df64f66c4f, 0x6ef28033fb7a94dd,
        ];
        let digits = |n: usize| (0..n).map(|i| 48 + (i as u16 * 7) % 10).collect::<Vec<_>>();
        for (size, expected) in SQUARES.iter().chain(&RECTANGLES).zip(hashes) {
            let Size(rows, cols, .., data, _, _) = *size;
            let (n, dark) = encode(&digits(2 * data), rows != cols).unwrap();
            assert_eq!((n, dark.len()), (cols, rows * cols));
            let hash = dark.iter().fold(0xcbf29ce484222325, |h: u64, d| {
                (h ^ u64::from(*d)).wrapping_mul(0x100000001b3)
            });
            assert_eq!(hash, expected, "{rows} by {cols}");
        }
        assert_eq!(encode(&digits(2 * 1558 + 1), false), None);
        assert_eq!(encode(&digits(2 * 49 + 1), true), None);
        assert_eq!(encode(&[], false), None);
    }

    #[test]
    fn any_data_is_encoded_or_refused() {
        // Every pair of kinds, at every length that ends differently.
        let kinds = [*b"AB", *b"ab", *b"12", *b"*>", *b"./", [200, 255], [0, 31]];
        for a in kinds {
            for b in kinds {
                for n in 1..60 {
                    let data: Vec<u16> = (0..n)
                        .map(|i| u16::from(if i < n / 2 { a } else { b }[i % 2]))
                        .collect();
                    for first in [None, Some(FNC1), Some(MACRO_06)] {
                        let data: Vec<u16> =
                            first.into_iter().chain(data.iter().copied()).collect();
                        assert!(encode(&data, false).is_some(), "{data:?}");
                        encode(&data, true);
                    }
                }
            }
        }
        assert_eq!(encode(&[255; 3000], false), None);
        assert_eq!(encode(&[u16::from(b'a'); 2400], false), None);
    }
}
