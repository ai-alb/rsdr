//! Shapes kept to be used again in any drawing: `library.json` beside the drawings database.
//! Each item is the text of a `.rsdraw` file, so pictures travel inside it. No `egui` here.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::{json, Value};

use crate::format;
use crate::shapes::Element;

const FILE: &str = "library.json";
const APP: &str = "rsdraw-library";

pub struct Item {
    /// As stored.
    scene: String,
    pub elements: Arc<Vec<Arc<Element>>>,
}

impl Item {
    pub fn new(scene: String) -> Result<Self, String> {
        let elements = Arc::new(format::read(&scene)?.into_iter().map(Arc::new).collect());
        Ok(Self { scene, elements })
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
    list.iter().map(|v| v.as_str().ok_or_else(damaged).and_then(|scene| Item::new(scene.to_owned()).map_err(|_| damaged()))).collect()
}

fn text(items: &[Item]) -> String {
    let scenes: Vec<&str> = items.iter().map(|i| i.scene.as_str()).collect();
    json!({ "app": APP, "items": scenes }).to_string()
}

/// Write beside the file, then swap, so a failed write never leaves half a file.
pub fn save(folder: &Path, items: &[Item]) -> Result<(), String> {
    let path = path(folder)?;
    let beside = path.with_extension("json.tmp");
    std::fs::write(&beside, text(items)).and_then(|()| std::fs::rename(&beside, &path)).map_err(|e| format!("Cannot write {FILE}: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_kept_reads_back_and_damage_is_refused() {
        let items = vec![Item::new(format::write(&[])).unwrap()];
        assert_eq!(parse(&text(&items)).map(|all| all.len()), Ok(1));
        assert!(parse("{}").is_err());
        assert!(parse(r#"{"app":"rsdraw-library","items":["x"]}"#).is_err());
    }
}
