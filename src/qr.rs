//! QR codes, with the choices the standard leaves open made the way Brother makes them.

use crate::model::QrLevel;
use qrcode::bits::Bits;
use qrcode::canvas::{Canvas, MaskPattern};
use qrcode::optimize::{Optimizer, Parser, Segment};
use qrcode::types::{Color, EcLevel, Mode, QrResult, Version};

const MASKS: [MaskPattern; 8] = [
    MaskPattern::Checkerboard,
    MaskPattern::HorizontalLines,
    MaskPattern::VerticalLines,
    MaskPattern::DiagonalLines,
    MaskPattern::LargeCheckerboard,
    MaskPattern::Fields,
    MaskPattern::Diamonds,
    MaskPattern::Meadow,
];

/// Modules per side, and whether each is dark, row by row. `None` if the data doesn't fit.
pub(crate) fn encode(data: &[u8], level: QrLevel, least: Option<u8>) -> Option<(usize, Vec<bool>)> {
    let level = match level {
        QrLevel::L => EcLevel::L,
        QrLevel::M => EcLevel::M,
        QrLevel::Q => EcLevel::Q,
        QrLevel::H => EcLevel::H,
    };
    let least = i16::from(least.unwrap_or(1)).clamp(1, 40);
    let bits = (least..=40).find_map(|v| pack(data, Version::Normal(v), level).ok())?;
    let version = bits.version();
    let (data, ec) = qrcode::ec::construct_codewords(&bits.into_bytes(), version, level).ok()?;
    let mut canvas = Canvas::new(version, level);
    canvas.draw_all_functional_patterns();
    canvas.draw_data(&data, &ec);
    let n = usize::try_from(version.width()).ok()?;
    let masked = MASKS.map(|mask| {
        let mut c = canvas.clone();
        c.apply_mask(mask);
        let colors = c.into_colors();
        colors.iter().map(|c| *c == Color::Dark).collect::<Vec<_>>()
    });
    // The first of the best.
    let best = masked.into_iter().min_by_key(|m| penalty(m, n))?;
    Some((n, best))
}

/// The data in as few bits as possible, if it fits this version.
fn pack(data: &[u8], version: Version, level: EcLevel) -> QrResult<Bits> {
    // Text is UTF-8. The library can take some of that for Japanese in another encoding, and
    // scanners would read it as something else.
    let plain = Parser::new(data).map(|s| Segment {
        mode: if s.mode == Mode::Kanji {
            Mode::Byte
        } else {
            s.mode
        },
        ..s
    });
    let mut bits = Bits::new(version);
    bits.push_segments(data, Optimizer::new(plain, version))?;
    bits.push_terminator(level)?;
    Ok(bits)
}

/// How hard a pattern is to scan, by the standard's four rules. Brother picks the same mask as
/// this for five codes in six. The sixth looks different, but they all scan alike.
fn penalty(dark: &[bool], n: usize) -> usize {
    let at = |x: usize, y: usize| dark[y * n + x];
    let mut score = 0;
    let mut runs: Vec<(bool, usize)> = Vec::with_capacity(n);
    for line in 0..2 * n {
        runs.clear();
        for i in 0..n {
            let v = if line < n {
                at(i, line)
            } else {
                at(line - n, i)
            };
            match runs.last_mut() {
                Some((last, len)) if *last == v => *len += 1,
                _ => runs.push((v, 1)),
            }
        }
        // Long runs.
        score += runs
            .iter()
            .filter(|r| r.1 >= 5)
            .map(|r| r.1 - 2)
            .sum::<usize>();
        // Anything like the squares in the corners, with room beside it. The first and last runs
        // of a line always count as room.
        for (i, w) in runs.windows(5).enumerate() {
            let one = w[0].1;
            let like =
                w[0].0 && w[1].1 == one && w[2].1 == 3 * one && w[3].1 == one && w[4].1 == one;
            let room = |j: Option<usize>| match j.and_then(|j| runs.get(j)) {
                Some(r) => r.1 >= 4 * one || j == Some(0) || j == Some(runs.len() - 1),
                None => true,
            };
            if like && (room(i.checked_sub(1)) || room(Some(i + 5))) {
                score += 40;
            }
        }
    }
    // Squares of one colour.
    for y in 1..n {
        for x in 1..n {
            let v = at(x, y);
            if v == at(x - 1, y) && v == at(x, y - 1) && v == at(x - 1, y - 1) {
                score += 3;
            }
        }
    }
    // Too much or too little ink.
    let ink = dark.iter().filter(|d| **d).count();
    let percent = (200 * ink + n * n) / (n * n) / 2;
    score + percent.abs_diff(50) / 5 * 10
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Rows of modules, eight hex digits each, as P-touch Editor draws them.
    fn drawn(data: &str, least: Option<u8>) -> String {
        let (n, dark) = encode(data.as_bytes(), QrLevel::M, least).unwrap();
        let row = |r: &[bool]| r.iter().fold(0u64, |v, d| v << 1 | u64::from(*d));
        dark.chunks(n).map(|r| format!("{:08x}", row(r))).collect()
    }

    #[test]
    fn codes_match_p_touch_editor() {
        let hello = concat!(
            "001fcb7f001051410017495d0017405d0017535d00104a41001fd57f0000000000154d12",
            "00199aa1001efee8001eabbe0006fae500001445001fcd1400104c4700175955001742aa",
            "00175ee5001047bb001fdae5"
        );
        let address = concat!(
            "01fd547f0104dd410175c95d01749c5d0174a45d0105b44101fd557f0000970001467d25",
            "01b9faeb012ee29d0099f928003f5b6100d1d36301dd1fcd0002b5b801968df200010d11",
            "01fd615101040b130174bbf30174909601759fbb0104b7f001fdcd49"
        );
        let accents = concat!(
            "001fc17f0010504100174a5d0017475d0017575d00104241001fd57f0000040000154512",
            "00029afa0014daca0015239f000a5e510000186d001fcd2f0010484200175568001746ba",
            "00175af900104782001fdafb"
        );
        let larger = concat!(
            "1fc9997f105777411743dd5d1748ee5d1751445d104888411fd5557f0000dd0015486612",
            "1686662a125d88b603ab22ea14d511960ebebb96147377400c9add15187c667709226629",
            "17c988bc0b2522ea14ce11fd001dbb151fc375501044dd17175a67f5174b676a17538a6d",
            "104ea0bb1fde11ed"
        );
        assert_eq!(drawn("HELLO", None), hello);
        assert_eq!(drawn("https://example.com", None), address);
        assert_eq!(drawn("r\u{e9}sum\u{e9}", None), accents);
        assert_eq!(drawn("HELLO", Some(3)), larger);
    }

    #[test]
    fn too_much_data_is_refused() {
        assert_eq!(encode(&[b'a'; 3000], QrLevel::H, None), None);
        assert!(encode(&[b'a'; 1200], QrLevel::H, None).is_some());
    }
}
