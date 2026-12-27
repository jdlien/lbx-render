//! Resources out of a Windows DLL, which is where P-touch Editor keeps its drawings there. The file
//! is only read, a few parts of it, and never loaded or run.

use std::io::{Read, Seek, SeekFrom};

/// Sections in a file, and entries in one directory. Real ones have a few hundred at most.
const MAX_ENTRIES: u32 = 10_000;
/// The largest of Brother's drawings are 360 KB.
const MAX_BYTES: u32 = 8 << 20;

/// What a type of resource, or a resource, goes by.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Key<'a> {
    Id(u32),
    Name(&'a str),
}

pub(crate) const BITMAP: Key = Key::Id(2);
/// Anything at all.
pub(crate) const DATA: Key = Key::Id(10);

/// The bytes of one resource, in the first language it comes in. Bitmaps get the file header back
/// that they have to do without here.
pub(crate) fn find(file: &mut (impl Read + Seek), kind: Key, name: Key) -> Option<Vec<u8>> {
    let mut file = File(file);
    if file.bytes(0, 2)? != b"MZ" {
        return None;
    }
    let pe = u64::from(file.long(0x3c)?);
    if file.bytes(pe, 4)? != b"PE\0\0" {
        return None;
    }
    let sections = u32::from(file.word(pe + 6)?);
    let optional = pe + 24;
    // Where the list of directories is depends on whether it's a 32-bit or a 64-bit file.
    let directories = optional
        + match file.word(optional)? {
            0x10b => 96,
            0x20b => 112,
            _ => return None,
        };
    let resources = file.long(directories + 2 * 8)?;
    let table = optional + u64::from(file.word(pe + 20)?);

    // From an address in memory to a place in the file.
    let mut place = None;
    for i in 0..sections.min(MAX_ENTRIES) {
        let at = table + 40 * u64::from(i);
        let (start, size) = (file.long(at + 12)?, file.long(at + 16)?);
        if (start..start.saturating_add(size)).contains(&resources) {
            place = Some((start, size, u64::from(file.long(at + 20)?)));
        }
    }
    let (start, size, raw) = place?;
    let root = raw + u64::from(resources - start);

    // Three levels: type, name and language.
    let names = file.entry(root, 0, Some(kind))?;
    let languages = file.entry(root, subdirectory(names)?, Some(name))?;
    let mut data = file.entry(root, subdirectory(languages)?, None)?;
    if let Some(deeper) = subdirectory(data) {
        data = file.entry(root, deeper, None)?;
    }
    let entry = root + u64::from(data);
    let (address, length) = (file.long(entry)?, file.long(entry + 4)?);
    let offset = address.checked_sub(start)?;
    if length > MAX_BYTES || offset.checked_add(length)? > size {
        return None;
    }
    let bytes = file.bytes(raw + u64::from(offset), length as usize)?;
    if kind == BITMAP {
        return with_header(bytes);
    }
    Some(bytes)
}

/// Where a directory is, if that's what an entry points to.
fn subdirectory(entry: u32) -> Option<u32> {
    (entry >> 31 == 1).then_some(entry & 0x7fff_ffff)
}

/// A bitmap as it would be in a `.bmp` file.
fn with_header(bitmap: Vec<u8>) -> Option<Vec<u8>> {
    let long = |at: usize| Some(u32::from_le_bytes(bitmap.get(at..at + 4)?.try_into().ok()?));
    let header = long(0)?;
    if header < 40 {
        return None;
    }
    let bits = u16::from_le_bytes(bitmap.get(14..16)?.try_into().ok()?);
    let colors = match (long(32)?, bits) {
        (0, 1..=8) => 1 << bits,
        (n, _) => n.min(256),
    };
    let pixels = 14u32.checked_add(header)?.checked_add(4 * colors)?;
    let mut file = b"BM".to_vec();
    file.extend((14 + bitmap.len() as u32).to_le_bytes());
    file.extend([0; 4]);
    file.extend(pixels.to_le_bytes());
    file.extend(bitmap);
    Some(file)
}

struct File<'f, F>(&'f mut F);

impl<F: Read + Seek> File<'_, F> {
    fn bytes(&mut self, at: u64, n: usize) -> Option<Vec<u8>> {
        let mut out = vec![0; n];
        self.0.seek(SeekFrom::Start(at)).ok()?;
        self.0.read_exact(&mut out).ok()?;
        Some(out)
    }
    fn word(&mut self, at: u64) -> Option<u16> {
        Some(u16::from_le_bytes(self.bytes(at, 2)?.try_into().ok()?))
    }
    fn long(&mut self, at: u64) -> Option<u32> {
        Some(u32::from_le_bytes(self.bytes(at, 4)?.try_into().ok()?))
    }

    /// What a directory's entry for `key` points to, or its first entry.
    fn entry(&mut self, root: u64, directory: u32, key: Option<Key>) -> Option<u32> {
        let at = root + u64::from(directory);
        let count = u32::from(self.word(at + 12)?) + u32::from(self.word(at + 14)?);
        for i in 0..count.min(MAX_ENTRIES) {
            let at = at + 16 + 8 * u64::from(i);
            let (name, target) = (self.long(at)?, self.long(at + 4)?);
            let found = match (key, subdirectory(name)) {
                (None, _) => true,
                (Some(Key::Id(id)), None) => name == id,
                (Some(Key::Name(wanted)), Some(text)) => {
                    let text = root + u64::from(text);
                    let length = usize::from(self.word(text)?);
                    // Longer in UTF-16 than any name asked for, so it's another.
                    length == wanted.len() && {
                        let units = self.bytes(text + 2, 2 * length)?;
                        let units = units.chunks(2).map(|u| u16::from_le_bytes([u[0], u[1]]));
                        units.eq(wanted.encode_utf16())
                    }
                }
                _ => false,
            };
            if found {
                return Some(target);
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    /// A DLL with nothing in it but `ROM` 204, "drawing", and a bitmap called `TILES`.
    fn dll(wide: bool) -> Vec<u8> {
        const RAW: usize = 0x200;
        const ADDRESS: u32 = 0x1000;
        let mut r: Vec<u8> = vec![];
        let directory = |r: &mut Vec<u8>, named: u16, entries: &[(u32, u32)]| {
            r.extend([0; 12]);
            r.extend(named.to_le_bytes());
            r.extend((entries.len() as u16 - named).to_le_bytes());
            for (a, b) in entries {
                r.extend(a.to_le_bytes());
                r.extend(b.to_le_bytes());
            }
        };
        const TOP: u32 = 1 << 31;
        directory(&mut r, 1, &[(TOP | 160, TOP | 32), (2, TOP | 56)]);
        directory(&mut r, 0, &[(204, TOP | 80)]);
        directory(&mut r, 1, &[(TOP | 168, TOP | 104)]);
        directory(&mut r, 0, &[(1033, 128)]);
        directory(&mut r, 0, &[(1033, 144)]);
        for (at, length) in [(184u32, 7u32), (191, 48)] {
            r.extend((ADDRESS + at).to_le_bytes());
            r.extend(length.to_le_bytes());
            r.extend([0; 8]);
        }
        for name in ["ROM", "TILES"] {
            r.extend((name.len() as u16).to_le_bytes());
            name.encode_utf16().for_each(|u| r.extend(u.to_le_bytes()));
        }
        r.resize(184, 0);
        r.extend(b"drawing");
        // One bit to a pixel, so two colours and one row.
        r.extend(40u32.to_le_bytes());
        r.extend([0; 10]);
        r.extend([1, 0]);
        r.resize(191 + 48, 0);

        let mut f = b"MZ".to_vec();
        f.resize(0x3c, 0);
        f.extend(0x40u32.to_le_bytes());
        f.extend(b"PE\0\0\0\0\x01\0");
        f.resize(0x40 + 20, 0);
        let optional = if wide { 112 + 24 } else { 96 + 24 };
        f.extend((optional as u16).to_le_bytes());
        f.extend([0; 2]);
        f.extend(if wide { [0x0b, 0x02] } else { [0x0b, 0x01] });
        f.resize(0x40 + 24 + optional - 8, 0);
        f.extend(ADDRESS.to_le_bytes());
        f.extend((r.len() as u32).to_le_bytes());
        f.extend(b".rsrc\0\0\0\0\0\0\0");
        f.extend(ADDRESS.to_le_bytes());
        f.extend((r.len() as u32).to_le_bytes());
        f.extend((RAW as u32).to_le_bytes());
        f.resize(RAW, 0);
        f.extend(r);
        f
    }

    #[test]
    fn resources_are_found_by_number_and_name() {
        for wide in [false, true] {
            let mut file = Cursor::new(dll(wide));
            let mut get = |kind, name| find(&mut file, kind, name);
            let rom = Key::Name("ROM");
            assert_eq!(get(rom, Key::Id(204)).as_deref(), Some(&b"drawing"[..]));
            assert_eq!(get(rom, Key::Id(205)), None);
            assert_eq!(get(Key::Name("RAM"), Key::Id(204)), None);
            let bitmap = get(BITMAP, Key::Name("TILES")).unwrap();
            assert_eq!(bitmap[..2], *b"BM");
            // After both headers and two colours of four bytes.
            assert_eq!(bitmap[10..14], 62u32.to_le_bytes());
            assert_eq!(bitmap.len(), 14 + 48);
        }
    }

    #[test]
    fn damaged_files_are_survived() {
        let good = dll(false);
        let get = |bytes: Vec<u8>| {
            let mut file = Cursor::new(bytes);
            find(&mut file, BITMAP, Key::Name("TILES"));
            find(&mut file, Key::Name("ROM"), Key::Id(204))
        };
        for n in 0..good.len() {
            get(good[..n].to_vec());
            for value in [0, 1, 0x7f, 0xff] {
                let mut bad = good.clone();
                bad[n] = value;
                get(bad);
            }
        }
        assert_eq!(get(vec![]), None);
    }
}
