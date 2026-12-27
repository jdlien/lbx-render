//! `cargo +nightly fuzz run artwork`. Input is a file of P-touch Editor's drawings, after one byte
//! that picks the drawing. It's the same file for every border and picture on the label.
#![no_main]

use lbx_render::*;
use std::io::{Cursor, Write};
use std::sync::Arc;

struct Artwork(Vec<u8>);

impl FontSource for Artwork {
    fn find(&self, _: &FontQuery) -> Option<FontMatch> {
        None
    }
    fn artwork(&self, _: &str) -> Option<Arc<dyn AsRef<[u8]> + Send + Sync>> {
        Some(Arc::new(self.0.clone()))
    }
}

libfuzzer_sys::fuzz_target!(|data: &[u8]| {
    let Some((n, file)) = data.split_first() else {
        return;
    };
    let place = r#"<pt:objectStyle x="9pt" y="9pt" width="90pt" height="40pt"/>"#;
    let frame = |category: &str, stretch: bool| {
        format!(
            r#"<draw:frame>{place}<draw:frameStyle category="{category}" style="{n}" stretchCenter="{stretch}"/></draw:frame>"#
        )
    };
    let xml = format!(
        r#"<pt:document xmlns:pt="p" xmlns:style="s" xmlns:draw="d" xmlns:image="i"><style:paper width="68pt" height="100pt" orientation="landscape"/><pt:objects>{}{}{}<image:clipart>{place}<image:clipartStyle originalName="BEC,X,{n},1"><image:category categoryId="211"/></image:clipartStyle></image:clipart></pt:objects></pt:document>"#,
        frame("SPECIAL", true),
        frame("SPECIAL4", false),
        frame("THIN", false),
    );
    let mut zip = zip::ZipWriter::new(Cursor::new(vec![]));
    zip.start_file("label.xml", zip::write::SimpleFileOptions::default()).unwrap();
    zip.write_all(xml.as_bytes()).unwrap();
    let label = Label::parse(&zip.finish().unwrap().into_inner()).unwrap();
    label.to_svg(&Artwork(file.to_vec()), Mode::Print);
});
