//! What a drop can hold, and the reading of its raw bytes. No Windows calls here.

use std::path::PathBuf;

/// The most virtual files taken from one drop.
const MOST_FILES: usize = 100;
/// Bytes of one `FILEDESCRIPTORW` record.
const RECORD: usize = 592;
/// Where the name starts in a record.
const NAME: usize = 72;
/// Flags of a record: which of its fields hold something.
const HAS_ATTRIBUTES: u32 = 0x4;
const HAS_SIZE: u32 = 0x40;
const DIRECTORY: u32 = 0x10;

/// The effects a drag source may allow.
pub const COPY: u32 = 1;
pub const LINK: u32 = 4;

/// What was taken out of a drop, best kind first.
#[derive(Debug, PartialEq)]
pub enum Dropped {
    /// Real files.
    Files(Vec<PathBuf>),
    /// Files that exist only in the drag (a browser's picture): name and bytes.
    Virtual(Vec<(String, Vec<u8>)>),
    /// A `PNG` picture.
    Picture(Vec<u8>),
    /// A web address or plain text.
    Text(String),
}

/// One file listed by a drag that has no real files.
#[derive(Debug, PartialEq)]
pub struct Listed {
    /// Which contents to ask for.
    pub index: i32,
    pub name: String,
    pub size: Option<u64>,
}

/// Copy if the source allows it, else link; never move.
pub fn effect(allowed: u32) -> u32 {
    if allowed & COPY != 0 {
        COPY
    } else {
        allowed & LINK
    }
}

fn number(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

/// UTF-16 text up to its first zero.
pub fn wide(bytes: &[u8]) -> String {
    let units = bytes.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]]));
    let units: Vec<u16> = units.take_while(|&u| u != 0).collect();
    String::from_utf16_lossy(&units)
}

/// How many files of the list are past the most that are taken.
pub fn over(bytes: &[u8]) -> usize {
    (number(bytes, 0).unwrap_or(0) as usize).saturating_sub(MOST_FILES)
}

/// The files of a `FILEGROUPDESCRIPTORW`, without folders and without the `.url` shortcuts
/// that a browser makes for a dragged link.
pub fn listed(bytes: &[u8]) -> Vec<Listed> {
    let count = number(bytes, 0).unwrap_or(0) as usize;
    let records = bytes.get(4..).unwrap_or_default().chunks_exact(RECORD);
    records
        .take(count.min(MOST_FILES))
        .enumerate()
        .filter_map(|(index, record)| {
            let flags = number(record, 0)?;
            if flags & HAS_ATTRIBUTES != 0 && number(record, 36)? & DIRECTORY != 0 {
                return None;
            }
            let name = wide(record.get(NAME..)?);
            if name.is_empty() || name.to_ascii_lowercase().ends_with(".url") {
                return None;
            }
            let size = (flags & HAS_SIZE != 0).then(|| Some(u64::from(number(record, 64)?) << 32 | u64::from(number(record, 68)?))).flatten();
            Some(Listed { index: index as i32, name, size })
        })
        .collect()
}
