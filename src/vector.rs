//! An SVG taken apart into outlines, for `Convert to shapes`. Coordinates run from 0 to 1
//! across the picture, so an outline moves and stretches like the picture did.

// not yet used: the shape that draws these comes next
#![allow(dead_code)]

use resvg::tiny_skia::{PathSegment, Point};
use resvg::usvg::{self, Node, Paint};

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
