//! The points of a line or arrow: moving, removing and straightening.
//! No `egui` here, so it can be tested on its own.

use vello_common::kurbo::{Point, Vec2};

use super::{change, Action, Handle, Selection};
use crate::doc::{Document, Element, LineShape, Shape, MOST_BENDS};
use crate::tools;

impl Selection {
    /// The selected shapes are being dragged along.
    pub fn moving(&self) -> bool {
        self.gesture.as_ref().is_some_and(|g| g.moved && matches!(g.action, super::Action::Move { .. }))
    }

    /// Remove the point under `at` from the single selected line. Returns whether one went.
    pub fn remove_node(&self, drawing: &mut Document, at: Point, zoom: f64) -> bool {
        let Some(Handle::Node(node)) = self.handle_at(drawing, at, zoom) else { return false };
        let Some(line) = self.single_line(drawing).cloned() else { return false };
        let mut points = line.points();
        if line.style.line == LineShape::Elbow || points.len() <= 2 || node >= points.len() {
            return false;
        }
        points.remove(node);
        change(drawing, &[line], |e| with_points(e, &points))
    }

    /// The shapes that the end being dragged is attached to.
    pub fn attaching(&self, drawing: &Document) -> Vec<u64> {
        let Some(g) = self.gesture.as_ref().filter(|g| g.moved) else { return Vec::new() };
        let (Action::Node(node), Some(line)) = (&g.action, g.original.first()) else { return Vec::new() };
        let Some(line) = drawing.elements.iter().find(|e| e.id == line.id) else { return Vec::new() };
        // counted on the line as it was picked up: a route changes its corners while dragged
        let ends = [*node == 0, g.original.first().is_some_and(|was| *node == was.mid.len() + 1)];
        line.bind.iter().zip(ends).filter_map(|(bind, end)| bind.filter(|_| end).map(|b| b.id)).collect()
    }

    /// Whether `straighten` would change anything.
    pub fn has_bends(&self, drawing: &Document) -> bool {
        self.elements(drawing).any(|e| is_bent(e))
    }

    pub fn can_close(&self, drawing: &Document) -> bool {
        self.elements(drawing).any(|e| is_open(e))
    }

    /// Give each open selected line a last stretch back to where it starts (Excalidraw's
    /// `Convert to polygon`). Its ends let go of any shape.
    pub fn close_lines(&self, drawing: &mut Document) -> bool {
        let chosen: Vec<_> = self.elements(drawing).filter(|e| is_open(e)).cloned().collect();
        change(drawing, &chosen, |e| {
            let mut new = e.clone();
            new.mid.push(new.to);
            new.to = new.from;
            new.bind = [None, None];
            new
        })
    }

    /// Back to plain two-point lines: the ends stay, every bend goes.
    pub fn straighten(&self, drawing: &mut Document) -> bool {
        let chosen: Vec<_> = self.elements(drawing).filter(|e| is_bent(e)).cloned().collect();
        change(drawing, &chosen, |e| {
            let mut new = e.clone();
            new.mid.clear();
            new.pins.clear();
            new
        })
    }
}

/// A line with a bend whose ends are apart. An elbow line finds its own way, so it is left.
fn is_open(e: &Element) -> bool {
    e.shape == Shape::Line && e.style.line != LineShape::Elbow && !e.mid.is_empty() && e.mid.len() < MOST_BENDS && !e.loops()
}

/// The points of a freehand stroke are not bends.
fn is_bent(e: &Element) -> bool {
    e.shape.is_line() && if e.style.line == LineShape::Elbow { !e.pins.is_empty() } else { !e.mid.is_empty() }
}

/// `e` with these points, of which there are at least two.
pub(super) fn with_points(e: &Element, points: &[Point]) -> Element {
    let mut new = e.clone();
    if let [from, mid @ .., to] = points {
        (new.from, new.to, new.mid) = (*from, *to, mid.to_vec());
    }
    new
}

/// Point `node` of a line moved by as far as the pointer has, so it does not jump to it.
/// `steps`: keep to 15 degree steps from the point before it (after it, for the first).
pub(super) fn node_moved(e: &Element, node: usize, by: Vec2, steps: bool) -> Element {
    let mut points = e.points();
    if node >= points.len() {
        return e.clone();
    }
    let other = points[if node == 0 { 1 } else { node - 1 }];
    let to = points[node] + by;
    points[node] = if steps { tools::constrained(Shape::Line, other, to) } else { to };
    with_points(e, &points)
}
