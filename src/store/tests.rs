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
    let e = Element { id: 3, shape: Shape::Arrow, from: Point::new(1.5, -2.0), to: Point::new(30.0, 40.0), mid: vec![Point::new(5.5, -6.25), Point::new(0.1, 7.0)], angle: 0.0, style, seed: 8, text: String::new(), bind: [None; 2], pins: vec![[Point::new(5.5, -6.25), Point::new(0.1, -6.25)], [Point::new(0.1, 7.0), Point::new(0.1, 40.0)]], picture: None, mirror: [false; 2], link: String::new(), groups: Vec::new(), locked: false, note: None, crop: None, frame: None, outline: None, wrap: None, force: Vec::new() };
    let new_shapes = Style { stroke: [9, 8, 7], fill: Fill::Hatch, look: Look::Rough, width: 2.0, ..style };
    let mut keys = crate::bindings::Keymap::default();
    keys.remove(crate::bindings::Act::Grid, 0);
    let s = Settings { grid: true, dark: false, style: new_shapes, keep_tool: true, autohide: false, minimap: true, snap: false, binding: false, hints: false, stats: true, paper: 2, export: Export { clear: true, dark: true, embed: true, scale: 3, file: 2 }, keys };
    let mut e = e;
    e.bind = [Some(Bind { id: 9, fx: 0.5, fy: -1.0, inside: true, fixed: false }), None];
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
    store.db.pragma_update(None, "user_version", LAYOUT + 1).unwrap();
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
    let make = |id: u64| Arc::new(Element { id, shape: Shape::Line, from: Point::ZERO, to: Point::new(9.0, 9.0), mid: Vec::new(), angle: 0.0, style: Style::default(), seed: id, text: String::new(), bind: [None; 2], pins: Vec::new(), picture: None, mirror: [false; 2], link: String::new(), groups: Vec::new(), locked: false, note: None, crop: None, frame: None, outline: None, wrap: None, force: Vec::new() });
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

#[test]
fn a_picture_is_written_once_and_goes_with_its_last_element() {
    let folder = std::env::temp_dir().join(format!("rsdraw-pictures-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let _ = std::fs::remove_file(folder.join(FILE));
    let (mut store, mut book, settings) = Store::open(&folder).unwrap();
    let mut bytes = std::io::Cursor::new(Vec::new());
    image::RgbaImage::new(3, 2).write_to(&mut bytes, image::ImageFormat::Png).unwrap();
    let picture = Some(Arc::new(crate::picture::Picture::new(bytes.into_inner()).unwrap()));
    let make = |id: u64, to: f64| Arc::new(Element { id, shape: Shape::Image, from: Point::ZERO, to: Point::new(to, to), mid: Vec::new(), angle: 0.0, style: Style::default(), seed: id, text: String::new(), bind: [None; 2], pins: Vec::new(), picture: picture.clone(), mirror: [false; 2], link: String::new(), groups: Vec::new(), locked: false, note: None, crop: None, frame: None, outline: None, wrap: None, force: Vec::new() });
    let pictures = |store: &Store| store.db.query_row("SELECT count(*) FROM picture", [], |r| r.get::<_, i64>(0)).unwrap();
    book.sheets[0].elements = Arc::new(vec![make(1, 9.0), make(2, 9.0)]);
    store.save(&book, &settings).unwrap();
    assert_eq!(pictures(&store), 1);
    // a move writes the element's row and no picture
    let before = store.db.total_changes();
    store.save(&book, &settings).unwrap();
    let always = store.db.total_changes() - before;
    book.sheets[0].elements = Arc::new(vec![make(1, 20.0), book.sheets[0].elements[1].clone()]);
    let before = store.db.total_changes();
    store.save(&book, &settings).unwrap();
    assert_eq!(store.db.total_changes() - before - always, 1);
    drop(store);
    let (mut store, mut book, settings) = Store::open(&folder).unwrap();
    assert_eq!(book.sheets[0].elements[0].picture, picture);
    let kept = book.sheets[0].elements.clone();
    book.sheets[0].elements = Snapshot::default();
    store.save(&book, &settings).unwrap();
    assert_eq!(pictures(&store), 0);
    // undo brings the elements back, and the picture is written again
    book.sheets[0].elements = kept;
    store.save(&book, &settings).unwrap();
    assert_eq!(pictures(&store), 1);
    drop(store);
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn the_file_shrinks_after_a_delete_also_for_an_older_database() {
    let folder = std::env::temp_dir().join(format!("rsdraw-shrink-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join(FILE);
    let _ = std::fs::remove_file(&file);
    let size = || std::fs::metadata(&file).unwrap().len();
    // a database as made before: deleted data stays in the file as free space
    let old = Connection::open(&file).unwrap();
    old.execute_batch("CREATE TABLE junk (b BLOB); INSERT INTO junk VALUES (zeroblob(1000000)); DELETE FROM junk").unwrap();
    drop(old);
    assert!(size() > 1_000_000);
    let (store, _, _) = Store::open(&folder).unwrap();
    assert!(size() < 200_000);
    store.db.execute_batch("INSERT INTO junk VALUES (zeroblob(1000000))").unwrap();
    assert!(size() > 1_000_000);
    store.db.execute_batch("DELETE FROM junk").unwrap();
    assert!(size() < 200_000);
    drop(store);
    std::fs::remove_dir_all(&folder).unwrap();
}
