//! The database the drawing lives in. One window holds it at a time.
//! No `egui` here, so it can be tested on its own.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use rusqlite::{params, Connection};
use vello_common::kurbo::Point;

use crate::doc::{Element, Fill, Look, Style};
use crate::format;

pub const FILE: &str = "rsdraw.db";
/// Layout of the tables; a database with a higher number is left alone.
const LAYOUT: i64 = 1;

/// What is remembered besides the drawing.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Settings {
    pub zoom: f64,
    pub x: f64,
    pub y: f64,
    pub grid: bool,
    pub dark: bool,
    pub look: Look,
    pub fill: Fill,
    pub keep_tool: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self { zoom: 1.0, x: 0.0, y: 0.0, grid: false, dark: true, look: Look::Clean, fill: Fill::None, keep_tool: false }
    }
}

pub struct Store {
    db: Connection,
}

fn said(e: rusqlite::Error) -> String {
    if e.sqlite_error_code() == Some(rusqlite::ErrorCode::DatabaseBusy) {
        "The drawing is open in another rsdraw window".into()
    } else {
        e.to_string()
    }
}

impl Store {
    /// Open the database in `folder`, making it if there is none, and read it.
    pub fn open(folder: &Path) -> Result<(Self, Vec<Element>, Settings), String> {
        let db = Connection::open(folder.join(FILE)).map_err(said)?;
        db.busy_timeout(Duration::from_millis(500)).map_err(said)?;
        // the lock taken by the first write is then held until the connection closes
        db.pragma_update(None, "locking_mode", "EXCLUSIVE").map_err(said)?;
        db.execute_batch("BEGIN EXCLUSIVE").map_err(said)?;
        let layout: i64 = db.query_row("PRAGMA user_version", [], |r| r.get(0)).map_err(said)?;
        if layout > LAYOUT {
            return Err("This drawing was saved by a newer rsdraw. Update the app.".into());
        }
        db.execute_batch(
            "CREATE TABLE IF NOT EXISTS element (place INTEGER PRIMARY KEY, id INTEGER NOT NULL, shape TEXT NOT NULL,
                x0 REAL NOT NULL, y0 REAL NOT NULL, x1 REAL NOT NULL, y1 REAL NOT NULL, angle REAL NOT NULL,
                stroke BLOB NOT NULL, fill_color BLOB NOT NULL, fill TEXT NOT NULL, width REAL NOT NULL,
                look TEXT NOT NULL, seed INTEGER NOT NULL);
             CREATE TABLE IF NOT EXISTS setting (key TEXT PRIMARY KEY, value TEXT NOT NULL);
             PRAGMA user_version = 1;
             COMMIT",
        )
        .map_err(said)?;
        let store = Self { db };
        let elements = store.elements()?;
        let settings = store.settings().map_err(said)?;
        Ok((store, elements, settings))
    }

    /// A row that cannot be read is an error: saving over it would lose it.
    fn elements(&self) -> Result<Vec<Element>, String> {
        let mut query = self
            .db
            .prepare("SELECT id, shape, x0, y0, x1, y1, angle, stroke, fill_color, fill, width, look, seed FROM element ORDER BY place")
            .map_err(said)?;
        let rows = query
            .query_map([], |r| {
                let shape: String = r.get(1)?;
                let fill: String = r.get(9)?;
                let look: String = r.get(11)?;
                let (stroke, fill_color): ([u8; 3], [u8; 3]) = (r.get(7)?, r.get(8)?);
                let (id, seed): (i64, i64) = (r.get(0)?, r.get(12)?);
                let (from, to) = (Point::new(r.get(2)?, r.get(3)?), Point::new(r.get(4)?, r.get(5)?));
                let (angle, width): (f64, f64) = (r.get(6)?, r.get(10)?);
                Ok(format::shape_named(&shape).zip(format::fill_named(&fill)).zip(format::look_named(&look)).map(|((shape, fill), look)| {
                    let style = Style { stroke, fill_color, fill, width, look };
                    Element { id: id as u64, shape, from, to, angle, style, seed: seed as u64 }
                }))
            })
            .map_err(said)?;
        rows.map(|row| row.map_err(said)?.filter(format::sound).ok_or_else(|| "The saved drawing has a damaged shape".to_string()))
            .collect()
    }

    fn settings(&self) -> rusqlite::Result<Settings> {
        let mut query = self.db.prepare("SELECT key, value FROM setting")?;
        let map: HashMap<String, String> = query.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
        let d = Settings::default();
        let number = |key: &str, other: f64| map.get(key).and_then(|v| v.parse().ok()).filter(|v: &f64| v.is_finite()).unwrap_or(other);
        let flag = |key: &str, other: bool| map.get(key).map_or(other, |v| v == "1");
        Ok(Settings {
            zoom: number("zoom", d.zoom),
            x: number("x", d.x),
            y: number("y", d.y),
            grid: flag("grid", d.grid),
            dark: flag("dark", d.dark),
            look: map.get("look").and_then(|v| format::look_named(v)).unwrap_or(d.look),
            fill: map.get("fill").and_then(|v| format::fill_named(v)).unwrap_or(d.fill),
            keep_tool: flag("keep_tool", d.keep_tool),
        })
    }

    /// Write everything, all of it or (on an error) none of it.
    pub fn save(&mut self, elements: &[Arc<Element>], s: &Settings) -> Result<(), String> {
        self.write(elements, s).map_err(said)
    }

    fn write(&mut self, elements: &[Arc<Element>], s: &Settings) -> rusqlite::Result<()> {
        let change = self.db.transaction()?;
        change.execute("DELETE FROM element", [])?;
        {
            let mut add = change.prepare("INSERT INTO element VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)")?;
            for (place, e) in elements.iter().enumerate() {
                add.execute(params![
                    place as i64,
                    e.id as i64,
                    format::shape_name(e.shape),
                    e.from.x,
                    e.from.y,
                    e.to.x,
                    e.to.y,
                    e.angle,
                    e.style.stroke,
                    e.style.fill_color,
                    format::fill_name(e.style.fill),
                    e.style.width,
                    format::look_name(e.style.look),
                    e.seed as i64,
                ])?;
            }
            let flag = |v: bool| if v { "1" } else { "0" }.to_string();
            let mut set = change.prepare("INSERT OR REPLACE INTO setting VALUES (?1, ?2)")?;
            for (key, value) in [
                ("zoom", s.zoom.to_string()),
                ("x", s.x.to_string()),
                ("y", s.y.to_string()),
                ("grid", flag(s.grid)),
                ("dark", flag(s.dark)),
                ("look", format::look_name(s.look).to_string()),
                ("fill", format::fill_name(s.fill).to_string()),
                ("keep_tool", flag(s.keep_tool)),
            ] {
                set.execute(params![key, value])?;
            }
        }
        change.commit()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::Shape;

    #[test]
    fn saved_things_come_back_and_one_window_holds_the_drawing() {
        let folder = std::env::temp_dir().join(format!("rsdraw-test-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let _ = std::fs::remove_file(folder.join(FILE));
        let (mut store, elements, settings) = Store::open(&folder).unwrap();
        assert!(elements.is_empty() && settings == Settings::default());
        assert!(Store::open(&folder).err().is_some_and(|e| e.contains("another")));
        let style = Style { fill: Fill::Solid, look: Look::Sketch, ..Style::default() };
        let e = Element { id: 3, shape: Shape::Arrow, from: Point::new(1.5, -2.0), to: Point::new(30.0, 40.0), angle: 0.0, style, seed: 8 };
        let s = Settings { zoom: 2.5, x: -7.0, y: 0.25, grid: true, dark: false, look: Look::Rough, fill: Fill::Hatch, keep_tool: true };
        store.save(&[Arc::new(e.clone()), Arc::new(e.clone())], &s).unwrap();
        store.save(&[Arc::new(e.clone())], &s).unwrap();
        drop(store);
        let (store, elements, settings) = Store::open(&folder).unwrap();
        assert_eq!((elements, settings), (vec![e], s));
        store.db.execute_batch("PRAGMA user_version = 2").unwrap();
        drop(store);
        assert!(Store::open(&folder).err().is_some_and(|e| e.contains("newer")));
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
