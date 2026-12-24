//! Flowcharts by keyboard: a new box linked to the selected one, and walking the links.
//! No `egui` here, so it can be tested on its own.

use std::sync::Arc;

use vello_common::kurbo::{Rect, Vec2};

use crate::doc::{Bind, Document, Element, Head, LineShape};
use crate::links;

/// Room between a box and the one added next to it.
const GAP: f64 = 100.0;
/// Places tried to the sides before the new box is put on top of another.
const TRIES: u32 = 200;

/// The middle of the side of a box that faces `way`, as a bound end.
fn side(id: u64, way: Vec2) -> Option<Bind> {
    Some(Bind { id, fx: way.x, fy: way.y, inside: false, fixed: false })
}

/// Add a box like box `id` next to it in the direction `way` (one step along an axis), with an
/// elbow arrow from the one to the other. Gives the new box's id.
pub fn grow(drawing: &mut Document, id: u64, way: Vec2, next: &mut u64) -> Option<u64> {
    let source = drawing.elements.iter().find(|e| e.id == id && e.shape.is_box() && !e.locked)?.clone();
    let size = source.rect().size();
    let along = Vec2::new(way.x * (size.width + GAP), way.y * (size.height + GAP));
    let across = Vec2::new(way.y.abs() * (size.width + GAP), way.x.abs() * (size.height + GAP));
    // lines may run under a box; everything else is in the way
    let taken: Vec<Rect> = drawing.elements.iter().filter(|e| !e.shape.is_line()).map(|e| e.rect()).collect();
    let free = |by: &Vec2| {
        let at = source.rect() + *by;
        !taken.iter().any(|r| r.x0 < at.x1 && at.x0 < r.x1 && r.y0 < at.y1 && at.y0 < r.y1)
    };
    // straight ahead, then one to each side, two to each side, and so on
    let by = (0..TRIES)
        .map(|n| {
            let step = f64::from(n.div_ceil(2)) * if n % 2 == 0 { -1.0 } else { 1.0 };
            along + across * step
        })
        .find(free)
        .unwrap_or(along);

    let (new_box, new_line) = (*next, *next + 1);
    *next += 2;
    let mut added = Element::clone(&source);
    (added.id, added.seed) = (new_box, new_box);
    added.text = String::new();
    added.link = String::new();
    added.groups = Vec::new();
    added.map_points(|p| p + by);

    let mut line = Element::clone(&added);
    (line.id, line.seed) = (new_line, new_line);
    line.shape = crate::doc::Shape::Arrow;
    (line.from, line.to) = (source.rect().center(), added.rect().center());
    line.angle = 0.0;
    (line.style.line, line.style.tail, line.style.head) = (LineShape::Elbow, Head::None, Head::Open);
    line.bind = [side(source.id, way), side(new_box, -way)];

    drawing.add(added);
    drawing.add(line);
    links::update(Arc::make_mut(&mut drawing.elements).as_mut_slice());
    Some(new_box)
}

/// The nearest shape linked to shape `id` by a line or arrow that lies in the direction `way`.
pub fn walk(drawing: &Document, id: u64, way: Vec2) -> Option<u64> {
    let find = |id: u64| drawing.elements.iter().find(|e| e.id == id && !e.locked);
    let from = find(id)?.rect().center();
    drawing
        .elements
        .iter()
        .filter_map(|e| match e.bind {
            [Some(a), Some(b)] if a.id == id => find(b.id),
            [Some(a), Some(b)] if b.id == id => find(a.id),
            _ => None,
        })
        .filter_map(|other| {
            let gone = other.rect().center() - from;
            let (ahead, aside) = (gone.dot(way), gone.cross(way).abs());
            (ahead > 0.0 && ahead >= aside).then(|| (other.id, gone.hypot2()))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(id, _)| id)
}
