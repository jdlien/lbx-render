# Nimbus Sans, changed

These stand in for Helsinki and Helsinki Narrow where P-touch Editor isn't installed. They're the feature `nimbus`.

They're changed versions of Nimbus Sans and Nimbus Sans Narrow by URW++, under the [SIL Open Font License 1.1](OFL.txt), not this crate's MIT licence. A program that includes them has to include `OFL.txt` too. What's different from the originals:

- Only the characters for English and Western Europe.
- No kerning, ligatures or hints.
- Digits and symbols are stretched and moved to the widths and boxes in `boxes.tsv`. Letters and fractions keep their shapes.
- The average width that letter spacing goes by.
- The flag for embedding says there are no limits, as in the licence.

`build.py` makes them again from the originals, byte for byte.

## Where they come from

The originals are URW++'s Core 35 Fonts, Version 2.0, of June 2016. URW++ added the Open Font License in 2017, "without a 'Reserved Font Name' clause", so changed versions may keep the name. That's in [the README of URW++'s own repository](https://web.archive.org/web/20200904172916/https://github.com/URWTypeFoundry/Core_35/), which is gone from GitHub but archived. The same files, with the same licences, are in [a copy by Adam Twardoch](https://github.com/twardoch/urw-core35-fonts/tree/1b5267a9a14d8d5bcf261e067187e382df40c520), who added the licences for URW++.

The statement is only about those original files. Later corrections, such as those of 2020 in Ghostscript's copy, aren't used here.
