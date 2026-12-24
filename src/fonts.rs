//! Fonts picked by name from the ones this computer has. A picked font is kept as a key,
//! `font:<family name>`, so a `Face` stays a small value that can be copied. No `egui` here.

use std::collections::HashSet;
use std::sync::{Mutex, PoisonError};

use parley::FontContext;

use crate::doc::Face;

/// What a key starts with, here and in saved files.
const MARK: &str = "font:";
/// The longest family name, and the most different ones kept: names come from files too.
const LONGEST: usize = 100;
const MOST: usize = 4096;

/// Each key is kept once, for as long as the app runs.
static KEYS: Mutex<Option<HashSet<&'static str>>> = Mutex::new(None);

fn keep(key: String) -> Option<&'static str> {
    let mut keys = KEYS.lock().unwrap_or_else(PoisonError::into_inner);
    let keys = keys.get_or_insert_with(HashSet::new);
    if let Some(&kept) = keys.get(key.as_str()) {
        return Some(kept);
    }
    if keys.len() >= MOST {
        return None;
    }
    let kept: &'static str = Box::leak(key.into_boxed_str());
    keys.insert(kept);
    Some(kept)
}

fn sound(name: &str) -> bool {
    !name.trim().is_empty() && name.len() <= LONGEST && !name.chars().any(|c| c.is_control() || c == '"')
}

/// The face for the family `name`; `None`: not a name a font could have.
pub fn named(name: &str) -> Option<Face> {
    if !sound(name) {
        return None;
    }
    keep(format!("{MARK}{name}")).map(Face::Named)
}

/// The face a saved key stands for.
pub fn from_key(key: &str) -> Option<Face> {
    named(key.strip_prefix(MARK)?)
}

/// The family name inside a key.
pub fn family_of(key: &'static str) -> &'static str {
    key.strip_prefix(MARK).unwrap_or(key)
}

/// The families installed here, by name. Takes a moment: asked when the list is opened.
pub fn installed() -> Vec<String> {
    let mut fonts = FontContext::new();
    let mut names: Vec<String> = fonts.collection.family_names().filter(|n| sound(n)).map(str::to_owned).collect();
    names.sort_by_cached_key(|n| n.to_lowercase());
    names.dedup();
    names
}
