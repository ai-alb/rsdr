//! Where a picture came from: the name and dates of its file, given back when it leaves.
//! The name is untrusted: it can come from a drag or from an imported drawing.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Most UTF-16 units of a name that is written, extension included.
const MOST_NAME: usize = 150;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Origin {
    pub name: String,
    /// Milliseconds since 1970; 0 where not known.
    pub modified: u64,
    pub created: u64,
}

/// A file time as milliseconds since 1970, 0 if it is not one.
pub fn millis(time: std::io::Result<SystemTime>) -> u64 {
    time.ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(0))
}

/// The other way; `None` where not known.
pub fn time(millis: u64) -> Option<SystemTime> {
    if millis == 0 {
        return None;
    }
    UNIX_EPOCH.checked_add(Duration::from_millis(millis))
}

/// The name of the file to write for a picture of `kind` that was called `name`: a plain
/// file name that Windows takes, ending as its kind does. `None` if nothing usable is left.
pub fn file_name(name: &str, kind: &str) -> Option<String> {
    let endings: &[&str] = match kind {
        "PNG" => &["png"],
        "JPG" => &["jpg", "jpeg", "jfif", "jpe"],
        "WebP" => &["webp"],
        "GIF" => &["gif"],
        "AVIF" => &["avif"],
        "JXL" => &["jxl"],
        "SVG" => &["svg"],
        _ => return None,
    };
    // no path, and nothing that Windows refuses or that hides what the name is
    let last = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let clean: String = last
        .chars()
        .filter(|&c| !c.is_control() && !matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
        .map(|c| if "<>:\"|?*".contains(c) { '_' } else { c })
        .collect();
    let (stem, ending) = match clean.rsplit_once('.') {
        Some((stem, ending)) if endings.iter().any(|e| ending.eq_ignore_ascii_case(e)) => (stem, ending),
        // another or no ending: kept as part of the name, the right one added
        _ => (clean.as_str(), endings[0]),
    };
    let mut room = MOST_NAME.saturating_sub(ending.len() + 1);
    let stem: String = stem
        .trim()
        .chars()
        .take_while(|c| {
            let fits = c.len_utf16() <= room;
            room = room.saturating_sub(c.len_utf16());
            fits
        })
        .collect();
    let stem = stem.trim_end_matches(['.', ' ']);
    if stem.is_empty() {
        return None;
    }
    // names of devices cannot be files, whatever follows the first dot
    let first = stem.split('.').next().unwrap_or_default().trim_end().to_ascii_uppercase();
    let numbered = |p: &str| first.strip_prefix(p).is_some_and(|n| matches!(n, "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "\u{b9}" | "\u{b2}" | "\u{b3}"));
    let device = matches!(first.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$") || numbered("COM") || numbered("LPT");
    Some(format!("{}{stem}.{ending}", if device { "_" } else { "" }))
}
