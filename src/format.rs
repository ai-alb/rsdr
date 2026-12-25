//! The `.rsdraw` file (JSON) for import and export, and the names elements are stored under.
//! No `egui` here, so it can be tested on its own.

use crate::note::{DateForm, Note};
use std::collections::HashMap;
use std::sync::Arc;

use serde_json::{json, Value};
use vello_common::kurbo::Point;

use crate::doc::{Bind, Dash, Element, Face, Fill, Head, LineShape, Look, Shape, Style, MOST_BENDS, MOST_GROUPS, MOST_PINS, TEXT_SIZES, TextAlign, VAlign};
use crate::picture::origin::Origin;
use crate::picture::Picture;

const APP: &str = "rsdraw";
/// Version 1 had no corners, dashes or opacity; version 2 no arrowhead kinds;
/// version 3 no text; version 4 no ids or attached ends;
/// version 6 no elbow arrows; version 7 no pinned pieces; version 8 no pictures;
/// version 9 no mirrored pictures; version 10 no pen pressure; version 11 no fixed ends;
/// version 12 no links; version 13 no groups; version 14 no picture names;
/// version 15 no locked shapes;
/// version 16 no text alignment; version 18 no label colour of its own;
/// version 19 no sticky notes;
/// version 20 no cropped pictures;
/// version 21 no frames; version 25 no paths.
const VERSION: u64 = 28;
/// The longest text of one element, in bytes.
pub const MOST_TEXT: usize = 100_000;
/// Coordinates further out than this are a damaged file.
pub(crate) const FAR: f64 = 1e9;
const WIDEST: f64 = 1000.0;
/// Ids and seeds count up from the largest one read, so none may be near the end of the range.
const MOST: u64 = 1 << 53;

const SHAPES: [(Shape, &str); 10] =
    [(Shape::Rectangle, "rectangle"), (Shape::Diamond, "diamond"), (Shape::Ellipse, "ellipse"), (Shape::Line, "line"), (Shape::Arrow, "arrow"), (Shape::Pen, "pen"), (Shape::Text, "text"), (Shape::Image, "image"), (Shape::Frame, "frame"), (Shape::Path, "path")];
const ALIGNS: [(TextAlign, &str); 4] = [(TextAlign::Auto, "auto"), (TextAlign::Left, "left"), (TextAlign::Centre, "center"), (TextAlign::Right, "right")];
const VALIGNS: [(VAlign, &str); 3] = [(VAlign::Top, "top"), (VAlign::Middle, "middle"), (VAlign::Bottom, "bottom")];
const FACES: [(Face, &str); 4] = [(Face::Hand, "hand"), (Face::Sans, "normal"), (Face::Serif, "serif"), (Face::Code, "code")];
const FILLS: [(Fill, &str); 3] = [(Fill::None, "none"), (Fill::Hatch, "hatch"), (Fill::Solid, "solid")];
const DASHES: [(Dash, &str); 3] = [(Dash::Solid, "solid"), (Dash::Dashed, "dashed"), (Dash::Dotted, "dotted")];
const LOOKS: [(Look, &str); 3] = [(Look::Clean, "clean"), (Look::Sketch, "sketch"), (Look::Rough, "rough")];

const HEADS: [(Head, &str); 13] = [
    (Head::None, "none"),
    (Head::Open, "arrow"),
    (Head::Double, "double"),
    (Head::Half, "half"),
    (Head::Triangle, "triangle"),
    (Head::HollowTriangle, "otriangle"),
    (Head::Diamond, "diamond"),
    (Head::HollowDiamond, "odiamond"),
    (Head::Dot, "dot"),
    (Head::HollowDot, "odot"),
    (Head::Bar, "bar"),
    (Head::Crow, "crow"),
    (Head::Cross, "cross"),
];

fn name_of<T: Copy + PartialEq>(table: &[(T, &'static str)], value: T) -> &'static str {
    table.iter().find(|(v, _)| *v == value).map_or("", |(_, n)| *n)
}

fn named<T: Copy>(table: &[(T, &'static str)], name: &str) -> Option<T> {
    table.iter().find(|(_, n)| *n == name).map(|(v, _)| *v)
}

pub fn shape_name(v: Shape) -> &'static str {
    name_of(&SHAPES, v)
}

pub fn shape_named(name: &str) -> Option<Shape> {
    named(&SHAPES, name)
}

pub fn fill_name(v: Fill) -> &'static str {
    name_of(&FILLS, v)
}

pub fn fill_named(name: &str) -> Option<Fill> {
    named(&FILLS, name)
}

pub fn look_name(v: Look) -> &'static str {
    name_of(&LOOKS, v)
}

pub fn look_named(name: &str) -> Option<Look> {
    named(&LOOKS, name)
}

pub fn dash_name(v: Dash) -> &'static str {
    name_of(&DASHES, v)
}

pub fn dash_named(name: &str) -> Option<Dash> {
    named(&DASHES, name)
}

pub fn head_name(v: Head) -> &'static str {
    name_of(&HEADS, v)
}

pub fn head_named(name: &str) -> Option<Head> {
    named(&HEADS, name)
}

pub fn align_name(v: TextAlign) -> &'static str {
    name_of(&ALIGNS, v)
}

pub fn align_named(name: &str) -> Option<TextAlign> {
    named(&ALIGNS, name)
}

pub fn valign_name(v: VAlign) -> &'static str {
    name_of(&VALIGNS, v)
}

pub fn valign_named(name: &str) -> Option<VAlign> {
    named(&VALIGNS, name)
}

pub fn face_name(v: Face) -> &'static str {
    match v {
        Face::Named(key) => key,
        _ => name_of(&FACES, v),
    }
}

pub fn face_named(name: &str) -> Option<Face> {
    named(&FACES, name).or_else(|| crate::fonts::from_key(name))
}

/// An attached end as a value, or `None` for a damaged one.
pub fn bind_sound(b: &Bind) -> bool {
    b.id < MOST && [b.fx, b.fy].iter().all(|v| v.is_finite() && v.abs() <= 1.0)
}

/// Whether the numbers of an element from a file or the database can be drawn.
pub fn sound(e: &Element) -> bool {
    let near = [e.from.x, e.from.y, e.to.x, e.to.y].iter().all(|v| v.is_finite() && v.abs() <= FAR);
    let bends = e.mid.len() <= MOST_BENDS && e.mid.iter().all(|p| [p.x, p.y].iter().all(|v| v.is_finite() && v.abs() <= FAR));
    let pins = e.pins.len() <= MOST_PINS && e.pins.iter().flatten().all(|p| [p.x, p.y].iter().all(|v| v.is_finite() && v.abs() <= FAR));
    let text = e.text.len() <= MOST_TEXT && (TEXT_SIZES.0..=TEXT_SIZES.1).contains(&e.style.size) && (crate::note::DATE_SIZES.0..=crate::note::DATE_SIZES.1).contains(&e.style.date_size);
    let framed = e.picture.is_some() == (e.shape == Shape::Image);
    let papered = e.note.map_or(true, |n| n.base > 0.0 && n.base <= FAR);
    // a path may have no outline width: it is then filled only
    let width = e.style.width > 0.0 || (e.shape == Shape::Path && e.style.width == 0.0);
    let curves = e.outline.is_some() == (e.shape == Shape::Path);
    let cut = e.crop.map_or(true, |[l, t, r, b]| e.picture.is_some() && [l, t, r, b].iter().all(|v| (0.0..=1.0).contains(v)) && r - l > 1e-6 && b - t > 1e-6);
    let wrapped = e.wrap.map_or(true, |w| e.shape == Shape::Text && w > 0.0 && w <= FAR);
    wrapped && e.force.len() <= MOST_BENDS + 2 && cut && curves && papered && framed && near && bends && pins && text && e.bind.iter().flatten().all(bind_sound) && e.id < MOST && e.seed < MOST && e.angle.is_finite() && width && e.style.width <= WIDEST && (1..=100).contains(&e.style.opacity)
}

pub fn write(elements: &[Arc<Element>]) -> String {
    let list: Vec<Value> = elements
        .iter()
        .map(|e| {
            json!({
                "id": e.id,
                "bind": e.bind.map(|b| b.map(|b| if b.inside { json!([b.id, b.fx, b.fy, if b.fixed { 2 } else { 1 }]) } else { json!([b.id, b.fx, b.fy]) })),
                "type": shape_name(e.shape),
                "x0": e.from.x, "y0": e.from.y, "x1": e.to.x, "y1": e.to.y,
                "angle": e.angle,
                "mid": e.mid.iter().map(|p| [p.x, p.y]).collect::<Vec<_>>(),
                "pins": e.pins.iter().map(|[a, b]| [a.x, a.y, b.x, b.y]).collect::<Vec<_>>(),
                "curved": e.style.line == LineShape::Curved,
                "elbow": e.style.line == LineShape::Elbow,
                "stroke": e.style.stroke,
                "ink": e.style.ink,
                "fillColor": e.style.fill_color,
                "fill": fill_name(e.style.fill),
                "width": e.style.width,
                "look": look_name(e.style.look),
                "round": e.style.round,
                "pressure": e.style.pressure,
                "dash": dash_name(e.style.dash),
                "opacity": e.style.opacity,
                "tail": head_name(e.style.tail),
                "head": head_name(e.style.head),
                "seed": e.seed,
                "text": e.text,
                "face": face_name(e.style.face),
                "align": align_name(e.style.align),
                "valign": valign_name(e.style.valign),
                "size": e.style.size,
                "dateFace": face_name(e.style.date_face),
                "dateSize": e.style.date_size,
                "dateForm": e.style.date_form.code(),
                "picture": e.picture.as_ref().map(|p| p.id),
                "flipX": e.mirror[0], "flipY": e.mirror[1],
                "link": e.link,
                "groups": e.groups,
                "locked": e.locked,
                "note": e.note.map(|n| json!([n.day, n.base])),
                "crop": e.crop,
                "frame": e.frame,
                "outline": e.outline.as_ref().map(|o| o.to_json()),
                "wrap": e.wrap,
                "force": e.force,
            })
        })
        .collect();
    let mut pictures = serde_json::Map::new();
    for p in elements.iter().filter_map(|e| e.picture.as_ref()) {
        pictures.entry(p.id.to_string()).or_insert_with(|| Value::String(base64(&p.bytes)));
    }
    let mut origins = serde_json::Map::new();
    for p in elements.iter().filter_map(|e| e.picture.as_ref()) {
        if let Some(o) = &p.origin {
            origins.insert(p.id.to_string(), json!({ "name": o.name, "modified": o.modified, "created": o.created }));
        }
    }
    json!({ "app": APP, "version": VERSION, "elements": list, "pictures": pictures, "origins": origins }).to_string()
}

const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub(crate) fn base64(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = (0..3).fold(0u32, |n, i| n << 8 | u32::from(chunk.get(i).copied().unwrap_or(0)));
        for i in 0..4 {
            // a chunk of one byte fills two digits, of two bytes three
            out.push(if i <= chunk.len() { char::from(DIGITS[(n >> (18 - 6 * i) & 63) as usize]) } else { '=' });
        }
    }
    out
}

/// `None`: not base64.
pub fn unbase64(text: &str) -> Option<Vec<u8>> {
    let digits = text.trim_end_matches('=').as_bytes();
    if text.len() % 4 != 0 || text.len() - digits.len() > 2 {
        return None;
    }
    let mut out = Vec::with_capacity(digits.len() / 4 * 3 + 2);
    let (mut held, mut bits) = (0u32, 0);
    for &c in digits {
        let value = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        held = (held << 6 | u32::from(value)) & 0xFFFF;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((held >> bits) as u8);
        }
    }
    Some(out)
}

fn element(v: &Value, pictures: &HashMap<u64, Arc<Picture>>) -> Option<Element> {
    let number = |key: &str| v.get(key)?.as_f64();
    let text = |key: &str| v.get(key)?.as_str();
    let color = |key: &str| {
        let list = v.get(key)?.as_array()?;
        let byte = |i: usize| u8::try_from(list.get(i)?.as_u64()?).ok();
        (list.len() == 3).then_some([byte(0)?, byte(1)?, byte(2)?])
    };
    let head = |key: &str, missing: Head| v.get(key).map_or(Some(missing), |h| h.as_str().and_then(head_named));
    let style = Style {
        stroke: color("stroke")?,
        ink: match v.get("ink") {
            None | Some(Value::Null) => None,
            Some(_) => Some(color("ink")?),
        },
        fill_color: color("fillColor")?,
        fill: fill_named(text("fill")?)?,
        width: number("width")?,
        look: look_named(text("look")?)?,
        // missing in an older file; present and wrong is damage
        round: v.get("round").map_or(Some(false), Value::as_bool)?,
        // strokes saved before there was pressure keep their even width
        pressure: v.get("pressure").map_or(Some(false), Value::as_bool)?,
        dash: v.get("dash").map_or(Some(Dash::Solid), |d| d.as_str().and_then(dash_named))?,
        opacity: v.get("opacity").map_or(Some(100), |o| o.as_u64().and_then(|o| u8::try_from(o).ok()))?,
        tail: head("tail", Head::None)?,
        head: head("head", Head::Open)?,
        line: match (v.get("curved").map_or(Some(false), Value::as_bool)?, v.get("elbow").map_or(Some(false), Value::as_bool)?) {
            (_, true) => LineShape::Elbow,
            (true, false) => LineShape::Curved,
            (false, false) => LineShape::Straight,
        },
        face: v.get("face").map_or(Some(Face::Hand), |f| f.as_str().and_then(face_named))?,
        align: v.get("align").map_or(Some(TextAlign::Auto), |f| f.as_str().and_then(align_named))?,
        valign: v.get("valign").map_or(Some(VAlign::Middle), |f| f.as_str().and_then(valign_named))?,
        size: v.get("size").map_or(Some(Style::default().size), Value::as_f64)?,
        date_face: v.get("dateFace").map_or(Some(Face::Sans), |f| f.as_str().and_then(face_named))?,
        date_size: v.get("dateSize").map_or(Some(crate::note::DATE), Value::as_f64)?,
        date_form: v.get("dateForm").map_or(Some(DateForm::Short), |f| f.as_u64().and_then(DateForm::from_code))?,
    };
    let point = |p: &Value| match p.as_array()?.as_slice() {
        [x, y] => Some(Point::new(x.as_f64()?, y.as_f64()?)),
        _ => None,
    };
    let mid = v.get("mid").map_or(Some(Vec::new()), |m| m.as_array()?.iter().map(point).collect())?;
    let pin = |p: &Value| match p.as_array()?.as_slice() {
        [a, b, c, d] => Some([Point::new(a.as_f64()?, b.as_f64()?), Point::new(c.as_f64()?, d.as_f64()?)]),
        _ => None,
    };
    let pins = v.get("pins").map_or(Some(Vec::new()), |m| m.as_array()?.iter().map(pin).collect())?;
    let bound = |b: &Value| match b {
        Value::Null => Some(None),
        _ => match b.as_array()?.as_slice() {
            [id, x, y] => Some(Some(Bind { id: id.as_u64()?, fx: x.as_f64()?, fy: y.as_f64()?, inside: false, fixed: false })),
            [id, x, y, inside] => Some(Some(Bind { id: id.as_u64()?, fx: x.as_f64()?, fy: y.as_f64()?, inside: inside.as_u64()? >= 1, fixed: inside.as_u64()? == 2 })),
            _ => None,
        },
    };
    let bind = match v.get("bind") {
        None => [None; 2],
        Some(list) => match list.as_array()?.as_slice() {
            [start, end] => [bound(start)?, bound(end)?],
            _ => return None,
        },
    };
    let typed = v.get("text").map_or(Some(""), Value::as_str)?.to_string();
    let flag = |key: &str| v.get(key).map_or(Some(false), Value::as_bool);
    let mirror = [flag("flipX")?, flag("flipY")?];
    let link = v.get("link").map_or(Some(""), Value::as_str)?.to_string();
    if link.len() > MOST_TEXT {
        return None;
    }
    let groups: Vec<u64> = v.get("groups").map_or(Some(Vec::new()), |g| g.as_array()?.iter().map(Value::as_u64).collect())?;
    if groups.len() > MOST_GROUPS || groups.iter().any(|&g| g >= MOST) {
        return None;
    }
    let note = match v.get("note") {
        None | Some(Value::Null) => None,
        Some(n) => match n.as_array()?.as_slice() {
            [day, base] => Some(Note { day: u32::try_from(day.as_u64()?).ok()?, base: base.as_f64()? }),
            _ => return None,
        },
    };
    let crop = match v.get("crop") {
        None | Some(Value::Null) => None,
        Some(c) => match c.as_array()?.as_slice() {
            [l, t, r, b] => Some([l.as_f64()?, t.as_f64()?, r.as_f64()?, b.as_f64()?]),
            _ => return None,
        },
    };
    let mut e = Element {
        force: match v.get("force") {
            None | Some(Value::Null) => Vec::new(),
            Some(f) => f.as_array()?.iter().map(|f| f.as_u64().and_then(|f| u8::try_from(f).ok())).collect::<Option<_>>()?,
        },
        wrap: match v.get("wrap") {
            None | Some(Value::Null) => None,
            Some(w) => Some(w.as_f64()?),
        },
        frame: v.get("frame").and_then(Value::as_u64),
        outline: match v.get("outline") {
            None | Some(Value::Null) => None,
            Some(o) => Some(std::sync::Arc::new(crate::vector::Outline::from_json(o)?)),
        },
        crop,
        note,
        groups,
        locked: v.get("locked").and_then(Value::as_bool).unwrap_or(false),
        link,
        mirror,
        mid,
        pins,
        // as in the file: only good for finding what is attached to what
        id: v.get("id").map_or(Some(0), Value::as_u64)?,
        bind,
        shape: shape_named(text("type")?)?,
        from: Point::new(number("x0")?, number("y0")?),
        to: Point::new(number("x1")?, number("y1")?),
        angle: number("angle")?,
        style,
        seed: v.get("seed")?.as_u64()?,
        text: typed,
        picture: match v.get("picture") {
            None | Some(Value::Null) => None,
            Some(id) => Some(pictures.get(&id.as_u64()?)?.clone()),
        },
    };
    if !sound(&e) {
        return None;
    }
    // the box depends on the fonts of this computer
    e.fit();
    Some(e)
}

/// The elements of a file, with the ids they had there, which the caller must replace. All or nothing: one bad element refuses the file,
/// so nothing goes missing without a word.
pub fn read(text: &str) -> Result<Vec<Element>, String> {
    let file: Value = serde_json::from_str(text).map_err(|e| format!("Not a drawing file: {e}"))?;
    if file.get("app").and_then(Value::as_str) != Some(APP) {
        return Err("Not an rsdraw drawing file".into());
    }
    if !file.get("version").and_then(Value::as_u64).is_some_and(|v| (1..=VERSION).contains(&v)) {
        return Err("This file is from another version of rsdraw".into());
    }
    let list = file.get("elements").and_then(Value::as_array).ok_or("The file has no list of shapes")?;
    let mut pictures = HashMap::new();
    for (id, data) in file.get("pictures").and_then(Value::as_object).into_iter().flatten() {
        let picture = data.as_str().and_then(unbase64).ok_or("a picture is not readable".to_string()).and_then(Picture::new);
        let id: u64 = id.parse().map_err(|_| "A picture in the file has no number")?;
        let mut picture = picture.map_err(|e| format!("A picture in the file is damaged: {e}"))?;
        // a name or date that is missing or wrong costs only itself
        if let Some(o) = file.get("origins").and_then(|all| all.get(id.to_string())) {
            let date = |key: &str| o.get(key).and_then(Value::as_u64).unwrap_or(0);
            let name = o.get("name").and_then(Value::as_str).unwrap_or_default().to_owned();
            picture = picture.from_file(Origin { name, modified: date("modified"), created: date("created") });
        }
        pictures.insert(id, Arc::new(picture));
    }
    let mut elements: Vec<Element> = list.iter().enumerate().map(|(i, v)| element(v, &pictures).ok_or_else(|| format!("Shape {} in the file is damaged", i + 1))).collect::<Result<_, _>>()?;
    if file.get("version").and_then(Value::as_u64).is_some_and(|v| v < 23) {
        crate::frames::assume(&mut elements);
    }
    Ok(elements)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_reads_back_as_written() {
        let style = Style { fill: Fill::Hatch, look: Look::Rough, round: true, dash: Dash::Dotted, opacity: 30, line: LineShape::Curved, tail: Head::Dot, head: Head::Crow, ..Style::default() };
        let e = Element { id: 0, shape: Shape::Diamond, from: Point::new(-3.5, 0.1), to: Point::new(100.0, 40.0), mid: vec![Point::new(7.5, -2.0)], angle: 0.7, style, seed: 9, text: String::new(), bind: [None; 2], pins: Vec::new(), picture: None, mirror: [false; 2], link: String::new(), groups: Vec::new(), locked: false, note: None, crop: None, frame: None, outline: None, wrap: None, force: Vec::new() };
        let text = write(&[Arc::new(e.clone())]);
        assert_eq!(read(&text), Ok(vec![e]));
        assert!(read(&text.replace("diamond", "star")).is_err());
        assert!(read(&text.replace("100.0", "1e300")).is_err());
        assert!(read(&text.replace(&format!("\"version\":{VERSION}"), &format!("\"version\":{}", VERSION + 1))).is_err());
        assert!(read(&text.replace("dotted", "wavy")).is_err());
        let old = r#"{"app":"rsdraw","version":1,"elements":[{"type":"line","x0":0,"y0":0,"x1":1,"y1":1,"angle":0,"stroke":[0,0,0],"fillColor":[0,0,0],"fill":"none","width":2,"look":"clean","seed":1}]}"#;
        assert_eq!(read(old).map(|e| (e[0].style.dash, e[0].style.opacity)), Ok((Dash::Solid, 100)));
        assert!(read(&text.replace("crow", "claw")).is_err());
        assert!(read("{}").is_err() && read("nonsense").is_err());
        assert_eq!(read(&write(&[])), Ok(Vec::new()));
    }

    #[test]
    fn attached_ends_come_back() {
        let mut e = Element { id: 4, shape: Shape::Arrow, from: Point::ZERO, to: Point::new(10.0, 0.0), mid: Vec::new(), angle: 0.0, style: Style::default(), seed: 4, text: String::new(), bind: [None; 2], pins: Vec::new(), picture: None, mirror: [false; 2], link: String::new(), groups: Vec::new(), locked: false, note: None, crop: None, frame: None, outline: None, wrap: None, force: Vec::new() };
        e.bind = [None, Some(Bind { id: 2, fx: -1.0, fy: 0.25, inside: true, fixed: true })];
        let text = write(&[Arc::new(e.clone())]);
        assert_eq!(read(&text), Ok(vec![e]));
        assert!(read(&text.replace("-1.0", "-3.0")).is_err());
    }

    #[test]
    fn text_comes_back_with_its_font_and_size() {
        let style = Style { face: Face::Code, size: 52.0, ..Style::default() };
        let mut e = Element { id: 0, shape: Shape::Text, from: Point::new(5.0, 6.0), to: Point::new(5.0, 6.0), mid: Vec::new(), angle: 0.0, style, seed: 3, text: "one\ntwo \"three\"".into(), bind: [None; 2], pins: Vec::new(), picture: None, mirror: [false; 2], link: String::new(), groups: Vec::new(), locked: false, note: None, crop: None, frame: None, outline: None, wrap: None, force: Vec::new() };
        e.fit();
        assert_eq!(read(&write(&[Arc::new(e.clone())])).unwrap(), [e]);
    }

    #[test]
    fn a_picture_travels_in_the_file() {
        for n in 0..10 {
            let bytes: Vec<u8> = (0..n).map(|i| (i * 67 + 250) as u8).collect();
            assert_eq!(unbase64(&base64(&bytes)), Some(bytes));
        }
        assert_eq!(base64(b"hi"), "aGk=");
        assert!(unbase64("a*==").is_none() && unbase64("abc").is_none());
    }

    #[test]
    fn a_picture_element_comes_back_with_its_bytes() {
        let mut bytes = std::io::Cursor::new(Vec::new());
        image::RgbaImage::new(3, 2).write_to(&mut bytes, image::ImageFormat::Png).unwrap();
        let picture = Some(Arc::new(Picture::new(bytes.into_inner()).unwrap()));
        let e = Element { id: 1, shape: Shape::Image, from: Point::ZERO, to: Point::new(3.0, 2.0), mid: Vec::new(), angle: 0.0, style: Style::default(), seed: 1, text: String::new(), bind: [None; 2], pins: Vec::new(), picture, mirror: [false; 2], link: String::new(), groups: Vec::new(), locked: false, note: None, crop: None, frame: None, outline: None, wrap: None, force: Vec::new() };
        // two elements, one stored picture
        let text = write(&[Arc::new(e.clone()), Arc::new(e.clone())]);
        assert_eq!(text.matches("iVBOR").count(), 1);
        assert_eq!(read(&text), Ok(vec![e.clone(), e]));
        assert!(read(&text.replace("\"image\"", "\"rectangle\"")).is_err());
        assert!(read(&text.replace("iVBOR", "AAAAA")).is_err());
    }
}
