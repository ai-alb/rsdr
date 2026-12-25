//! The database the drawings live in. One window holds it at a time.
//! No `egui` here, so it can be tested on its own.
//! Over 500 lines: the table, its upgrades, reading and writing name the same columns in order.

use crate::note::{DateForm, Note};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use rusqlite::{params, Connection};
use vello_common::kurbo::Point;

use crate::bindings::Keymap;
use crate::book::{Book, Sheet};
use crate::doc::{Bind, Element, LineShape, Style, MOST_GROUPS, TEXT_SIZES};
use crate::format;
use crate::history::Snapshot;
use crate::picture::encode::Jxl;
use crate::picture::origin::Origin;
use crate::picture::Picture;

pub const FILE: &str = "rsdraw.db";
/// Layout of the tables; a database with a higher number is left alone. 1 had no corners, dashes
/// or opacity; 2 no arrowhead kinds;
/// 3 no text; 4 no attached ends; 8 no pictures.
const LAYOUT: i64 = 27;

/// How the export window was last set.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Export {
    pub clear: bool,
    pub dark: bool,
    pub embed: bool,
    /// PNG pixels for each drawing unit: 1, 2 or 3.
    pub scale: u8,
    /// 0 PNG, 1 SVG, 2 SVG for Word.
    pub file: u8,
}

impl Default for Export {
    fn default() -> Self {
        Self { clear: false, dark: false, embed: false, scale: 2, file: 0 }
    }
}

impl Export {
    fn stored(self) -> String {
        format!("{},{},{},{},{}", u8::from(self.clear), u8::from(self.dark), u8::from(self.embed), self.scale, self.file)
    }

    /// Anything not understood gives the first values.
    fn from_stored(text: &str) -> Self {
        let parts: Vec<u8> = text.split(',').filter_map(|p| p.parse().ok()).collect();
        match parts[..] {
            [clear, dark, embed, scale @ 1..=3, file @ 0..=2] => Self { clear: clear == 1, dark: dark == 1, embed: embed == 1, scale, file },
            _ => Self::default(),
        }
    }
}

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
    /// Which key does what.
    pub keys: Keymap,
    /// Drags snap to other shapes.
    pub snap: bool,
    /// Arrow and line ends attach to shapes.
    pub binding: bool,
    /// The line of hints under the tools shows.
    pub hints: bool,
    /// The stats card shows.
    pub stats: bool,
    pub export: Export,
    /// The colour of the light canvas, a place in `theme::PAPERS`.
    pub paper: u8,
}

impl Default for Settings {
    fn default() -> Self {
        Self { grid: false, dark: true, style: Style::default(), keep_tool: false, autohide: true, minimap: false, snap: true, binding: true, hints: true, stats: false, export: Export::default(), paper: 0, keys: Keymap::default() }
    }
}

pub struct Store {
    db: Connection,
    /// The elements of each drawing as they are on disk, so only changed elements are written.
    written: HashMap<u64, Snapshot>,
    /// The pictures on disk. Their bytes are written once.
    stored: HashSet<u64>,
    /// Pictures of the shapes set aside: they stay on disk, whatever else showed them goes.
    aside: HashSet<u64>,
    /// Shapes that could not be read at `open`. Their rows are set aside, not removed: under
    /// the drawing's number made negative.
    pub damaged: usize,
}

fn said(e: rusqlite::Error) -> String {
    if e.sqlite_error_code() == Some(rusqlite::ErrorCode::DatabaseBusy) {
        "The drawings are open in another rsdraw window".into()
    } else {
        e.to_string()
    }
}

/// Make the file shrink when things are deleted. A database made without this has to be rebuilt
/// once (`VACUUM`, outside a transaction). If that fails, for example on a full disk, the database
/// is unchanged and still usable, and the next start tries again.
fn give_back_free_space(db: &Connection) {
    // 1 is FULL: every commit cuts the free pages off the end of the file
    let mode: rusqlite::Result<i64> = db.query_row("PRAGMA auto_vacuum", [], |r| r.get(0));
    if mode.is_ok_and(|mode| mode != 1) {
        let _ = db.execute_batch("PRAGMA auto_vacuum = FULL; VACUUM");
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

/// Pinned pieces as stored: their ends one after another, as bends are.
fn pins(text: &str) -> Option<Vec<[Point; 2]>> {
    let points = bends(text)?;
    (points.len() % 2 == 0).then(|| points.chunks_exact(2).map(|p| [p[0], p[1]]).collect())
}

/// The attached ends of a line as stored: `id,fx,fy;id,fx,fy`, an empty part for a free end.
/// A fourth field `i` marks an end that lies inside its shape, `f` one fixed on its spot.
/// Empty if both are free.
fn bind_text(bind: &[Option<Bind>; 2]) -> String {
    if bind.iter().all(Option::is_none) {
        return String::new();
    }
    bind.map(|b| b.map_or_else(String::new, |b| format!("{},{},{}{}", b.id, b.fx, b.fy, if b.fixed { ",f" } else if b.inside { ",i" } else { "" }))).join(";")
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
        let mut bind = Bind { id: fields.next()?.parse().ok()?, fx: fields.next()?.parse().ok()?, fy: fields.next()?.parse().ok()?, inside: false, fixed: false };
        (bind.inside, bind.fixed) = match fields.next() {
            None => (false, false),
            Some("i") => (true, false),
            Some("f") => (true, true),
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
        // In exclusive mode the journal is kept after a commit, old rows and picture bytes included,
        // until the app closes. This empties it at every commit.
        db.pragma_update(None, "journal_mode", "TRUNCATE").map_err(said)?;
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
                bind TEXT NOT NULL DEFAULT '', pins TEXT NOT NULL DEFAULT '', picture INTEGER NOT NULL DEFAULT 0,
                mirror INTEGER NOT NULL DEFAULT 0, pressure INTEGER NOT NULL DEFAULT 0,
                link TEXT NOT NULL DEFAULT '', grouped TEXT NOT NULL DEFAULT '',
                locked INTEGER NOT NULL DEFAULT 0, text_align TEXT NOT NULL DEFAULT 'auto',
                text_valign TEXT NOT NULL DEFAULT 'middle', ink TEXT NOT NULL DEFAULT '', note_day INTEGER NOT NULL DEFAULT 0,
                note_base REAL NOT NULL DEFAULT 0, crop TEXT NOT NULL DEFAULT '', frame INTEGER NOT NULL DEFAULT 0,
                date_face TEXT NOT NULL DEFAULT 'sans', date_size REAL NOT NULL DEFAULT 12,
                date_form INTEGER NOT NULL DEFAULT 0, outline TEXT NOT NULL DEFAULT '',
                wrap REAL NOT NULL DEFAULT 0, force BLOB NOT NULL DEFAULT x'', PRIMARY KEY (drawing, place));
             CREATE TABLE IF NOT EXISTS picture (id INTEGER PRIMARY KEY, bytes BLOB NOT NULL, name TEXT NOT NULL DEFAULT '',
                modified INTEGER NOT NULL DEFAULT 0, created INTEGER NOT NULL DEFAULT 0);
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
        if (1..=7).contains(&layout) {
            db.execute_batch("ALTER TABLE element ADD COLUMN pins TEXT NOT NULL DEFAULT '';").map_err(said)?;
        }
        if (1..=8).contains(&layout) {
            db.execute_batch("ALTER TABLE element ADD COLUMN picture INTEGER NOT NULL DEFAULT 0;").map_err(said)?;
        }
        if (1..=9).contains(&layout) {
            db.execute_batch("ALTER TABLE element ADD COLUMN mirror INTEGER NOT NULL DEFAULT 0;").map_err(said)?;
        }
        if (1..=10).contains(&layout) {
            db.execute_batch("ALTER TABLE element ADD COLUMN pressure INTEGER NOT NULL DEFAULT 0;").map_err(said)?;
        }
        if (1..=12).contains(&layout) {
            db.execute_batch("ALTER TABLE element ADD COLUMN link TEXT NOT NULL DEFAULT '';").map_err(said)?;
        }
        if (1..=13).contains(&layout) {
            db.execute_batch("ALTER TABLE element ADD COLUMN grouped TEXT NOT NULL DEFAULT '';").map_err(said)?;
        }
        // the picture table came with layout 9; an older database has just had it made whole
        if (9..=14).contains(&layout) {
            db.execute_batch(
                "ALTER TABLE picture ADD COLUMN name TEXT NOT NULL DEFAULT '';
                 ALTER TABLE picture ADD COLUMN modified INTEGER NOT NULL DEFAULT 0;
                 ALTER TABLE picture ADD COLUMN created INTEGER NOT NULL DEFAULT 0;",
            )
            .map_err(said)?;
        }
        if (1..=15).contains(&layout) {
            db.execute_batch("ALTER TABLE element ADD COLUMN locked INTEGER NOT NULL DEFAULT 0;").map_err(said)?;
        }
        if (1..=16).contains(&layout) {
            db.execute_batch(
                "ALTER TABLE element ADD COLUMN text_align TEXT NOT NULL DEFAULT 'auto';
                 ALTER TABLE element ADD COLUMN text_valign TEXT NOT NULL DEFAULT 'middle';",
            )
            .map_err(said)?;
        }
        if (1..=18).contains(&layout) {
            db.execute_batch("ALTER TABLE element ADD COLUMN ink TEXT NOT NULL DEFAULT '';").map_err(said)?;
        }
        if (1..=19).contains(&layout) {
            db.execute_batch(
                "ALTER TABLE element ADD COLUMN note_day INTEGER NOT NULL DEFAULT 0;
                 ALTER TABLE element ADD COLUMN note_base REAL NOT NULL DEFAULT 0;",
            )
            .map_err(said)?;
        }
        if (1..=20).contains(&layout) {
            db.execute_batch("ALTER TABLE element ADD COLUMN crop TEXT NOT NULL DEFAULT '';").map_err(said)?;
        }
        if (1..=21).contains(&layout) {
            db.execute_batch("ALTER TABLE element ADD COLUMN frame INTEGER NOT NULL DEFAULT 0;").map_err(said)?;
        }
        if (1..=22).contains(&layout) {
            db.execute_batch(
                "ALTER TABLE element ADD COLUMN date_face TEXT NOT NULL DEFAULT 'sans';
                 ALTER TABLE element ADD COLUMN date_size REAL NOT NULL DEFAULT 12;",
            )
            .map_err(said)?;
        }
        if (1..=23).contains(&layout) {
            db.execute_batch("ALTER TABLE element ADD COLUMN date_form INTEGER NOT NULL DEFAULT 0;").map_err(said)?;
        }
        if (1..=24).contains(&layout) {
            db.execute_batch("ALTER TABLE element ADD COLUMN outline TEXT NOT NULL DEFAULT '';").map_err(said)?;
        }
        if (1..=25).contains(&layout) {
            db.execute_batch("ALTER TABLE element ADD COLUMN wrap REAL NOT NULL DEFAULT 0;").map_err(said)?;
        }
        if (1..=26).contains(&layout) {
            db.execute_batch("ALTER TABLE element ADD COLUMN force BLOB NOT NULL DEFAULT x'';").map_err(said)?;
        }
        // one transaction up to the new layout number: stopped in between, all of it is done again
        let mut store = Self { db, written: HashMap::new(), stored: HashSet::new(), aside: HashSet::new(), damaged: 0 };
        let pictures = store.pictures()?;
        store.stored = pictures.keys().copied().collect();
        store.bring_back().map_err(said)?;
        let (mut sheets, damaged) = store.sheets(&pictures)?;
        // a picture that a shape set aside shows must stay on disk
        store.aside = store.pictures_aside().map_err(said)?;
        store.damaged = damaged;
        if (1..=21).contains(&layout) {
            store.assume_frames(&mut sheets)?;
        }
        store.db.execute_batch("PRAGMA user_version = 27; COMMIT").map_err(said)?;
        give_back_free_space(&store.db);
        store.written = sheets.iter().map(|s| (s.id, s.elements.clone())).collect();
        let (settings, current) = store.settings().map_err(said)?;
        store.jxl_modes(&mut sheets);
        Ok((store, Book::new(sheets, current), settings))
    }

    /// Shapes set aside at an earlier start go back on top of their drawing, to be tried
    /// again: this version may be able to read them.
    fn bring_back(&self) -> rusqlite::Result<()> {
        self.db.execute(
            "UPDATE element SET drawing = -drawing,
                place = place + 1 + COALESCE((SELECT MAX(o.place) FROM element AS o WHERE o.drawing = -element.drawing), -1)
             WHERE drawing < 0 AND -drawing IN (SELECT id FROM drawing)",
            [],
        )?;
        Ok(())
    }

    /// Move the rows at `bad` out of the drawing, then close the gaps: a save goes by place, so
    /// the rows left must be at the places of the list. `good`: their places, in order.
    fn set_aside(&self, drawing: u64, good: &[i64], bad: &[i64]) -> rusqlite::Result<()> {
        let drawing = drawing as i64;
        for place in bad {
            self.db.execute(
                "UPDATE element SET drawing = -?1, place = (SELECT COALESCE(MAX(place), -1) + 1 FROM element WHERE drawing = -?1)
                 WHERE drawing = ?1 AND place = ?2",
                [drawing, *place],
            )?;
        }
        for (to, &from) in good.iter().enumerate() {
            if to as i64 != from {
                self.db.execute("UPDATE element SET place = ?3 WHERE drawing = ?1 AND place = ?2", [drawing, from, to as i64])?;
            }
        }
        Ok(())
    }

    /// The first number past the ids of the shapes set aside, which are not in the book: a new
    /// shape must not take one of them. Ids too large to count on from are no concern.
    pub fn past_aside(&self) -> u64 {
        let largest = self.db.query_row("SELECT MAX(id) FROM element WHERE drawing < 0 AND id >= 0 AND id < 4503599627370496", [], |r| r.get::<_, Option<i64>>(0));
        largest.ok().flatten().map_or(0, |id| id as u64 + 1)
    }

    /// The pictures of the shapes set aside.
    fn pictures_aside(&self) -> rusqlite::Result<HashSet<u64>> {
        let mut query = self.db.prepare("SELECT picture FROM element WHERE drawing < 0")?;
        let rows = query.query_map([], |r| Ok(r.get::<_, i64>(0).ok()))?;
        rows.filter_map(|row| row.map(|id| id.map(|id| id as u64)).transpose()).collect()
    }

    /// Drawings from before frames were stored get their members, written with the new layout.
    fn assume_frames(&self, sheets: &mut [Sheet]) -> Result<(), String> {
        for sheet in sheets {
            let mut elements: Vec<Element> = sheet.elements.iter().map(|e| Element::clone(e)).collect();
            crate::frames::assume(&mut elements);
            for e in &elements {
                if let Some(frame) = e.frame {
                    self.db.execute("UPDATE element SET frame = ?1 WHERE drawing = ?2 AND id = ?3", [frame as i64, sheet.id as i64, e.id as i64]).map_err(said)?;
                }
            }
            sheet.elements = Arc::new(elements.into_iter().map(Arc::new).collect());
        }
        Ok(())
    }

    /// A picture that cannot be read is left out, its row untouched; the shapes that show it
    /// are then set aside.
    fn pictures(&self) -> Result<HashMap<u64, Arc<Picture>>, String> {
        let mut query = self.db.prepare("SELECT id, bytes, name, modified, created FROM picture").map_err(said)?;
        let rows = query
            .query_map([], |r| {
                let read = || -> rusqlite::Result<_> {
                    let origin = Origin { name: r.get(2)?, modified: r.get::<_, i64>(3)? as u64, created: r.get::<_, i64>(4)? as u64 };
                    Ok((r.get::<_, i64>(0)? as u64, r.get::<_, Vec<u8>>(1)?, origin))
                };
                Ok(read().ok())
            })
            .map_err(said)?;
        let mut pictures = HashMap::new();
        for row in rows {
            let Some((id, bytes, origin)) = row.map_err(said)? else { continue };
            if let Ok(picture) = Picture::new(bytes) {
                pictures.insert(id, Arc::new(picture.from_file(origin)));
            }
        }
        Ok(pictures)
    }

    /// The drawings, and how many of their shapes were set aside.
    fn sheets(&self, pictures: &HashMap<u64, Arc<Picture>>) -> Result<(Vec<Sheet>, usize), String> {
        let mut query = self.db.prepare("SELECT id, name, open, zoom, x, y FROM drawing ORDER BY place").map_err(said)?;
        let rows = query
            .query_map([], |r| {
                let id: i64 = r.get(0)?;
                let name: String = r.get(1)?;
                // a view that is not a number would leave the drawing nowhere to be seen
                let number = |i: usize, other: f64| r.get::<_, f64>(i).map(|v| if v.is_finite() { v } else { other });
                Ok(Sheet { id: id as u64, name: name.into(), open: r.get(2)?, zoom: number(3, 1.0)?, x: number(4, 0.0)?, y: number(5, 0.0)?, elements: Snapshot::default(), jxl: Jxl::Original })
            })
            .map_err(said)?;
        let mut sheets = rows.collect::<rusqlite::Result<Vec<_>>>().map_err(said)?;
        let mut damaged = 0;
        for sheet in &mut sheets {
            let (elements, good, bad) = self.elements(sheet.id, pictures)?;
            // rows brought back may have left gaps, and a save goes by place
            let gaps = good.iter().enumerate().any(|(at, &place)| place != at as i64);
            if gaps || !bad.is_empty() {
                self.set_aside(sheet.id, &good, &bad).map_err(said)?;
                damaged += bad.len();
            }
            sheet.elements = Arc::new(elements.into_iter().map(Arc::new).collect());
        }
        Ok((sheets, damaged))
    }

    /// The shapes of a drawing, their places, and the places of the rows that cannot be read:
    /// those must be set aside before a save, which would write over them.
    fn elements(&self, drawing: u64, pictures: &HashMap<u64, Arc<Picture>>) -> Result<(Vec<Element>, Vec<i64>, Vec<i64>), String> {
        let mut query = self
            .db
            .prepare("SELECT id, shape, x0, y0, x1, y1, angle, stroke, fill_color, fill, width, look, seed, round, dash, opacity, tail, head, mid, curved, text, face, size, bind, pins, picture, mirror, pressure, link, grouped, locked, text_align, text_valign, ink, note_day, note_base, crop, frame, date_face, date_size, date_form, outline, wrap, force, place FROM element WHERE drawing = ?1 ORDER BY place")
            .map_err(said)?;
        let rows = query
            .query_map([drawing as i64], |r| {
                let read = || -> rusqlite::Result<Option<Element>> {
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
                    let held: String = r.get(24)?;
                    let picture = pictures.get(&(r.get::<_, i64>(25)? as u64)).cloned();
                    let mirror: u8 = r.get(26)?;
                    let pressure: bool = r.get(27)?;
                    let link: String = r.get(28)?;
                    let grouped: String = r.get(29)?;
                    let locked: bool = r.get(30)?;
                    let (day, base): (i64, f64) = (r.get(34)?, r.get(35)?);
                    let note = (base > 0.0).then(|| Note { day: day as u32, base });
                    let parts: Vec<f64> = r.get::<_, String>(36)?.split(',').filter_map(|p| p.parse().ok()).collect();
                    let crop = <[f64; 4]>::try_from(parts).ok();
                    let frame = Some(r.get::<_, i64>(37)? as u64).filter(|&f| f != 0);
                    let (align, valign): (String, String) = (r.get(31)?, r.get(32)?);
                    let ink: String = r.get(33)?;
                    let (date_face, date_size): (String, f64) = (r.get(38)?, r.get(39)?);
                    let date_form = DateForm::from_code(u64::from(r.get::<_, u8>(40)?));
                    // a damaged outline leaves a path without one, and `sound` then drops the row
                    let outline = serde_json::from_str(&r.get::<_, String>(41)?).ok().and_then(|v| crate::vector::Outline::from_json(&v)).map(std::sync::Arc::new);
                    let wrap = Some(r.get::<_, f64>(42)?).filter(|&w| w != 0.0);
                    let force: Vec<u8> = r.get(43)?;
                    // a name that is not one of ours is a damaged row, like the others
                    let aligned = format::align_named(&align).zip(format::valign_named(&valign));
                    let groups: Vec<u64> = grouped.split_terminator(',').map_while(|g| g.parse().ok()).take(MOST_GROUPS).collect();
                    let mirror = [mirror & 1 != 0, mirror & 2 != 0];
                    Ok(names.zip(heads).zip(bends(&mid)).zip(format::face_named(&face)).zip(binds(&bind)).zip(pins(&held)).zip(aligned).zip(format::face_named(&date_face)).zip(date_form).map(|((((((((((shape, fill), (look, dash)), (tail, head)), mid), face), bind), pins), (align, valign)), date_face), date_form)| {
                        let style = Style { stroke, ink: colour(&ink), fill_color, fill, width, look, round, pressure, dash, opacity, tail, head, line: line_numbered(line), face, size, align, valign, date_face, date_size, date_form };
                        Element { id: id as u64, shape, from, to, mid, angle, style, seed: seed as u64, text, bind, pins, picture, mirror, link, groups, locked, note, crop, frame, outline, wrap, force }
                    }))
                };
                Ok((r.get::<_, i64>(44)?, read().ok().flatten().filter(format::sound).map(fitted)))
            })
            .map_err(said)?;
        let (mut elements, mut good, mut bad) = (Vec::new(), Vec::new(), Vec::new());
        for row in rows {
            let (place, element) = row.map_err(said)?;
            match element {
                Some(element) => {
                    elements.push(element);
                    good.push(place);
                }
                None => bad.push(place),
            }
        }
        Ok((elements, good, bad))
    }

    /// The setting `jxl`: `drawing:mode,` for each drawing that re-encodes. A row, not a column,
    /// so that the layout stays and an older version ignores it.
    fn jxl_modes(&self, sheets: &mut [Sheet]) {
        let row: rusqlite::Result<String> = self.db.query_row("SELECT value FROM setting WHERE key = 'jxl'", [], |r| r.get(0));
        for (id, code) in row.unwrap_or_default().split_terminator(',').filter_map(|p| p.split_once(':')) {
            let sheet = sheets.iter_mut().find(|s| id.parse() == Ok(s.id));
            if let (Some(sheet), Ok(code)) = (sheet, code.parse()) {
                sheet.jxl = Jxl::from_code(code);
            }
        }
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
                ink: map.get("ink").and_then(|v| colour(v)),
                fill_color: map.get("fill_color").and_then(|v| colour(v)).unwrap_or(d.style.fill_color),
                fill: map.get("fill").and_then(|v| format::fill_named(v)).unwrap_or(d.style.fill),
                width: map.get("width").and_then(|v| v.parse().ok()).filter(|w: &f64| *w > 0.0 && *w <= 100.0).unwrap_or(d.style.width),
                look: map.get("look").and_then(|v| format::look_named(v)).unwrap_or(d.style.look),
                round: flag("round", d.style.round),
                pressure: flag("pressure", d.style.pressure),
                dash: map.get("dash").and_then(|v| format::dash_named(v)).unwrap_or(d.style.dash),
                opacity: map.get("opacity").and_then(|v| v.parse().ok()).filter(|o| (10..=100).contains(o)).unwrap_or(d.style.opacity),
                tail: map.get("tail").and_then(|v| format::head_named(v)).unwrap_or(d.style.tail),
                head: map.get("head").and_then(|v| format::head_named(v)).unwrap_or(d.style.head),
                line: map.get("curved").and_then(|v| v.parse().ok()).map_or(d.style.line, line_numbered),
                face: map.get("face").and_then(|v| format::face_named(v)).unwrap_or(d.style.face),
                size: map.get("size").and_then(|v| v.parse().ok()).filter(|v| (TEXT_SIZES.0..=TEXT_SIZES.1).contains(v)).unwrap_or(d.style.size),
                align: map.get("align").and_then(|v| format::align_named(v)).unwrap_or(d.style.align),
                valign: map.get("valign").and_then(|v| format::valign_named(v)).unwrap_or(d.style.valign),
                date_face: map.get("date_face").and_then(|v| format::face_named(v)).unwrap_or(d.style.date_face),
                date_size: map.get("date_size").and_then(|v| v.parse().ok()).filter(|v| (crate::note::DATE_SIZES.0..=crate::note::DATE_SIZES.1).contains(v)).unwrap_or(d.style.date_size),
                date_form: map.get("date_form").and_then(|v| v.parse().ok()).and_then(DateForm::from_code).unwrap_or(d.style.date_form),
            },
            keep_tool: flag("keep_tool", d.keep_tool),
            autohide: flag("autohide", d.autohide),
            minimap: flag("minimap", d.minimap),
            snap: flag("snap", d.snap),
            binding: flag("binding", d.binding),
            hints: flag("hints", d.hints),
            stats: flag("stats", d.stats),
            paper: map.get("paper").and_then(|v| v.parse().ok()).unwrap_or(d.paper),
            export: map.get("export").map_or(d.export, |v| Export::from_stored(v)),
            keys: map.get("keys").map_or(d.keys, |v| Keymap::from_stored(v)),
        };
        Ok((settings, current))
    }

    /// Write all drawings and settings, all of it or (on an error) none of it.
    pub fn save(&mut self, book: &Book, s: &Settings) -> Result<(), String> {
        self.write(book, s).map_err(said)?;
        self.written = book.sheets.iter().map(|s| (s.id, s.elements.clone())).collect();
        self.stored = pictures_of(book);
        Ok(())
    }

    fn write(&mut self, book: &Book, s: &Settings) -> rusqlite::Result<()> {
        let needed = pictures_of(book);
        let mut added = HashSet::new();
        let change = self.db.transaction()?;
        for id in self.stored.difference(&needed).filter(|id| !self.aside.contains(id)) {
            change.execute("DELETE FROM picture WHERE id = ?1", [*id as i64])?;
        }
        for id in self.written.keys().filter(|id| book.sheet(**id).is_none()) {
            // with what was set aside: a deleted drawing is gone
            change.execute("DELETE FROM element WHERE drawing = ?1 OR drawing = -?1", [*id as i64])?;
        }
        change.execute("DELETE FROM drawing", [])?;
        {
            let mut add_sheet = change.prepare("INSERT INTO drawing VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)")?;
            let mut add = change.prepare("INSERT OR REPLACE INTO element VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24, ?25, ?26, ?27, ?28, ?29, ?30, ?31, ?32, ?33, ?34, ?35, ?36, ?37, ?38, ?39, ?40, ?41, ?42, ?43, ?44, ?45, ?46)")?;
            let mut keep = change.prepare("INSERT OR REPLACE INTO picture VALUES (?1, ?2, ?3, ?4, ?5)")?;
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
                    if let Some(p) = e.picture.as_ref().filter(|p| !self.stored.contains(&p.id) && added.insert(p.id)) {
                        let (name, modified, created) = p.origin.as_ref().map_or(("", 0, 0), |o| (o.name.as_str(), o.modified as i64, o.created as i64));
                        keep.execute(params![p.id as i64, &p.bytes, name, modified, created])?;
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
                        bends_text(e.pins.as_flattened()),
                        e.picture.as_ref().map_or(0, |p| p.id as i64),
                        u8::from(e.mirror[0]) | u8::from(e.mirror[1]) << 1,
                        e.style.pressure,
                        &e.link,
                        e.groups.iter().map(|g| format!("{g},")).collect::<String>(),
                        e.locked,
                        format::align_name(e.style.align),
                        format::valign_name(e.style.valign),
                        e.style.ink.map_or_else(String::new, colour_text),
                        e.note.map_or(0, |n| i64::from(n.day)),
                        e.note.map_or(0.0, |n| n.base),
                        e.crop.map_or_else(String::new, |[l, t, r, b]| format!("{l},{t},{r},{b}")),
                        e.frame.map_or(0, |f| f as i64),
                        format::face_name(e.style.date_face),
                        e.style.date_size,
                        e.style.date_form.code(),
                        e.outline.as_ref().map_or_else(String::new, |o| o.to_json().to_string()),
                        e.wrap.unwrap_or(0.0),
                        &e.force,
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
                ("ink", s.style.ink.map_or_else(String::new, colour_text)),
                ("fill_color", colour_text(s.style.fill_color)),
                ("fill", format::fill_name(s.style.fill).to_string()),
                ("width", s.style.width.to_string()),
                ("look", format::look_name(s.style.look).to_string()),
                ("round", flag(s.style.round)),
                ("pressure", flag(s.style.pressure)),
                ("dash", format::dash_name(s.style.dash).to_string()),
                ("opacity", s.style.opacity.to_string()),
                ("tail", format::head_name(s.style.tail).to_string()),
                ("head", format::head_name(s.style.head).to_string()),
                ("curved", line_number(s.style.line).to_string()),
                ("face", format::face_name(s.style.face).to_string()),
                ("size", s.style.size.to_string()),
                ("align", format::align_name(s.style.align).to_string()),
                ("valign", format::valign_name(s.style.valign).to_string()),
                ("date_face", format::face_name(s.style.date_face).to_string()),
                ("date_size", s.style.date_size.to_string()),
                ("date_form", s.style.date_form.code().to_string()),
                ("keep_tool", flag(s.keep_tool)),
                ("autohide", flag(s.autohide)),
                ("minimap", flag(s.minimap)),
                ("snap", flag(s.snap)),
                ("binding", flag(s.binding)),
                ("hints", flag(s.hints)),
                ("stats", flag(s.stats)),
                ("export", s.export.stored()),
                ("paper", s.paper.to_string()),
                ("keys", s.keys.stored()),
                ("jxl", book.sheets.iter().filter(|s| s.jxl != Jxl::Original).map(|s| format!("{}:{},", s.id, s.jxl.code())).collect()),
            ] {
                set.execute(params![key, value])?;
            }
        }
        change.commit()
    }
}

/// The pictures the drawings use.
fn pictures_of(book: &Book) -> HashSet<u64> {
    book.sheets.iter().flat_map(|s| s.elements.iter()).filter_map(|e| e.picture.as_ref()).map(|p| p.id).collect()
}
