//! An SVG taken apart into outlines, for `Convert to shapes`. Coordinates run from 0 to 1
//! across the picture, so an outline moves and stretches like the picture did.

// not yet used: the shape that draws these comes next
#![allow(dead_code)]

use resvg::tiny_skia::{PathSegment, Point};
use resvg::usvg::{self, Node, Paint};
use serde_json::{json, Value};
use vello_common::kurbo::{self, BezPath, Rect};

/// Most path segments taken from one file; past this it is not converted.
const MOST_SEGMENTS: usize = 100_000;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Step {
    Move([f32; 2]),
    Line([f32; 2]),
    Quad([f32; 2], [f32; 2]),
    Cubic([f32; 2], [f32; 2], [f32; 2]),
    Close,
}

/// One painted path.
#[derive(Clone, PartialEq, Debug)]
pub struct Outline {
    pub steps: Vec<Step>,
    /// Red, green, blue, alpha.
    pub fill: Option<[u8; 4]>,
    pub even_odd: bool,
    /// Colour, and width as a part of the picture's width.
    pub stroke: Option<([u8; 4], f32)>,
}

/// The outlines of a file, and whether anything was lost or made simpler on the way.
pub struct Outlines {
    pub paths: Vec<Outline>,
    pub approximate: bool,
}

/// `None`: there is more in the file than one drawing should hold.
pub fn outlines(tree: &usvg::Tree) -> Option<Outlines> {
    let mut out = Outlines { paths: Vec::new(), approximate: false };
    let mut left = MOST_SEGMENTS;
    let size = [tree.size().width(), tree.size().height()];
    walk(tree.root(), size, 1.0, &mut left, &mut out)?;
    Some(out)
}

fn walk(group: &usvg::Group, size: [f32; 2], opacity: f32, left: &mut usize, out: &mut Outlines) -> Option<()> {
    let opacity = opacity * group.opacity().get();
    // cutting and filtering are not carried over
    out.approximate |= group.clip_path().is_some() || group.mask().is_some() || !group.filters().is_empty();
    for node in group.children() {
        match node {
            Node::Group(inner) => walk(inner, size, opacity, left, out)?,
            Node::Text(text) => walk(text.flattened(), size, opacity, left, out)?,
            Node::Image(_) => out.approximate = true,
            Node::Path(path) => {
                if !path.is_visible() {
                    continue;
                }
                let turn = path.abs_transform();
                let Some(data) = path.data().clone().transform(turn) else {
                    out.approximate = true;
                    continue;
                };
                let at = |p: Point| [p.x / size[0], p.y / size[1]];
                let mut steps = Vec::new();
                for segment in data.segments() {
                    *left = left.checked_sub(1)?;
                    steps.push(match segment {
                        PathSegment::MoveTo(p) => Step::Move(at(p)),
                        PathSegment::LineTo(p) => Step::Line(at(p)),
                        PathSegment::QuadTo(a, p) => Step::Quad(at(a), at(p)),
                        PathSegment::CubicTo(a, b, p) => Step::Cubic(at(a), at(b), at(p)),
                        PathSegment::Close => Step::Close,
                    });
                }
                let fill = path.fill().and_then(|f| colour(f.paint(), opacity * f.opacity().get(), &mut out.approximate));
                // the width grows with the path: the mean of the two directions
                let grown = (turn.sx * turn.sy - turn.kx * turn.ky).abs().sqrt();
                let stroke = path.stroke().and_then(|s| {
                    let colour = colour(s.paint(), opacity * s.opacity().get(), &mut out.approximate)?;
                    Some((colour, s.width().get() * grown / size[0]))
                });
                if fill.is_some() || stroke.is_some() {
                    let even_odd = path.fill().is_some_and(|f| f.rule() == usvg::FillRule::EvenOdd);
                    out.paths.push(Outline { steps, fill, even_odd, stroke });
                }
            }
        }
    }
    Some(())
}

/// One flat colour: a gradient gives its first stop, a pattern nothing.
fn colour(paint: &Paint, opacity: f32, approximate: &mut bool) -> Option<[u8; 4]> {
    let (colour, opacity) = match paint {
        Paint::Color(c) => (*c, opacity),
        Paint::LinearGradient(g) => {
            *approximate = true;
            let stop = g.stops().first()?;
            (stop.color(), opacity * stop.opacity().get())
        }
        Paint::RadialGradient(g) => {
            *approximate = true;
            let stop = g.stops().first()?;
            (stop.color(), opacity * stop.opacity().get())
        }
        Paint::Pattern(_) => {
            *approximate = true;
            return None;
        }
    };
    Some([colour.red, colour.green, colour.blue, (opacity.clamp(0.0, 1.0) * 255.0).round() as u8])
}

impl Outline {
    /// The curves in a box, mirrored left to right and top to bottom as asked. The turn of
    /// the box is the caller's.
    pub fn in_box(&self, area: Rect, mirror: [bool; 2]) -> BezPath {
        let at = |[x, y]: [f32; 2]| {
            let (x, y) = (f64::from(x), f64::from(y));
            let x = if mirror[0] { 1.0 - x } else { x };
            let y = if mirror[1] { 1.0 - y } else { y };
            kurbo::Point::new(area.x0 + x * area.width(), area.y0 + y * area.height())
        };
        let mut path = BezPath::new();
        // a path has to start with a move; one that does not is dropped up to its first move
        for step in self.steps.iter().skip_while(|s| !matches!(s, Step::Move(_))) {
            match *step {
                Step::Move(p) => path.move_to(at(p)),
                Step::Line(p) => path.line_to(at(p)),
                Step::Quad(a, p) => path.quad_to(at(a), at(p)),
                Step::Cubic(a, b, p) => path.curve_to(at(a), at(b), at(p)),
                Step::Close => path.close_path(),
            }
        }
        path
    }

    /// As kept in the database and in saved files. The steps are one flat list: a letter,
    /// then its numbers.
    pub fn to_json(&self) -> Value {
        let mut steps = Vec::new();
        for step in &self.steps {
            let (letter, points): (&str, &[[f32; 2]]) = match step {
                Step::Move(p) => ("M", std::slice::from_ref(p)),
                Step::Line(p) => ("L", std::slice::from_ref(p)),
                Step::Quad(a, p) => ("Q", &[*a, *p]),
                Step::Cubic(a, b, p) => ("C", &[*a, *b, *p]),
                Step::Close => ("Z", &[]),
            };
            steps.push(json!(letter));
            steps.extend(points.iter().flatten().map(|v| json!(v)));
        }
        json!({ "d": steps, "fill": self.fill, "evenOdd": self.even_odd, "stroke": self.stroke })
    }

    /// `None` for anything that is not an outline: the file may come from anywhere.
    pub fn from_json(value: &Value) -> Option<Self> {
        let mut list = value.get("d")?.as_array()?.iter();
        let mut steps = Vec::new();
        while let Some(letter) = list.next() {
            if steps.len() == MOST_SEGMENTS {
                return None;
            }
            let mut point = || Some([number(list.next()?)?, number(list.next()?)?]);
            steps.push(match letter.as_str()? {
                "M" => Step::Move(point()?),
                "L" => Step::Line(point()?),
                "Q" => Step::Quad(point()?, point()?),
                "C" => Step::Cubic(point()?, point()?, point()?),
                "Z" => Step::Close,
                _ => return None,
            });
        }
        let fill = match value.get("fill")? {
            Value::Null => None,
            v => Some(rgba(v)?),
        };
        let stroke = match value.get("stroke")? {
            Value::Null => None,
            v => Some((rgba(v.get(0)?)?, number(v.get(1)?).filter(|w| *w >= 0.0)?)),
        };
        Some(Self { steps, fill, even_odd: value.get("evenOdd")?.as_bool()?, stroke })
    }
}

/// A number that stays finite as `f32`.
fn number(value: &Value) -> Option<f32> {
    Some(value.as_f64()? as f32).filter(|v| v.is_finite())
}

fn rgba(value: &Value) -> Option<[u8; 4]> {
    let list = value.as_array().filter(|l| l.len() == 4)?;
    let mut out = [0; 4];
    for (slot, v) in out.iter_mut().zip(list) {
        *slot = u8::try_from(v.as_u64()?).ok()?;
    }
    Some(out)
}
