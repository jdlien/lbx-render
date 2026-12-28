//! A look at the XML before it's parsed, for what would take the parser too long.

use crate::archive::Error;
use crate::limits::*;

/// Refuses XML with too many attributes or namespaces. XML that isn't well-formed may pass: the
/// parser stops at the first mistake.
pub(crate) fn check(xml: &str) -> Result<(), Error> {
    if xml.len() > MAX_XML_BYTES {
        return Err(Error::TooLarge("label.xml"));
    }
    let (attributes, namespaces) = count(xml);
    if attributes > MAX_ATTRIBUTES {
        return Err(Error::TooLarge("number of attributes"));
    }
    if namespaces > MAX_NAMESPACES {
        return Err(Error::TooLarge("number of namespaces"));
    }
    Ok(())
}

/// The most attributes that any element has, with its namespaces, and the namespaces of all
/// elements together.
fn count(xml: &str) -> (usize, usize) {
    let (mut attributes, mut namespaces) = (0, 0);
    let mut rest = xml;
    while let Some(start) = rest.find('<') {
        rest = &rest[start + 1..];
        let skipped = [("!--", "-->"), ("![CDATA[", "]]>"), ("?", "?>")];
        let skipped = skipped.iter().find(|(from, _)| rest.starts_with(from));
        if let Some((from, to)) = skipped {
            let inside = &rest[from.len()..];
            let Some(end) = inside.find(to) else {
                break;
            };
            rest = &inside[end + to.len()..];
            continue;
        }
        let tag = Tag::read(rest);
        attributes = attributes.max(tag.attributes);
        namespaces += tag.namespaces;
        rest = &rest[tag.length..];
    }
    (attributes, namespaces)
}

struct Tag {
    /// In bytes, up to its `>`.
    length: usize,
    attributes: usize,
    namespaces: usize,
}

impl Tag {
    /// Reads the tag that `text` starts with, after its `<`.
    fn read(text: &str) -> Tag {
        let bytes = text.as_bytes();
        let mut tag = Tag {
            length: bytes.len(),
            attributes: 0,
            namespaces: 0,
        };
        let mut quote = None;
        // Whether a name can start here.
        let mut start = false;
        for (i, b) in bytes.iter().copied().enumerate() {
            if quote.is_some() {
                if quote == Some(b) {
                    quote = None;
                }
                continue;
            }
            match b {
                b'>' => {
                    tag.length = i;
                    break;
                }
                b'"' | b'\'' => quote = Some(b),
                b'=' => tag.attributes += 1,
                b'x' if start && bytes[i..].starts_with(b"xmlns") => tag.namespaces += 1,
                _ => {}
            }
            start = b.is_ascii_whitespace();
        }
        tag
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The same as `count`, as the parser sees it. `None` if it refuses the file.
    fn parsed(xml: &str) -> Option<(usize, usize)> {
        let doc = roxmltree::Document::parse(xml).ok()?;
        let (mut most, mut all) = (0, 0);
        for element in doc.descendants().filter(|n| n.is_element()) {
            // An element's list also has those it's in, unless it has none of its own.
            let around = element.parent_element().map_or(0, |p| p.namespaces().len());
            let own = element.namespaces().len().max(around) - around;
            most = most.max(element.attributes().len() + own);
            all += own;
        }
        Some((most, all))
    }

    #[test]
    fn attributes_are_counted_as_the_parser_does() {
        for xml in [
            r#"<a b="1" c='2'/>"#,
            "<a b = \"1\"\n\tc\n=\n'2' ></a>",
            r#"<a b="c='1' d='2'>" e='"="'><f g="/>"/></a>"#,
            r#"<a xmlns:c="x" xmlns:b="y" b:c="1" d="xmlns"><e xmlns:f="z"/></a>"#,
            r#"<?xml version="?>" encoding='"'?><a b="1"><?c d="?><e f='1' g="2"/></a>"#,
        ] {
            assert_eq!(Some(count(xml)), parsed(xml), "{xml}");
        }
    }

    /// Nothing that the parser accepts may have more than was counted.
    #[test]
    fn no_file_hides_attributes_from_the_count() {
        const PIECES: [&str; 32] = [
            "<",
            ">",
            "/>",
            "</a>",
            "<a",
            "<a ",
            "<a>",
            "<a/>",
            " ",
            "\n",
            "=",
            "\"",
            "'",
            "\"\"",
            "''",
            " b=\"\"",
            " c=''",
            " d = \"",
            " e='",
            " xmlns:f=\"g\"",
            "<!--",
            "-->",
            "--",
            "<![CDATA[",
            "]]>",
            "<?x ",
            "?>",
            "<?xml version=\"",
            "<!DOCTYPE a",
            "&lt;",
            "é",
            "x",
        ];
        let mut state = 1u64;
        let mut random = |n: usize| {
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (state >> 33) as usize % n
        };
        let mut accepted = 0;
        for _ in 0..200_000 {
            let mut xml = String::from(["<a>", "<a ", "", "<?xml version='"][random(4)]);
            for _ in 0..random(9) {
                xml += PIECES[random(PIECES.len())];
            }
            xml += ["</a>", "/>", "", "'?><a b=''/>"][random(4)];
            if let Some((attributes, namespaces)) = parsed(&xml) {
                accepted += 1;
                let counted = count(&xml);
                assert!(counted.0 >= attributes && counted.1 >= namespaces, "{xml}");
            }
        }
        assert!(accepted > 5_000, "{accepted}");
    }

    #[test]
    fn too_many_are_refused() {
        let many = |n: usize| (0..n).map(|i| format!(" a{i}='1'")).collect::<String>();
        let (enough, more) = (many(MAX_ATTRIBUTES), many(MAX_ATTRIBUTES + 1));
        let too_many = Err(Error::TooLarge("number of attributes"));
        assert_eq!(check(&format!("<a{enough}/>")), Ok(()));
        assert_eq!(check(&format!("<a{more}/>")), too_many);
        // Wherever it is, whatever comes before.
        for before in [
            "<!-- <a b='> -->",
            "<![CDATA[<a b=']]>",
            "<?a b='?>",
            "<c d='>'/>",
        ] {
            assert_eq!(check(&format!("<b>{before}<a{more}/></b>")), too_many);
        }
        // But not if it isn't an element at all.
        for (before, after) in [("<!--", "-->"), ("<![CDATA[", "]]>")] {
            assert_eq!(check(&format!("<b>{before}<a{more}/>{after}</b>")), Ok(()));
        }
        let nested = |n: usize| {
            (0..n)
                .map(|i| format!("<a xmlns:n{i}='u{i}'>"))
                .collect::<String>()
        };
        assert_eq!(check(&nested(MAX_NAMESPACES)), Ok(()));
        let too_many = Err(Error::TooLarge("number of namespaces"));
        assert_eq!(check(&nested(MAX_NAMESPACES + 1)), too_many);
    }
}
