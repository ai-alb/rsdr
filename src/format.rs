//! The `.rsdraw` file (JSON) for import and export, and the names elements are stored under.
//! No `egui` here, so it can be tested on its own.

use std::sync::Arc;

use serde_json::{json, Value};
use vello_common::kurbo::Point;

use crate::doc::{Bind, Dash, Element, Face, Fill, Head, LineShape, Look, Shape, Style, MOST_BENDS, MOST_PINS, TEXT_SIZES};

const APP: &str = "rsdraw";
/// Version 1 had no corners, dashes or opacity; version 2 no arrowhead kinds;
/// version 3 no text; version 4 no ids or attached ends;
/// version 6 no elbow arrows; version 7 no pinned pieces.
const VERSION: u64 = 8;
/// The longest text of one element, in bytes.
pub const MOST_TEXT: usize = 100_000;
/// Coordinates further out than this are a damaged file.
const FAR: f64 = 1e9;
const WIDEST: f64 = 1000.0;
/// Ids and seeds count up from the largest one read, so none may be near the end of the range.
const MOST: u64 = 1 << 53;

const SHAPES: [(Shape, &str); 7] =
    [(Shape::Rectangle, "rectangle"), (Shape::Diamond, "diamond"), (Shape::Ellipse, "ellipse"), (Shape::Line, "line"), (Shape::Arrow, "arrow"), (Shape::Pen, "pen"), (Shape::Text, "text")];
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

pub fn face_name(v: Face) -> &'static str {
    name_of(&FACES, v)
}

pub fn face_named(name: &str) -> Option<Face> {
    named(&FACES, name)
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
    let text = e.text.len() <= MOST_TEXT && (TEXT_SIZES.0..=TEXT_SIZES.1).contains(&e.style.size);
    near && bends && pins && text && e.bind.iter().flatten().all(bind_sound) && e.id < MOST && e.seed < MOST && e.angle.is_finite() && e.style.width > 0.0 && e.style.width <= WIDEST && (1..=100).contains(&e.style.opacity)
}

pub fn write(elements: &[Arc<Element>]) -> String {
    let list: Vec<Value> = elements
        .iter()
        .map(|e| {
            json!({
                "id": e.id,
                "bind": e.bind.map(|b| b.map(|b| if b.inside { json!([b.id, b.fx, b.fy, 1]) } else { json!([b.id, b.fx, b.fy]) })),
                "type": shape_name(e.shape),
                "x0": e.from.x, "y0": e.from.y, "x1": e.to.x, "y1": e.to.y,
                "angle": e.angle,
                "mid": e.mid.iter().map(|p| [p.x, p.y]).collect::<Vec<_>>(),
                "pins": e.pins.iter().map(|[a, b]| [a.x, a.y, b.x, b.y]).collect::<Vec<_>>(),
                "curved": e.style.line == LineShape::Curved,
                "elbow": e.style.line == LineShape::Elbow,
                "stroke": e.style.stroke,
                "fillColor": e.style.fill_color,
                "fill": fill_name(e.style.fill),
                "width": e.style.width,
                "look": look_name(e.style.look),
                "round": e.style.round,
                "dash": dash_name(e.style.dash),
                "opacity": e.style.opacity,
                "tail": head_name(e.style.tail),
                "head": head_name(e.style.head),
                "seed": e.seed,
                "text": e.text,
                "face": face_name(e.style.face),
                "size": e.style.size,
            })
        })
        .collect();
    json!({ "app": APP, "version": VERSION, "elements": list }).to_string()
}

fn element(v: &Value) -> Option<Element> {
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
        fill_color: color("fillColor")?,
        fill: fill_named(text("fill")?)?,
        width: number("width")?,
        look: look_named(text("look")?)?,
        // missing in an older file; present and wrong is damage
        round: v.get("round").map_or(Some(false), Value::as_bool)?,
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
        size: v.get("size").map_or(Some(Style::default().size), Value::as_f64)?,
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
            [id, x, y] => Some(Some(Bind { id: id.as_u64()?, fx: x.as_f64()?, fy: y.as_f64()?, inside: false })),
            [id, x, y, inside] => Some(Some(Bind { id: id.as_u64()?, fx: x.as_f64()?, fy: y.as_f64()?, inside: inside.as_u64()? == 1 })),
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
    let mut e = Element {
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
    list.iter().enumerate().map(|(i, v)| element(v).ok_or_else(|| format!("Shape {} in the file is damaged", i + 1))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_reads_back_as_written() {
        let style = Style { fill: Fill::Hatch, look: Look::Rough, round: true, dash: Dash::Dotted, opacity: 30, line: LineShape::Curved, tail: Head::Dot, head: Head::Crow, ..Style::default() };
        let e = Element { id: 0, shape: Shape::Diamond, from: Point::new(-3.5, 0.1), to: Point::new(100.0, 40.0), mid: vec![Point::new(7.5, -2.0)], angle: 0.7, style, seed: 9, text: String::new(), bind: [None; 2], pins: Vec::new() };
        let text = write(&[Arc::new(e.clone())]);
        assert_eq!(read(&text), Ok(vec![e]));
        assert!(read(&text.replace("diamond", "star")).is_err());
        assert!(read(&text.replace("100.0", "1e300")).is_err());
        assert!(read(&text.replace("\"version\":7", "\"version\":8")).is_err());
        assert!(read(&text.replace("dotted", "wavy")).is_err());
        let old = r#"{"app":"rsdraw","version":1,"elements":[{"type":"line","x0":0,"y0":0,"x1":1,"y1":1,"angle":0,"stroke":[0,0,0],"fillColor":[0,0,0],"fill":"none","width":2,"look":"clean","seed":1}]}"#;
        assert_eq!(read(old).map(|e| (e[0].style.dash, e[0].style.opacity)), Ok((Dash::Solid, 100)));
        assert!(read(&text.replace("crow", "claw")).is_err());
        assert!(read("{}").is_err() && read("nonsense").is_err());
        assert_eq!(read(&write(&[])), Ok(Vec::new()));
    }

    #[test]
    fn attached_ends_come_back() {
        let mut e = Element { id: 4, shape: Shape::Arrow, from: Point::ZERO, to: Point::new(10.0, 0.0), mid: Vec::new(), angle: 0.0, style: Style::default(), seed: 4, text: String::new(), bind: [None; 2], pins: Vec::new() };
        e.bind = [None, Some(Bind { id: 2, fx: -1.0, fy: 0.25, inside: true })];
        let text = write(&[Arc::new(e.clone())]);
        assert_eq!(read(&text), Ok(vec![e]));
        assert!(read(&text.replace("-1.0", "-3.0")).is_err());
    }

    #[test]
    fn text_comes_back_with_its_font_and_size() {
        let style = Style { face: Face::Code, size: 52.0, ..Style::default() };
        let mut e = Element { id: 0, shape: Shape::Text, from: Point::new(5.0, 6.0), to: Point::new(5.0, 6.0), mid: Vec::new(), angle: 0.0, style, seed: 3, text: "one\ntwo \"three\"".into(), bind: [None; 2], pins: Vec::new() };
        e.fit();
        assert_eq!(read(&write(&[Arc::new(e.clone())])).unwrap(), [e]);
    }
}
