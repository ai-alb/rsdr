//! The database the drawings live in. One window holds it at a time.
//! No `egui` here, so it can be tested on its own.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use rusqlite::{params, Connection};
use vello_common::kurbo::Point;

use crate::book::{Book, Sheet};
use crate::doc::{Bind, Element, LineShape, Style, TEXT_SIZES};
use crate::format;
use crate::history::Snapshot;

pub const FILE: &str = "rsdraw.db";
/// Layout of the tables; a database with a higher number is left alone. 1 had no corners, dashes
/// or opacity; 2 no arrowhead kinds;
/// 3 no text; 4 no attached ends.
const LAYOUT: i64 = 7;

/// What is remembered besides the drawings.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Settings {
    pub grid: bool,
    pub dark: bool,
    /// Used for new shapes.
    pub style: Style,
    pub keep_tool: bool,
    /// The floating cards show only while the pointer is at their side of the window.
    pub autohide: bool,
    /// The minimap card is open.
    pub minimap: bool,
    /// Drags snap to other shapes.
    pub snap: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self { grid: false, dark: true, style: Style::default(), keep_tool: false, autohide: true, minimap: false, snap: true }
    }
}

pub struct Store {
    db: Connection,
    /// The elements of each drawing as they are on disk, so only changed elements are written.
    written: HashMap<u64, Snapshot>,
}

fn said(e: rusqlite::Error) -> String {
    if e.sqlite_error_code() == Some(rusqlite::ErrorCode::DatabaseBusy) {
        "The drawings are open in another rsdraw window".into()
    } else {
        e.to_string()
    }
}

/// A colour as a setting: `r,g,b`.
fn colour_text([r, g, b]: [u8; 3]) -> String {
    format!("{r},{g},{b}")
}

fn colour(text: &str) -> Option<[u8; 3]> {
    let parts: Vec<u8> = text.split(',').map(str::parse).collect::<Result<_, _>>().ok()?;
    parts.try_into().ok()
}

/// The bends of a line as stored: `x,y;x,y`.
fn bends_text(points: &[Point]) -> String {
    points.iter().map(|p| format!("{},{}", p.x, p.y)).collect::<Vec<_>>().join(";")
}

/// `None`: damaged.
fn bends(text: &str) -> Option<Vec<Point>> {
    if text.is_empty() {
        return Some(Vec::new());
    }
    text.split(';')
        .map(|pair| {
            let (x, y) = pair.split_once(',')?;
            Some(Point::new(x.parse().ok()?, y.parse().ok()?))
        })
        .collect()
}

/// The attached ends of a line as stored: `id,fx,fy;id,fx,fy`, an empty part for a free end.
/// A fourth field `i` marks an end that lies inside its shape.
/// Empty if both are free.
fn bind_text(bind: &[Option<Bind>; 2]) -> String {
    if bind.iter().all(Option::is_none) {
        return String::new();
    }
    bind.map(|b| b.map_or_else(String::new, |b| format!("{},{},{}{}", b.id, b.fx, b.fy, if b.inside { ",i" } else { "" }))).join(";")
}

/// `None`: damaged.
fn binds(text: &str) -> Option<[Option<Bind>; 2]> {
    if text.is_empty() {
        return Some([None; 2]);
    }
    let one = |part: &str| {
        if part.is_empty() {
            return Some(None);
        }
        let mut fields = part.split(',');
        let mut bind = Bind { id: fields.next()?.parse().ok()?, fx: fields.next()?.parse().ok()?, fy: fields.next()?.parse().ok()?, inside: false };
        bind.inside = match fields.next() {
            None => false,
            Some("i") => true,
            Some(_) => return None,
        };
        fields.next().is_none().then_some(Some(bind))
    };
    let (start, end) = text.split_once(';')?;
    Some([one(start)?, one(end)?])
}

/// The box of a text depends on the fonts of this computer.
/// The `curved` column and setting: 0 straight, 1 curved, 2 elbow.
fn line_number(line: LineShape) -> i64 {
    match line {
        LineShape::Straight => 0,
        LineShape::Curved => 1,
        LineShape::Elbow => 2,
    }
}

fn line_numbered(n: i64) -> LineShape {
    match n {
        1 => LineShape::Curved,
        2 => LineShape::Elbow,
        _ => LineShape::Straight,
    }
}

fn fitted(mut e: Element) -> Element {
    e.fit();
    e
}

impl Store {
    /// Open the database in `folder`, making it if there is none, and read it.
    pub fn open(folder: &Path) -> Result<(Self, Book, Settings), String> {
        let db = Connection::open(folder.join(FILE)).map_err(said)?;
        db.busy_timeout(Duration::from_millis(500)).map_err(said)?;
        // the lock taken by the first write is then held until the connection closes
        db.pragma_update(None, "locking_mode", "EXCLUSIVE").map_err(said)?;
        // deleted drawings are overwritten in the file, not only marked as free space
        db.pragma_update(None, "secure_delete", "ON").map_err(said)?;
        db.execute_batch("BEGIN EXCLUSIVE").map_err(said)?;
        let layout: i64 = db.query_row("PRAGMA user_version", [], |r| r.get(0)).map_err(said)?;
        if layout > LAYOUT {
            return Err("This drawing was saved by a newer rsdraw. Update the app.".into());
        }
        db.execute_batch(
            "CREATE TABLE IF NOT EXISTS drawing (place INTEGER PRIMARY KEY, id INTEGER NOT NULL UNIQUE, name TEXT NOT NULL,
                open INTEGER NOT NULL, zoom REAL NOT NULL, x REAL NOT NULL, y REAL NOT NULL);
             CREATE TABLE IF NOT EXISTS element (drawing INTEGER NOT NULL, place INTEGER NOT NULL, id INTEGER NOT NULL,
                shape TEXT NOT NULL, x0 REAL NOT NULL, y0 REAL NOT NULL, x1 REAL NOT NULL, y1 REAL NOT NULL,
                angle REAL NOT NULL, stroke BLOB NOT NULL, fill_color BLOB NOT NULL, fill TEXT NOT NULL,
                width REAL NOT NULL, look TEXT NOT NULL, seed INTEGER NOT NULL, round INTEGER NOT NULL DEFAULT 0,
                dash TEXT NOT NULL DEFAULT 'solid', opacity INTEGER NOT NULL DEFAULT 100,
                tail TEXT NOT NULL DEFAULT 'none', head TEXT NOT NULL DEFAULT 'arrow',
                mid TEXT NOT NULL DEFAULT '', curved INTEGER NOT NULL DEFAULT 0,
                text TEXT NOT NULL DEFAULT '', face TEXT NOT NULL DEFAULT 'hand', size REAL NOT NULL DEFAULT 36,
                bind TEXT NOT NULL DEFAULT '', PRIMARY KEY (drawing, place));
             CREATE TABLE IF NOT EXISTS setting (key TEXT PRIMARY KEY, value TEXT NOT NULL);
             ",
        )
        .map_err(said)?;
        if layout == 1 {
            db.execute_batch(
                "ALTER TABLE element ADD COLUMN round INTEGER NOT NULL DEFAULT 0;
                 ALTER TABLE element ADD COLUMN dash TEXT NOT NULL DEFAULT 'solid';
                 ALTER TABLE element ADD COLUMN opacity INTEGER NOT NULL DEFAULT 100;",
            )
            .map_err(said)?;
        }
        if layout == 1 || layout == 2 {
            db.execute_batch(
                "ALTER TABLE element ADD COLUMN tail TEXT NOT NULL DEFAULT 'none';
                 ALTER TABLE element ADD COLUMN head TEXT NOT NULL DEFAULT 'arrow';
                 ALTER TABLE element ADD COLUMN mid TEXT NOT NULL DEFAULT '';
                 ALTER TABLE element ADD COLUMN curved INTEGER NOT NULL DEFAULT 0;",
            )
            .map_err(said)?;
        }
        if (1..=3).contains(&layout) {
            db.execute_batch(
                "ALTER TABLE element ADD COLUMN text TEXT NOT NULL DEFAULT '';
                 ALTER TABLE element ADD COLUMN face TEXT NOT NULL DEFAULT 'hand';
                 ALTER TABLE element ADD COLUMN size REAL NOT NULL DEFAULT 36;",
            )
            .map_err(said)?;
        }
        if (1..=4).contains(&layout) {
            db.execute_batch("ALTER TABLE element ADD COLUMN bind TEXT NOT NULL DEFAULT '';").map_err(said)?;
        }
        db.execute_batch("PRAGMA user_version = 7; COMMIT").map_err(said)?;
        let mut store = Self { db, written: HashMap::new() };
        let sheets = store.sheets()?;
        store.written = sheets.iter().map(|s| (s.id, s.elements.clone())).collect();
        let (settings, current) = store.settings().map_err(said)?;
        Ok((store, Book::new(sheets, current), settings))
    }

    fn sheets(&self) -> Result<Vec<Sheet>, String> {
        let mut query = self.db.prepare("SELECT id, name, open, zoom, x, y FROM drawing ORDER BY place").map_err(said)?;
        let rows = query
            .query_map([], |r| {
                let id: i64 = r.get(0)?;
                let name: String = r.get(1)?;
                // a view that is not a number would leave the drawing nowhere to be seen
                let number = |i: usize, other: f64| r.get::<_, f64>(i).map(|v| if v.is_finite() { v } else { other });
                Ok(Sheet { id: id as u64, name: name.into(), open: r.get(2)?, zoom: number(3, 1.0)?, x: number(4, 0.0)?, y: number(5, 0.0)?, elements: Snapshot::default() })
            })
            .map_err(said)?;
        let mut sheets = rows.collect::<rusqlite::Result<Vec<_>>>().map_err(said)?;
        for sheet in &mut sheets {
            sheet.elements = Arc::new(self.elements(sheet.id)?.into_iter().map(Arc::new).collect());
        }
        Ok(sheets)
    }

    /// A row that cannot be read is an error: saving over it would lose it.
    fn elements(&self, drawing: u64) -> Result<Vec<Element>, String> {
        let mut query = self
            .db
            .prepare("SELECT id, shape, x0, y0, x1, y1, angle, stroke, fill_color, fill, width, look, seed, round, dash, opacity, tail, head, mid, curved, text, face, size, bind FROM element WHERE drawing = ?1 ORDER BY place")
            .map_err(said)?;
        let rows = query
            .query_map([drawing as i64], |r| {
                let shape: String = r.get(1)?;
                let fill: String = r.get(9)?;
                let look: String = r.get(11)?;
                let dash: String = r.get(14)?;
                let (tail, head): (String, String) = (r.get(16)?, r.get(17)?);
                let (round, opacity): (bool, u8) = (r.get(13)?, r.get(15)?);
                let (stroke, fill_color): ([u8; 3], [u8; 3]) = (r.get(7)?, r.get(8)?);
                let (id, seed): (i64, i64) = (r.get(0)?, r.get(12)?);
                let (from, to) = (Point::new(r.get(2)?, r.get(3)?), Point::new(r.get(4)?, r.get(5)?));
                let (angle, width): (f64, f64) = (r.get(6)?, r.get(10)?);
                let names = format::shape_named(&shape).zip(format::fill_named(&fill)).zip(format::look_named(&look).zip(format::dash_named(&dash)));
                let heads = format::head_named(&tail).zip(format::head_named(&head));
                let (mid, line): (String, i64) = (r.get(18)?, r.get(19)?);
                let (text, face, size): (String, String, f64) = (r.get(20)?, r.get(21)?, r.get(22)?);
                let bind: String = r.get(23)?;
                Ok(names.zip(heads).zip(bends(&mid)).zip(format::face_named(&face)).zip(binds(&bind)).map(|((((((shape, fill), (look, dash)), (tail, head)), mid), face), bind)| {
                    let style = Style { stroke, fill_color, fill, width, look, round, dash, opacity, tail, head, line: line_numbered(line), face, size };
                    Element { id: id as u64, shape, from, to, mid, angle, style, seed: seed as u64, text, bind }
                }))
            })
            .map_err(said)?;
        rows.map(|row| row.map_err(said)?.filter(format::sound).map(fitted).ok_or_else(|| "A saved drawing has a damaged shape".to_string()))
            .collect()
    }

    fn settings(&self) -> rusqlite::Result<(Settings, u64)> {
        let mut query = self.db.prepare("SELECT key, value FROM setting")?;
        let map: HashMap<String, String> = query.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
        let d = Settings::default();
        let flag = |key: &str, other: bool| map.get(key).map_or(other, |v| v == "1");
        let current = map.get("current").and_then(|v| v.parse().ok()).unwrap_or(0);
        let settings = Settings {
            grid: flag("grid", d.grid),
            dark: flag("dark", d.dark),
            style: Style {
                stroke: map.get("stroke").and_then(|v| colour(v)).unwrap_or(d.style.stroke),
                fill_color: map.get("fill_color").and_then(|v| colour(v)).unwrap_or(d.style.fill_color),
                fill: map.get("fill").and_then(|v| format::fill_named(v)).unwrap_or(d.style.fill),
                width: map.get("width").and_then(|v| v.parse().ok()).filter(|w: &f64| *w > 0.0 && *w <= 100.0).unwrap_or(d.style.width),
                look: map.get("look").and_then(|v| format::look_named(v)).unwrap_or(d.style.look),
                round: flag("round", d.style.round),
                dash: map.get("dash").and_then(|v| format::dash_named(v)).unwrap_or(d.style.dash),
                opacity: map.get("opacity").and_then(|v| v.parse().ok()).filter(|o| (10..=100).contains(o)).unwrap_or(d.style.opacity),
                tail: map.get("tail").and_then(|v| format::head_named(v)).unwrap_or(d.style.tail),
                head: map.get("head").and_then(|v| format::head_named(v)).unwrap_or(d.style.head),
                line: map.get("curved").and_then(|v| v.parse().ok()).map_or(d.style.line, line_numbered),
                face: map.get("face").and_then(|v| format::face_named(v)).unwrap_or(d.style.face),
                size: map.get("size").and_then(|v| v.parse().ok()).filter(|v| (TEXT_SIZES.0..=TEXT_SIZES.1).contains(v)).unwrap_or(d.style.size),
            },
            keep_tool: flag("keep_tool", d.keep_tool),
            autohide: flag("autohide", d.autohide),
            minimap: flag("minimap", d.minimap),
            snap: flag("snap", d.snap),
        };
        Ok((settings, current))
    }

    /// Write all drawings and settings, all of it or (on an error) none of it.
    pub fn save(&mut self, book: &Book, s: &Settings) -> Result<(), String> {
        self.write(book, s).map_err(said)?;
        self.written = book.sheets.iter().map(|s| (s.id, s.elements.clone())).collect();
        Ok(())
    }

    fn write(&mut self, book: &Book, s: &Settings) -> rusqlite::Result<()> {
        let change = self.db.transaction()?;
        for id in self.written.keys().filter(|id| book.sheet(**id).is_none()) {
            change.execute("DELETE FROM element WHERE drawing = ?1", [*id as i64])?;
        }
        change.execute("DELETE FROM drawing", [])?;
        {
            let mut add_sheet = change.prepare("INSERT INTO drawing VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)")?;
            let mut add = change.prepare("INSERT OR REPLACE INTO element VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24, ?25, ?26)")?;
            for (order, sheet) in book.sheets.iter().enumerate() {
                let drawing = sheet.id as i64;
                add_sheet.execute(params![order as i64, drawing, &*sheet.name, sheet.open, sheet.zoom, sheet.x, sheet.y])?;
                let old = self.written.get(&sheet.id);
                if old.is_some_and(|old| Arc::ptr_eq(old, &sheet.elements)) {
                    continue;
                }
                // rows are keyed by place in the list: drop those past its end, then write the
                // places that hold something else than before. A changed element is a new `Arc`.
                change.execute("DELETE FROM element WHERE drawing = ?1 AND place >= ?2", [drawing, sheet.elements.len() as i64])?;
                for (place, e) in sheet.elements.iter().enumerate() {
                    if old.and_then(|old| old.get(place)).is_some_and(|old| Arc::ptr_eq(old, e)) {
                        continue;
                    }
                    add.execute(params![
                        drawing,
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
                        e.style.round,
                        format::dash_name(e.style.dash),
                        e.style.opacity,
                        format::head_name(e.style.tail),
                        format::head_name(e.style.head),
                        bends_text(&e.mid),
                        line_number(e.style.line),
                        &e.text,
                        format::face_name(e.style.face),
                        e.style.size,
                        bind_text(&e.bind),
                    ])?;
                }
            }
            let flag = |v: bool| if v { "1" } else { "0" }.to_string();
            let mut set = change.prepare("INSERT OR REPLACE INTO setting VALUES (?1, ?2)")?;
            for (key, value) in [
                ("current", book.current.to_string()),
                ("grid", flag(s.grid)),
                ("dark", flag(s.dark)),
                ("stroke", colour_text(s.style.stroke)),
                ("fill_color", colour_text(s.style.fill_color)),
                ("fill", format::fill_name(s.style.fill).to_string()),
                ("width", s.style.width.to_string()),
                ("look", format::look_name(s.style.look).to_string()),
                ("round", flag(s.style.round)),
                ("dash", format::dash_name(s.style.dash).to_string()),
                ("opacity", s.style.opacity.to_string()),
                ("tail", format::head_name(s.style.tail).to_string()),
                ("head", format::head_name(s.style.head).to_string()),
                ("curved", line_number(s.style.line).to_string()),
                ("face", format::face_name(s.style.face).to_string()),
                ("size", s.style.size.to_string()),
                ("keep_tool", flag(s.keep_tool)),
                ("autohide", flag(s.autohide)),
                ("minimap", flag(s.minimap)),
                ("snap", flag(s.snap)),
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
    use crate::doc::{Dash, Fill, Look, Shape};

    #[test]
    fn saved_things_come_back_and_one_window_holds_the_drawings() {
        let folder = std::env::temp_dir().join(format!("rsdraw-test-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let _ = std::fs::remove_file(folder.join(FILE));
        let (mut store, mut book, settings) = Store::open(&folder).unwrap();
        assert!(book.sheets.len() == 1 && book.sheets[0].elements.is_empty() && settings == Settings::default());
        assert!(Store::open(&folder).err().is_some_and(|e| e.contains("another")));
        let style = Style { fill: Fill::Solid, look: Look::Sketch, round: true, dash: Dash::Dashed, opacity: 60, line: LineShape::Elbow, tail: crate::doc::Head::Bar, head: crate::doc::Head::HollowDot, ..Style::default() };
        let e = Element { id: 3, shape: Shape::Arrow, from: Point::new(1.5, -2.0), to: Point::new(30.0, 40.0), mid: vec![Point::new(5.5, -6.25), Point::new(0.1, 7.0)], angle: 0.0, style, seed: 8, text: String::new(), bind: [None; 2] };
        let new_shapes = Style { stroke: [9, 8, 7], fill: Fill::Hatch, look: Look::Rough, width: 2.0, ..style };
        let s = Settings { grid: true, dark: false, style: new_shapes, keep_tool: true, autohide: false, minimap: true, snap: false };
        let mut e = e;
        e.bind = [Some(Bind { id: 9, fx: 0.5, fy: -1.0, inside: true }), None];
        book.sheets[0].elements = Arc::new(vec![Arc::new(e.clone()), Arc::new(e.clone())]);
        store.save(&book, &s).unwrap();
        book.sheets[0].elements = Arc::new(vec![Arc::new(e.clone())]);
        book.add();
        book.add();
        book.sheets[1].elements = book.sheets[0].elements.clone();
        book.sheets[1].zoom = 2.5;
        book.sheets[2].elements = book.sheets[0].elements.clone();
        store.save(&book, &s).unwrap();
        // one drawing goes, one is closed, and the untouched first one stays on disk
        book.delete(3);
        book.close(1);
        book.rename(2, "Plan");
        store.save(&book, &s).unwrap();
        drop(store);
        let (store, back, settings) = Store::open(&folder).unwrap();
        assert_eq!(settings, s);
        assert_eq!((back.current, back.sheets.len()), (2, 2));
        assert_eq!((&*back.sheets[1].name, back.sheets[1].zoom, back.sheets[0].open), ("Plan", 2.5, false));
        for sheet in &back.sheets {
            assert_eq!(sheet.elements.iter().map(|e| Element::clone(e)).collect::<Vec<_>>(), [e.clone()]);
        }
        let left: i64 = store.db.query_row("SELECT count(*) FROM element", [], |r| r.get(0)).unwrap();
        assert_eq!(left, 2);
        store.db.execute_batch("PRAGMA user_version = 8").unwrap();
        drop(store);
        assert!(Store::open(&folder).err().is_some_and(|e| e.contains("newer")));
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn only_changed_elements_are_written() {
        let folder = std::env::temp_dir().join(format!("rsdraw-rows-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let _ = std::fs::remove_file(folder.join(FILE));
        let (mut store, mut book, settings) = Store::open(&folder).unwrap();
        let make = |id: u64| Arc::new(Element { id, shape: Shape::Line, from: Point::ZERO, to: Point::new(9.0, 9.0), mid: Vec::new(), angle: 0.0, style: Style::default(), seed: id, text: String::new(), bind: [None; 2] });
        let mut elements: Vec<Arc<Element>> = (1..=5).map(make).collect();
        book.sheets[0].elements = Arc::new(elements.clone());
        store.save(&book, &settings).unwrap();
        // rows touched by a save; the drawing list and settings are always written
        let touched = |store: &mut Store, book: &Book| {
            let before = store.db.total_changes();
            store.save(book, &settings).unwrap();
            store.db.total_changes() - before
        };
        let always = touched(&mut store, &book);
        let mut moved = Element::clone(&elements[2]);
        moved.to = Point::new(50.0, 60.0);
        elements[2] = Arc::new(moved);
        book.sheets[0].elements = Arc::new(elements.clone());
        assert_eq!(touched(&mut store, &book) - always, 1);
        elements.pop();
        book.sheets[0].elements = Arc::new(elements.clone());
        assert_eq!(touched(&mut store, &book) - always, 1);
        drop(store);
        let (_, back, _) = Store::open(&folder).unwrap();
        assert_eq!(back.sheets[0].elements, Arc::new(elements));
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn an_older_database_is_brought_up_to_date() {
        let folder = std::env::temp_dir().join(format!("rsdraw-old-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let _ = std::fs::remove_file(folder.join(FILE));
        let db = Connection::open(folder.join(FILE)).unwrap();
        db.execute_batch(
            "CREATE TABLE element (drawing INTEGER NOT NULL, place INTEGER NOT NULL, id INTEGER NOT NULL, shape TEXT NOT NULL,
                x0 REAL NOT NULL, y0 REAL NOT NULL, x1 REAL NOT NULL, y1 REAL NOT NULL, angle REAL NOT NULL, stroke BLOB NOT NULL,
                fill_color BLOB NOT NULL, fill TEXT NOT NULL, width REAL NOT NULL, look TEXT NOT NULL, seed INTEGER NOT NULL,
                PRIMARY KEY (drawing, place));
             CREATE TABLE drawing (place INTEGER PRIMARY KEY, id INTEGER NOT NULL UNIQUE, name TEXT NOT NULL, open INTEGER NOT NULL,
                zoom REAL NOT NULL, x REAL NOT NULL, y REAL NOT NULL);
             INSERT INTO drawing VALUES (0, 1, 'Old', 1, 1, 0, 0);
             INSERT INTO element VALUES (1, 0, 5, 'line', 0, 0, 1, 1, 0, x'000000', x'000000', 'none', 4, 'clean', 5);
             PRAGMA user_version = 1;",
        )
        .unwrap();
        drop(db);
        let (mut store, book, settings) = Store::open(&folder).unwrap();
        assert_eq!(book.sheets[0].elements[0].style, Style { stroke: [0, 0, 0], fill_color: [0, 0, 0], ..Style::default() });
        store.save(&book, &settings).unwrap();
        drop(store);
        assert!(Store::open(&folder).is_ok());
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
