//! Excalidraw drawings (`.excalidraw` files and what Excalidraw puts on the clipboard) turned
//! into our elements. Only in: nothing is ever written in their format.
//! Field names and meanings follow `packages/element/src/types.ts` of Excalidraw.
//! No `egui` here.

use std::collections::HashMap;
use std::sync::Arc;

use serde_json::Value;
use vello_common::kurbo::{Affine, Point, Rect, Size, Vec2};

use crate::format::FAR;
use crate::doc::{Bind, Dash, Element, Face, Fill, Head, LineShape, Look, Shape, Style, TextAlign, VAlign, MOST_BENDS, MOST_GROUPS, MOST_PINS, TEXT_SIZES};
use crate::format;
use crate::links;
use crate::picture::Picture;
use crate::shapes::Rgb;

/// Width of an outline Excalidraw does not show at all ("transparent").
const UNSEEN: f64 = 0.01;
/// Their freehand `strokeWidth` to our pen width: with pressure from speed, with a real pen
/// (drawn even here), and even.
const PEN: (f64, f64, f64) = (3.0, 4.25, 1.4);

/// What a drawing holds, and what of it could not be taken.
pub struct Scene {
    pub elements: Vec<Element>,
    /// Shapes of kinds there are none of here, or damaged ones.
    pub left_out: usize,
}

/// Whether the text is meant as an Excalidraw drawing.
pub fn is_scene(text: &str) -> bool {
    let text = text.trim_start_matches('\u{feff}').trim_start();
    // our own files may hold the word as a text or a link
    let ours = text.contains("\"app\":\"rsdraw\"");
    text.starts_with('{') && !ours && text.contains("\"elements\"") && (text.contains("\"excalidraw/clipboard\"") || text.contains("\"excalidraw\""))
}

fn number(v: &Value, key: &str) -> Option<f64> {
    v.get(key)?.as_f64().filter(|n| n.is_finite())
}

fn string<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or_default()
}

/// `#rgb`, `#rrggbb` or `#rrggbbaa`; `None`: transparent, or not a colour.
fn colour(text: &str) -> Option<Rgb> {
    let hex = text.strip_prefix('#')?;
    if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let pair = |at: usize| u8::from_str_radix(&hex[at..at + 2], 16).ok();
    let one = |at: usize| u8::from_str_radix(&hex[at..at + 1], 16).ok().map(|v| v * 17);
    match hex.len() {
        3 => Some([one(0)?, one(1)?, one(2)?]),
        6 => Some([pair(0)?, pair(2)?, pair(4)?]),
        8 if pair(6)? > 0 => Some([pair(0)?, pair(2)?, pair(4)?]),
        _ => None,
    }
}

fn head(name: &str) -> Head {
    match name {
        "arrow" => Head::Open,
        "bar" | "cardinality_one" | "crowfoot_one" => Head::Bar,
        "cardinality_exactly_one" => Head::Double,
        "dot" | "circle" => Head::Dot,
        "circle_outline" | "cardinality_zero_or_one" => Head::HollowDot,
        "triangle" => Head::Triangle,
        "triangle_outline" => Head::HollowTriangle,
        "diamond" => Head::Diamond,
        "diamond_outline" => Head::HollowDiamond,
        "cardinality_many" | "cardinality_one_or_many" | "cardinality_zero_or_many" | "crowfoot_many" | "crowfoot_one_or_many" => Head::Crow,
        _ => Head::None,
    }
}

/// Their font families by number; a name of their own comes in as sans.
fn face(v: Option<&Value>) -> Face {
    match v.and_then(Value::as_u64) {
        Some(1 | 5 | 8) => Face::Hand,
        Some(3) => Face::Code,
        None if v.is_none() => Face::Hand,
        _ => Face::Sans,
    }
}

fn blank(shape: Shape, from: Point, to: Point, style: Style) -> Element {
    Element {
        id: 0,
        shape,
        from,
        to,
        mid: Vec::new(),
        angle: 0.0,
        style,
        seed: 0,
        text: String::new(),
        bind: [None; 2],
        pins: Vec::new(),
        picture: None,
        mirror: [false; 2],
        link: String::new(),
        groups: Vec::new(),
        locked: false,
        note: None,
        crop: None,
        frame: None,
        outline: None,
        wrap: None,
        force: Vec::new(),
    }
}

/// Typed text, without characters we keep no place for.
fn typed(v: &Value) -> String {
    // `originalText` is the text before Excalidraw wrapped it to fit
    let key = if v.get("containerId").is_some_and(Value::is_string) { "originalText" } else { "text" };
    let text = v.get(key).and_then(Value::as_str).unwrap_or_else(|| string(v, "text"));
    let mut text: String = text.replace("\r\n", "\n").replace('\t', "    ").chars().filter(|&c| c == '\n' || !c.is_control()).collect();
    let mut end = text.len().min(format::MOST_TEXT);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text.truncate(end);
    text
}

/// A stroke's `pressures`, if there is one for each of its `count` points; a dot gets two, as
/// ours has two ends.
fn forces(v: &Value, count: usize) -> Option<Vec<u8>> {
    let list = v.get("pressures")?.as_array().filter(|a| a.len() == count)?;
    let mut all: Vec<u8> = list.iter().map(|f| f.as_f64().map(|f| (f.clamp(0.0, 1.0) * 255.0).round() as u8)).collect::<Option<_>>()?;
    if all.len() == 1 {
        all.push(all[0]);
    }
    Some(all)
}

/// The font settings of a text element of theirs.
fn lettering(v: &Value, style: &mut Style) {
    style.face = face(v.get("fontFamily"));
    style.size = number(v, "fontSize").unwrap_or(20.0).clamp(TEXT_SIZES.0, TEXT_SIZES.1);
    style.align = match string(v, "textAlign") {
        "center" => TextAlign::Centre,
        "right" => TextAlign::Right,
        _ => TextAlign::Left,
    };
    style.valign = match string(v, "verticalAlign") {
        "top" => VAlign::Top,
        "bottom" => VAlign::Bottom,
        _ => VAlign::Middle,
    };
}

/// The settings all their elements share. `None` for the colour of the outline: transparent.
fn style_of(v: &Value) -> (Style, Option<Rgb>, Option<Rgb>) {
    let stroke = colour(string(v, "strokeColor"));
    let background = colour(string(v, "backgroundColor"));
    let mut style = Style::default();
    style.stroke = stroke.unwrap_or(style.stroke);
    style.fill_color = background.unwrap_or(style.fill_color);
    style.fill = match (background, string(v, "fillStyle")) {
        (None, _) => Fill::None,
        (_, "solid") => Fill::Solid,
        _ => Fill::Hatch,
    };
    style.width = number(v, "strokeWidth").unwrap_or(2.0).clamp(UNSEEN, 100.0);
    style.look = match number(v, "roughness").unwrap_or(1.0) {
        r if r < 0.5 => Look::Clean,
        r if r < 1.5 => Look::Sketch,
        _ => Look::Rough,
    };
    style.dash = match string(v, "strokeStyle") {
        "dashed" => Dash::Dashed,
        "dotted" => Dash::Dotted,
        _ => Dash::Solid,
    };
    style.round = v.get("roundness").is_some_and(Value::is_object);
    style.opacity = number(v, "opacity").unwrap_or(100.0).clamp(1.0, 100.0).round() as u8;
    style.pressure = false;
    style.head = Head::None;
    style.tail = Head::None;
    (style, stroke, background)
}

/// A point given as `[x, y]`, from the element's own origin.
fn local(v: &Value, origin: Point) -> Option<Point> {
    let [x, y] = v.as_array()?.as_slice() else { return None };
    Some(origin + Vec2::new(x.as_f64()?, y.as_f64()?))
}

/// The points of a line or stroke, in drawing coordinates.
fn points(v: &Value, origin: Point) -> Option<Vec<Point>> {
    let list = v.get("points")?.as_array()?;
    if list.len() > MOST_BENDS {
        return None;
    }
    list.iter().map(|p| local(p, origin)).collect()
}

/// Where an arrow end is attached. Their `fixedPoint` is a share of the width and height from
/// the top left; files of before that only say which element.
fn bind(v: Option<&Value>, ids: &HashMap<&str, u64>) -> Option<Bind> {
    let v = v?;
    let id = *ids.get(v.get("elementId")?.as_str()?)?;
    let part = |i: usize| v.get("fixedPoint").and_then(|p| p.get(i)).and_then(Value::as_f64).filter(|n| n.is_finite()).unwrap_or(0.5);
    let off = |i: usize| (part(i) * 2.0 - 1.0).clamp(-1.0, 1.0);
    Some(Bind { id, fx: off(0), fy: off(1), inside: string(v, "mode") == "inside", fixed: false })
}

/// The bytes of a `data:` address in base64.
fn data_bytes(url: &str) -> Option<Vec<u8>> {
    let (kind, data) = url.strip_prefix("data:")?.split_once(',')?;
    if !kind.ends_with(";base64") {
        return None;
    }
    format::unbase64(data)
}

struct Reading<'a> {
    /// Their ids to ours.
    ids: HashMap<&'a str, u64>,
    /// Their group ids to ours.
    groups: HashMap<&'a str, u64>,
    /// The text bound to a shape or line, by that element's id.
    labels: HashMap<&'a str, &'a Value>,
    files: Option<&'a Value>,
    pictures: HashMap<&'a str, Arc<Picture>>,
}

impl<'a> Reading<'a> {
    fn picture(&mut self, v: &'a Value) -> Option<Arc<Picture>> {
        let file = v.get("fileId")?.as_str()?;
        if let Some(picture) = self.pictures.get(file) {
            return Some(picture.clone());
        }
        let url = self.files?.get(file)?.get("dataURL")?.as_str()?;
        let picture = Arc::new(Picture::new(data_bytes(url)?).ok()?);
        self.pictures.insert(file, picture.clone());
        Some(picture)
    }

    /// One element of theirs; `None`: a kind we do not have, or damaged.
    fn element(&mut self, v: &'a Value) -> Option<Element> {
        let origin = Point::new(number(v, "x")?, number(v, "y")?);
        let size = Size::new(number(v, "width").unwrap_or(0.0), number(v, "height").unwrap_or(0.0));
        let angle = number(v, "angle").unwrap_or(0.0);
        let (mut style, stroke, background) = style_of(v);
        let frame = Rect::from_origin_size(origin, size);
        let kind = string(v, "type");
        let mut e = match kind {
            "rectangle" | "stickynote" | "diamond" | "ellipse" => {
                let shape = match kind {
                    "diamond" => Shape::Diamond,
                    "ellipse" => Shape::Ellipse,
                    _ => Shape::Rectangle,
                };
                let mut e = blank(shape, origin, origin + size.to_vec2(), style);
                e.angle = angle;
                if kind == "stickynote" {
                    let number = |key: &str| v.get(key).and_then(Value::as_f64);
                    let base = number("baseHeight").filter(|h| *h > 0.0 && *h <= size.height).unwrap_or(size.height).max(1.0);
                    e.note = Some(crate::note::Note { day: crate::note::day_of(number("created").unwrap_or(-1.0)), base });
                }
                e
            }
            "frame" => {
                let mut e = blank(Shape::Frame, origin, origin + size.to_vec2(), crate::tools::frame_style(style));
                e.text = string(v, "name").to_string();
                e
            }
            "line" | "arrow" => {
                let mut all = points(v, origin)?;
                if all.len() < 2 {
                    return None;
                }
                // their turn is a setting; a line of ours turns its points
                let middle = all.iter().fold(Rect::from_points(all[0], all[0]), |r, &p| r.union_pt(p)).center();
                let turn = Affine::rotate_about(angle, middle);
                all.iter_mut().for_each(|p| *p = turn * *p);
                let elbow = v.get("elbowed").and_then(Value::as_bool) == Some(true);
                style.line = match () {
                    () if elbow => LineShape::Elbow,
                    () if style.round && all.len() > 2 => LineShape::Curved,
                    () => LineShape::Straight,
                };
                style.round = false;
                let shape = if kind == "arrow" { Shape::Arrow } else { Shape::Line };
                if shape == Shape::Arrow {
                    style.tail = head(string(v, "startArrowhead"));
                    style.head = head(string(v, "endArrowhead"));
                }
                let mut e = blank(shape, all[0], all[all.len() - 1], style);
                e.mid = all[1..all.len() - 1].to_vec();
                e.bind = [bind(v.get("startBinding"), &self.ids), bind(v.get("endBinding"), &self.ids)];
                if elbow {
                    let pins = v.get("fixedSegments").and_then(Value::as_array);
                    e.pins = pins
                        .into_iter()
                        .flatten()
                        .take(MOST_PINS)
                        .filter_map(|s| Some([local(s.get("start")?, origin)?, local(s.get("end")?, origin)?]))
                        .collect();
                }
                e
            }
            "freedraw" => {
                let all = points(v, origin)?;
                let (&first, &last) = (all.first()?, all.last()?);
                let even = v.get("strokeOptions").is_some_and(|o| string(o, "variability") == "constant");
                let from_speed = v.get("simulatePressure").and_then(Value::as_bool) != Some(false);
                let (factor, pressure) = match () {
                    () if even => (PEN.2, false),
                    () if from_speed => (PEN.0, true),
                    // a real pen's own forces
                    () if forces(v, all.len()).is_some() => (PEN.0, true),
                    () => (PEN.1, false),
                };
                style.width = (style.width * factor).clamp(UNSEEN, 400.0);
                style.pressure = pressure;
                style.dash = Dash::Solid;
                let mut e = blank(Shape::Pen, first, last, style);
                if all.len() > 2 {
                    e.mid = all[1..all.len() - 1].to_vec();
                }
                if !even && !from_speed {
                    e.force = forces(v, all.len()).unwrap_or_default();
                }
                e.angle = angle;
                e
            }
            "text" => {
                lettering(v, &mut style);
                style.fill = Fill::None;
                let mut e = blank(Shape::Text, origin, origin, style);
                e.text = typed(v);
                if e.text.trim().is_empty() {
                    return None;
                }
                // theirs wraps to a set width when it does not size itself
                if v.get("autoResize").and_then(Value::as_bool) == Some(false) {
                    e.wrap = number(v, "width").filter(|w| *w > 0.0 && *w <= FAR);
                }
                e.fit();
                // our letters are not quite as wide as theirs: keep the middle
                let shift = frame.center() - e.rect().center();
                (e.from, e.to) = (e.from + shift, e.to + shift);
                e.angle = angle;
                e
            }
            "image" => {
                let picture = self.picture(v)?;
                let scale = |i: usize| v.get("scale").and_then(|s| s.get(i)).and_then(Value::as_f64).unwrap_or(1.0);
                let mirror = [scale(0) < 0.0, scale(1) < 0.0];
                // their crop is in the picture's own pixels, as ours is in shares of it
                let crop = v.get("crop").filter(|c| c.is_object()).and_then(|c| {
                    let of = |key: &str| number(c, key);
                    let (x, y, w, h, full_w, full_h) = (of("x")?, of("y")?, of("width")?, of("height")?, of("naturalWidth")?, of("naturalHeight")?);
                    let part = [x / full_w, y / full_h, (x + w) / full_w, (y + h) / full_h].map(|p: f64| p.clamp(0.0, 1.0));
                    (part[2] - part[0] > 1e-6 && part[3] - part[1] > 1e-6).then_some(part)
                });
                let mut only = Style::default();
                only.opacity = style.opacity;
                let mut e = blank(Shape::Image, frame.origin(), Point::new(frame.x1, frame.y1), only);
                e.angle = angle;
                e.mirror = mirror;
                e.crop = crop;
                e.picture = Some(picture);
                e
            }
            _ => return None,
        };
        let label = self.labels.get(string(v, "id")).copied();
        if let Some(label) = label {
            lettering(label, &mut e.style);
            e.style.ink = colour(string(label, "strokeColor"));
            e.text = typed(label);
        }
        // no transparent outline here: make it too thin to see, or give it the fill's colour
        if stroke.is_none() && !matches!(e.shape, Shape::Text | Shape::Image) {
            match background {
                Some(fill) if !(e.shape.is_box() || e.loops()) || e.style.fill == Fill::Hatch => e.style.stroke = fill,
                _ => {
                    e.style.width = UNSEEN;
                    e.style.dash = Dash::Solid;
                }
            }
        }
        let groups = v.get("groupIds").and_then(Value::as_array);
        for name in groups.into_iter().flatten().filter_map(Value::as_str).take(MOST_GROUPS) {
            let next = self.groups.len() as u64 + 1;
            e.groups.push(*self.groups.entry(name).or_insert(next));
        }
        e.locked = v.get("locked").and_then(Value::as_bool) == Some(true);
        e.frame = self.ids.get(string(v, "frameId")).copied();
        let link = string(v, "link");
        e.link = match link.split_once("?element=").and_then(|(_, id)| self.ids.get(id)) {
            Some(&id) => links::to_shape(id),
            None if link.len() <= format::MOST_TEXT => link.to_owned(),
            None => String::new(),
        };
        e.seed = v.get("seed").and_then(Value::as_u64).map_or(1, |s| s.min(u64::from(u32::MAX)));
        Some(e)
    }
}

/// Read a drawing. Shapes that cannot be taken are counted, not fatal: a file of theirs may
/// well hold frames or embeds. Ids are 1 and up, to be replaced by the caller.
pub fn read(text: &str) -> Result<Scene, String> {
    let file: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| format!("Not an Excalidraw drawing: {e}"))?;
    if !matches!(string(&file, "type"), "excalidraw" | "excalidraw/clipboard") {
        return Err("Not an Excalidraw drawing".into());
    }
    let list = file.get("elements").and_then(Value::as_array).ok_or("The drawing has no list of shapes")?;
    let live: Vec<&Value> = list.iter().filter(|v| v.get("isDeleted").and_then(Value::as_bool) != Some(true)).collect();
    let mut reading = Reading { ids: HashMap::new(), groups: HashMap::new(), labels: HashMap::new(), files: file.get("files"), pictures: HashMap::new() };
    for (n, &v) in live.iter().enumerate() {
        reading.ids.insert(string(v, "id"), n as u64 + 1);
    }
    // what can carry a label
    let carriers: HashMap<&str, ()> = live
        .iter()
        .filter(|v| matches!(string(v, "type"), "rectangle" | "stickynote" | "diamond" | "ellipse" | "arrow" | "line"))
        .map(|v| (string(v, "id"), ()))
        .collect();
    for &v in &live {
        let holder = string(v, "containerId");
        if string(v, "type") == "text" && carriers.contains_key(holder) {
            reading.labels.insert(holder, v);
        }
    }
    let mut elements = Vec::with_capacity(live.len());
    let mut left_out = 0;
    for (n, &v) in live.iter().enumerate() {
        // a label went in with its shape
        if string(v, "type") == "text" && reading.labels.contains_key(string(v, "containerId")) {
            continue;
        }
        match reading.element(v) {
            Some(mut e) => {
                e.id = n as u64 + 1;
                if format::sound(&e) {
                    elements.push(e);
                } else {
                    left_out += 1;
                }
            }
            None => left_out += 1,
        }
    }
    // ends attached to what was left out let go
    let kept: std::collections::HashSet<u64> = elements.iter().map(|e| e.id).collect();
    let frames: std::collections::HashSet<u64> = elements.iter().filter(|e| e.shape == Shape::Frame).map(|e| e.id).collect();
    for e in &mut elements {
        e.bind = e.bind.map(|b| b.filter(|b| kept.contains(&b.id)));
        e.frame = e.frame.filter(|f| frames.contains(f));
    }
    Ok(Scene { elements, left_out })
}
