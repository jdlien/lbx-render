//! The barcodes of the United States Postal Service. Their size is fixed.

/// How a bar goes up and down from the middle, or not.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Bar {
    pub up: bool,
    pub down: bool,
}

/// POSTNET: tall and short bars, `true` for tall. `None` if the data doesn't suit it.
pub(crate) fn postnet(data: &str) -> Option<Vec<bool>> {
    // Two of five bars are tall, from 0 to 9.
    const DIGITS: [u8; 10] = [
        0b11000, 0b00011, 0b00101, 0b00110, 0b01001, 0b01010, 0b01100, 0b10001, 0b10010, 0b10100,
    ];
    let digits = digits(data)?;
    // What's more than one of the three lengths is left out.
    let n = [11, 9, 5].into_iter().find(|n| digits.len() >= *n)?;
    let digits = &digits[..n];
    let sum: u32 = digits.iter().map(|d| u32::from(*d)).sum();
    let check = ((10 - sum % 10) % 10) as u8;
    let mut bars = vec![true];
    for d in digits.iter().chain([&check]) {
        let code = DIGITS[usize::from(*d)];
        bars.extend((0..5).rev().map(|i| code >> i & 1 == 1));
    }
    bars.push(true);
    Some(bars)
}

/// Where each of the 65 bars gets its upper half from, then its lower half: thirteen bits of the
/// first of ten characters, then of the second, and so on.
#[rustfmt::skip]
const HALVES: [u8; 130] = [
    55, 0, 34, 89, 40, 77, 21, 128, 114, 97, 17, 38, 2, 85, 61, 110, 33,
    126, 67, 47, 4, 13, 51, 98, 62, 87, 104, 124, 36, 5, 72, 22, 123, 60,
    41, 116, 79, 95, 15, 26, 53, 44, 121, 71, 103, 105, 39, 9, 30, 20, 57,
    10, 119, 19, 100, 11, 28, 64, 84, 46, 96, 24, 117, 68, 106, 93, 23, 129,
    70, 113, 1, 31, 56, 81, 48, 76, 109, 127, 92, 45, 3, 82, 14, 101, 52,
    80, 115, 125, 32, 66, 25, 94, 73, 58, 43, 108, 102, 78, 6, 27, 74, 63,
    122, 42, 7, 16, 88, 111, 37, 8, 54, 75, 120, 83, 99, 65, 29, 90, 50,
    112, 69, 18, 118, 107, 91, 59, 12, 35, 86, 49,
];

/// Intelligent Mail: 65 bars. `None` if the data doesn't suit it. Only digits count, and no more
/// than the longest kind has.
pub(crate) fn intelligent_mail(data: &str) -> Option<Vec<Bar>> {
    let digits: String = data.chars().filter(char::is_ascii_digit).take(31).collect();
    let digits = self::digits(&digits)?;
    let (tracking, zip) = digits.split_at_checked(20)?;
    // Shorter postal codes come first.
    let before = match zip.len() {
        0 => 0,
        5 => 1,
        9 => 100_001,
        11 => 1_000_100_001,
        _ => return None,
    };
    if tracking[1] > 4 {
        return None;
    }
    let number = |v: u128, d: &u8| v * 10 + u128::from(*d);
    let mut value = zip.iter().fold(0, number) + if zip.is_empty() { 0 } else { before };
    value = value * 10 + u128::from(tracking[0]);
    value = value * 5 + u128::from(tracking[1]);
    value = tracking[2..].iter().fold(value, number);

    let check = remainder(value);
    let mut words = [0; 10];
    words[9] = (value % 636) as usize * 2;
    value /= 636;
    for w in words[1..9].iter_mut().rev() {
        *w = (value % 1365) as usize;
        value /= 1365;
    }
    words[0] = value as usize + if check >> 10 & 1 == 1 { 659 } else { 0 };

    let (five, two) = (characters(5, 1287), characters(2, 78));
    let mut bits = [false; 130];
    for (i, w) in words.into_iter().enumerate() {
        let mut c = *five.get(w).or_else(|| two.get(w.checked_sub(1287)?))?;
        if check >> i & 1 == 1 {
            c ^= 0x1fff;
        }
        for (j, bit) in bits[13 * i..][..13].iter_mut().enumerate() {
            *bit = c >> j & 1 == 1;
        }
    }
    let half = |i: usize| bits[usize::from(HALVES[i])];
    let bar = |i| Bar {
        up: half(i),
        down: half(65 + i),
    };
    Some((0..65).map(bar).collect())
}

/// The eleven bits that check a value of 102.
fn remainder(value: u128) -> u32 {
    (0..102).rev().fold(0x7ff, |r, i| {
        let bit = (value >> i & 1) as u32;
        let next = r << 1 & 0x7ff;
        if r >> 10 ^ bit == 1 {
            next ^ 0x735
        } else {
            next
        }
    })
}

/// All numbers of thirteen bits with `ones` of them set, each beside its mirror image. Those that
/// are their own come last, from the end.
fn characters(ones: u32, size: usize) -> Vec<u16> {
    let mut all = Vec::with_capacity(size);
    let mut same = vec![];
    for v in (0..1u16 << 13).filter(|v| v.count_ones() == ones) {
        let mirror = v.reverse_bits() >> 3;
        match mirror.cmp(&v) {
            std::cmp::Ordering::Less => {}
            std::cmp::Ordering::Equal => same.push(v),
            std::cmp::Ordering::Greater => all.extend([v, mirror]),
        }
    }
    all.extend(same.into_iter().rev());
    all
}

/// The digits, if that's all there is.
fn digits(data: &str) -> Option<Vec<u8>> {
    let digit = |c: char| c.to_digit(10).map(|d| d as u8);
    data.chars().map(digit).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn postnet_matches_p_touch_editor() {
        let drawn = |data: &str| -> Option<String> {
            let bars = postnet(data)?;
            Some(bars.iter().map(|b| if *b { '|' } else { '.' }).collect())
        };
        let five = "|...||..|.|..||..|..|.|.|..|.|.|";
        let nine = "|...||..|.|..||..|..|.|.|..||..|...||..|.|.|...|.|.|";
        let eleven = "|...||..|.|..||..|..|.|.|..||..|...||..|.|.|..||......||.|..||";
        for (data, bars) in [
            ("12345", five),
            ("12345678", five),
            ("123456789", nine),
            ("1234567890", nine),
            ("12345678901", eleven),
            ("123456789012", eleven),
        ] {
            assert_eq!(drawn(data).as_deref(), Some(bars), "{data}");
        }
        for data in ["", "1234", "A2345", "12345-6789"] {
            assert_eq!(drawn(data), None, "{data}");
        }
    }

    #[test]
    fn intelligent_mail_matches_p_touch_editor() {
        // 0 goes up, 3 down, 1 both ways and 2 neither.
        let drawn = |data: &str| -> Option<String> {
            let number = |b: &Bar| match (b.up, b.down) {
                (true, false) => '0',
                (true, true) => '1',
                (false, false) => '2',
                (false, true) => '3',
            };
            Some(intelligent_mail(data)?.iter().map(number).collect())
        };
        for (data, bars) in [
            (
                "01234567094987654321",
                "02210223220320022323202230133103131211111202100002311230031213232",
            ),
            (
                "0123456709498765432101234",
                "32201033221232121323303030103102331200013220310002313231033323112",
            ),
            (
                "01234567094987654321012345678",
                "03122013222210220320002121202300013303020232322313230203032311210",
            ),
            (
                "0123456709498765432101234567891",
                "00321131230320030021323300033232230103033321113322203100031230030",
            ),
        ] {
            assert_eq!(drawn(data).as_deref(), Some(bars), "{data}");
        }
        let spaced = "01 234 567094 987654321-01234 ";
        assert_eq!(drawn(spaced), drawn("0123456709498765432101234"));
        for data in ["", "12345", "99999999999999999999", "012345670949876543211"] {
            assert_eq!(drawn(data), None, "{data}");
        }
    }
}
