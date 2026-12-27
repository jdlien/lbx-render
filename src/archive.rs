//! An `.lbx` is a zip holding `label.xml`, `prop.xml` and the pictures.

use crate::limits::*;
use std::collections::HashMap;
use std::io::{Cursor, Read};
use std::sync::Arc;

/// Why a label couldn't be read at all.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    /// Not a zip, or a damaged one.
    Archive(String),
    /// The zip has no `label.xml`, so it isn't a label.
    NoLabel,
    /// `label.xml` isn't valid XML or lacks a paper size.
    Xml(String),
    /// Larger than any real label.
    TooLarge(&'static str),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Archive(e) => write!(f, "not a readable .lbx archive: {e}"),
            Error::NoLabel => f.write_str("the archive has no label.xml"),
            Error::Xml(e) => write!(f, "label.xml can't be read: {e}"),
            Error::TooLarge(what) => write!(f, "too large: {what}"),
        }
    }
}

impl std::error::Error for Error {}

pub(crate) struct Archive {
    pub xml: String,
    pub files: HashMap<String, Arc<[u8]>>,
}

pub(crate) fn open(bytes: &[u8]) -> Result<Archive, Error> {
    let bad = |e: &dyn std::fmt::Display| Error::Archive(e.to_string());
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|e| bad(&e))?;
    if zip.len() > MAX_ENTRIES {
        return Err(Error::TooLarge("files in the archive"));
    }
    let (mut files, mut xml, mut total) = (HashMap::new(), None, 0u64);
    for i in 0..zip.len() {
        let entry = zip.by_index(i).map_err(|e| bad(&e))?;
        let name = entry.name().map_err(|e| bad(&e))?.into_owned();
        // The size in the header can lie, so count what actually comes out.
        let mut data = Vec::new();
        entry
            .take(MAX_ENTRY_BYTES + 1)
            .read_to_end(&mut data)
            .map_err(|e| bad(&e))?;
        total += data.len() as u64;
        if data.len() as u64 > MAX_ENTRY_BYTES || total > MAX_TOTAL_BYTES {
            return Err(Error::TooLarge("unpacked size"));
        }
        if name == "label.xml" {
            xml = Some(String::from_utf8_lossy(&data).into_owned());
        } else {
            files.insert(name, data.into());
        }
    }
    Ok(Archive {
        xml: xml.ok_or(Error::NoLabel)?,
        files,
    })
}
