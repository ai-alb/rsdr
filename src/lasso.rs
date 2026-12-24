//! The lasso: a loop drawn freehand picks the shapes that lie wholly inside it. No `egui` here.

use std::collections::BTreeSet;
use std::sync::Arc;

use vello_common::kurbo::{self, BezPath, PathEl, Point, Shape as _};

use crate::doc::{Element, Shape};
use crate::{geom, links};

/// The loop takes a new point once the pointer is this many screen points from the last.
const SPACING: f64 = 4.0;
/// Most points of a loop.
const MOST: usize = 4000;

pub struct Lasso {
    /// In drawing coordinates.
    pub points: Vec<Point>,
}

impl Lasso {
    pub fn new(at: Point) -> Self {
        Self { points: vec![at] }
    }

    pub fn drag(&mut self, to: Point, zoom: f64) {
        if self.points.len() < MOST && self.points.last().is_none_or(|last| last.distance(to) * zoom >= SPACING) {
            self.points.push(to);
        }
    }

    /// The shapes wholly inside the closed loop. A group counts only as a whole.
    pub fn inside(&self, elements: &[Arc<Element>]) -> BTreeSet<u64> {
        if self.points.len() < 3 {
            return BTreeSet::new();
        }
        let mut area = BezPath::new();
        area.move_to(self.points[0]);
        for &p in &self.points[1..] {
            area.line_to(p);
        }
        area.close_path();
        let bounds = area.bounding_box();
        let edges: Vec<(Point, Point)> = self.points.iter().copied().zip(self.points.iter().copied().cycle().skip(1)).collect();
        let held = |e: &Element| {
            let b = geom::bounds(e);
            if b.x0 < bounds.x0 || b.y0 < bounds.y0 || b.x1 > bounds.x1 || b.y1 > bounds.y1 {
                return false;
            }
            let (points, closed) = outline(e);
            let next = points.iter().skip(1).chain(points.first().filter(|_| closed));
            points.iter().all(|&p| area.winding(p) != 0) && points.iter().zip(next).all(|(&a, &b)| edges.iter().all(|&(c, d)| !cross(a, b, c, d)))
        };
        let outside: BTreeSet<u64> = elements.iter().filter(|e| !e.locked && !held(e)).filter_map(|e| e.groups.last().copied()).collect();
        elements.iter().filter(|e| !e.locked && e.groups.last().is_none_or(|g| !outside.contains(g)) && held(e)).map(|e| e.id).collect()
    }
}

/// The corners of the element as it lies on the drawing, and whether the last joins the first.
fn outline(e: &Element) -> (Vec<Point>, bool) {
    if e.shape.is_box() {
        return (links::outline(e, 0.0), true);
    }
    let turn = e.turn();
    if e.shape == Shape::Pen {
        return (e.points().into_iter().map(|p| turn * p).collect(), false);
    }
    if e.shape.is_line() {
        let mut points = Vec::new();
        kurbo::flatten(e.line_path(), 0.5, |el| match el {
            PathEl::MoveTo(p) | PathEl::LineTo(p) => points.push(turn * p),
            _ => {}
        });
        return (points, false);
    }
    (geom::corners(e.rect()).map(|p| turn * p).to_vec(), true)
}

/// Whether the pieces `a b` and `c d` cross each other.
fn cross(a: Point, b: Point, c: Point, d: Point) -> bool {
    let side = |from: Point, to: Point, p: Point| (to - from).cross(p - from);
    side(a, b, c) * side(a, b, d) < 0.0 && side(c, d, a) * side(c, d, b) < 0.0
}
