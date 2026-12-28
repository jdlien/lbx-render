//! `cargo +nightly fuzz run label`. Input is a whole `.lbx`, or else the text of a `label.xml`.
#![no_main]

use lbx_render::*;
use std::io::{Cursor, Write};

struct Liberation;

impl FontSource for Liberation {
    fn find(&self, _: &FontQuery) -> Option<FontMatch> {
        let data: &'static [u8] = include_bytes!("../../tests/fonts/LiberationSans-Regular.ttf");
        Some(FontMatch {
            data: std::sync::Arc::new(data),
            index: 0,
            family: "Liberation Sans".into(),
            line: None,
        })
    }
}

libfuzzer_sys::fuzz_target!(|data: &[u8]| {
    let zipped;
    let bytes = if data.starts_with(b"PK") {
        data
    } else {
        let mut zip = zip::ZipWriter::new(Cursor::new(vec![]));
        zip.start_file("label.xml", zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(data).unwrap();
        zipped = zip.finish().unwrap().into_inner();
        &zipped
    };
    if let Ok(label) = Label::parse(bytes) {
        label.to_svg(&Liberation, Mode::Screen);
        label.texts(None);
        let now = DateTime {
            year: 2026,
            month: 12,
            day: 27,
            hour: 14,
            minute: 30,
            second: 0,
        };
        label.to_svg_at(&Liberation, Mode::Print, now);
    }
});
