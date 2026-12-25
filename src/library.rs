//! Shapes kept to be used again in any drawing: `library.json` beside the drawings database.
//! Each item is the text of a `.rsdraw` file, so pictures travel inside it. No `egui` here.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::{json, Value};

use crate::excalidraw;
use crate::format;
use crate::links;
use crate::doc::Element;

const FILE: &str = "library.json";
const APP: &str = "rsdraw-library";
/// A larger file is not read as a library to import.
const LARGEST_IMPORT: u64 = 64 * 1024 * 1024;
/// Most characters of an item's name.
pub const NAME_LIMIT: usize = 100;

/// What an import of an Excalidraw library gave.
pub struct Brought {
    pub added: usize,
    /// Items that were here already.
    pub known: usize,
    /// Shapes of kinds there are none of here, or damaged ones.
    pub left_out: usize,
}

pub struct Item {
    /// As stored.
    scene: String,
    /// What the user calls it; empty if it has no name.
    pub name: String,
    pub elements: Arc<Vec<Arc<Element>>>,
}

impl Item {
    pub fn new(scene: String) -> Result<Self, String> {
        let elements = Arc::new(format::read(&scene)?.into_iter().map(Arc::new).collect());
        Ok(Self { scene, name: String::new(), elements })
    }
}

fn path(folder: &Path) -> Result<PathBuf, String> {
    if !folder.is_dir() {
        return Err("The drawings folder is not there".into());
    }
    Ok(folder.join(FILE))
}

/// The items in the file, none if there is no file. A file that cannot be read whole is an
/// error, so that it is never written over.
pub fn load(folder: &Path) -> Result<Vec<Item>, String> {
    let text = match std::fs::read_to_string(path(folder)?) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(format!("Cannot read {FILE}: {e}")),
    };
    parse(&text)
}

fn parse(text: &str) -> Result<Vec<Item>, String> {
    let damaged = || format!("{FILE} is damaged or from another version; it is left as it is");
    let file: Value = serde_json::from_str(text).map_err(|_| damaged())?;
    if file.get("app").and_then(Value::as_str) != Some(APP) {
        return Err(damaged());
    }
    let list = file.get("items").and_then(Value::as_array).ok_or_else(damaged)?;
    let mut items: Vec<Item> = list.iter().map(|v| v.as_str().ok_or_else(damaged).and_then(|scene| Item::new(scene.to_owned()).map_err(|_| damaged()))).collect::<Result<_, _>>()?;
    // a list beside the items, so that an older version still reads the file
    for (item, name) in items.iter_mut().zip(file.get("names").and_then(Value::as_array).into_iter().flatten()) {
        item.name = name.as_str().unwrap_or_default().to_owned();
    }
    Ok(items)
}

fn text(items: &[Item]) -> String {
    let scenes: Vec<&str> = items.iter().map(|i| i.scene.as_str()).collect();
    let names: Vec<&str> = items.iter().map(|i| i.name.as_str()).collect();
    json!({ "app": APP, "items": scenes, "names": names }).to_string()
}

/// Replace the library file; a failed write leaves the old one.
pub fn save(folder: &Path, items: &[Item]) -> Result<(), String> {
    let path = path(folder)?;
    crate::files::write_file(&path, text(items).as_bytes()).map_err(|e| format!("Cannot write {FILE}: {e}"))
}

/// Keep the new name of `item`, which is number `at`. The file is read again, and nothing is
/// written if another item is at that place by now.
pub fn rename(folder: &Path, at: usize, item: &Item) -> Result<(), String> {
    let mut items = load(folder)?;
    let Some(found) = items.get_mut(at).filter(|i| i.scene == item.scene) else { return Err("The library has changed".into()) };
    found.name.clone_from(&item.name);
    save(folder, &items)
}

/// Take out `item`, which is number `at`. The file is read again, and nothing is removed if
/// another item is at that place by now.
pub fn remove(folder: &Path, at: usize, item: &Item) -> Result<(), String> {
    let mut items = load(folder)?;
    if items.get(at).is_none_or(|i| i.scene != item.scene) {
        return Err("The library has changed".into());
    }
    items.remove(at);
    save(folder, &items)
}

/// The text of a library file that was picked.
pub fn read_file(path: &Path) -> Result<String, String> {
    let size = std::fs::metadata(path).map_err(|e| e.to_string())?.len();
    if size > LARGEST_IMPORT {
        return Err("The file is too large".into());
    }
    std::fs::read_to_string(path).map_err(|e| e.to_string())
}

/// The text of a library that came as bytes, such as one dragged out of a browser.
pub fn text_of(bytes: &[u8]) -> Result<String, String> {
    if bytes.len() as u64 > LARGEST_IMPORT {
        return Err("The file is too large".into());
    }
    String::from_utf8(bytes.to_vec()).map_err(|e| e.to_string())
}

/// Add the items of an Excalidraw library (`.excalidrawlib`) to `items`. Version 2 lists
/// `libraryItems`, each with its `elements`; version 1 lists `library`, each item a list of shapes.
pub fn add_excalidraw(items: &mut Vec<Item>, text: &str) -> Result<Brought, String> {
    let file: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| format!("Not an Excalidraw library: {e}"))?;
    if file.get("type").and_then(Value::as_str) != Some("excalidrawlib") {
        return Err("Not an Excalidraw library".into());
    }
    let list = file.get("libraryItems").or_else(|| file.get("library")).and_then(Value::as_array).ok_or("The library has no list of items")?;
    let mut brought = Brought { added: 0, known: 0, left_out: 0 };
    for item in list {
        let Some(shapes) = item.as_array().or_else(|| item.get("elements").and_then(Value::as_array)) else {
            brought.left_out += 1;
            continue;
        };
        // picture bytes are copied only for an item that shows one
        let pictured = shapes.iter().any(|s| s.get("type").and_then(Value::as_str) == Some("image"));
        let files = file.get("files").filter(|_| pictured);
        let mut scene = excalidraw::read(&json!({ "type": "excalidraw", "elements": shapes, "files": files }).to_string())?;
        brought.left_out += scene.left_out;
        if scene.elements.is_empty() {
            continue;
        }
        links::drop_dangling(&mut scene.elements);
        let elements: Vec<Arc<Element>> = scene.elements.into_iter().map(Arc::new).collect();
        match Item::new(format::write(&elements)) {
            Ok(new) if items.iter().any(|i| i.scene == new.scene) => brought.known += 1,
            Ok(mut new) => {
                new.name = item.get("name").and_then(Value::as_str).unwrap_or_default().chars().take(NAME_LIMIT).collect();
                items.push(new);
                brought.added += 1;
            }
            Err(_) => brought.left_out += elements.len(),
        }
    }
    Ok(brought)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_kept_reads_back_and_damage_is_refused() {
        let items = vec![Item::new(format::write(&[])).unwrap()];
        assert_eq!(parse(&text(&items)).map(|all| all.len()), Ok(1));
        let mut named = items;
        named[0].name = "Door".into();
        assert_eq!(parse(&text(&named)).map(|all| all[0].name.clone()), Ok("Door".to_owned()));
        assert!(parse("{}").is_err());
        assert!(parse(r#"{"app":"rsdraw-library","items":["x"]}"#).is_err());
    }
}
