//! Pinning a piece of an elbow arrow's route where it is dragged, and releasing it again.
//! No `egui` here, so it can be tested on its own.

use vello_common::kurbo::{Point, Vec2};

use super::{change, Handle, Selection};
use crate::doc::{Document, Element, LineShape, MOST_PINS};
use crate::elbow::flat;

/// A piece shorter than this on screen has no handle: the handles at the ends would cover it.
const SHORTEST: f64 = 24.0;
/// How far a route may lie from a pin and still be on it.
const NEAR: f64 = 2.0;

/// The handles in the middle of the pieces of an elbow arrow's route.
pub(super) fn pieces(line: &Element, zoom: f64) -> Vec<(Handle, Point)> {
    line.points().windows(2).enumerate().filter(|(_, p)| p[0].distance(p[1]) * zoom >= SHORTEST).map(|(i, p)| (Handle::Mid(i), p[0].midpoint(p[1]))).collect()
}

/// Whether the piece `a`-`b` of a route is in line with `pin`, and whether the two overlap.
fn against(a: Point, b: Point, [c, d]: [Point; 2]) -> (bool, bool) {
    let level = flat(a, b);
    if level != flat(c, d) {
        return (false, false);
    }
    // across the piece, and along it
    let split = |p: Point| if level { (p.y, p.x) } else { (p.x, p.y) };
    let ((across, a), (_, b), (held, c), (_, d)) = (split(a), split(b), split(c), split(d));
    let in_line = (across - held).abs() < NEAR;
    (in_line, in_line && a.min(b) - NEAR <= c.max(d) && c.min(d) <= a.max(b) + NEAR)
}

/// Whether piece `i` of the route `points` is the one `pin` holds: they overlap, or the stretch
/// that was pinned was trimmed off the route and this piece runs on in line with it.
fn holds(points: &[Point], i: usize, pin: [Point; 2]) -> bool {
    let (in_line, overlap) = against(points[i], points[i + 1], pin);
    overlap || (in_line && !points.windows(2).any(|p| against(p[0], p[1], pin).1))
}

/// A piece being dragged.
pub(super) struct PinDrag {
    /// The line's pins, with one for the dragged piece at `at`.
    pins: Vec<[Point; 2]>,
    at: usize,
    /// The piece as it was picked up.
    piece: [Point; 2],
}

impl PinDrag {
    /// Take hold of piece `i` of the route. `None`: there is no such piece, or no room for a pin.
    pub(super) fn new(line: &Element, i: usize) -> Option<Self> {
        let points = line.points();
        let piece = [*points.get(i)?, *points.get(i + 1)?];
        let mut pins = line.pins.clone();
        let at = pins.iter().position(|&pin| holds(&points, i, pin)).unwrap_or_else(|| {
            // pins run in route order: after those that lie on an earlier piece
            let before = pins.iter().filter(|&&pin| (0..=i).any(|k| holds(&points, k, pin))).count();
            pins.insert(before, piece);
            before
        });
        (pins.len() <= MOST_PINS).then_some(Self { pins, at, piece })
    }

    /// The pins once the pointer has moved `by`: the piece goes sideways only.
    pub(super) fn moved(&self, by: Vec2) -> Vec<[Point; 2]> {
        let [a, b] = self.piece;
        let across = if flat(a, b) { Vec2::new(0.0, by.y) } else { Vec2::new(by.x, 0.0) };
        let mut pins = self.pins.clone();
        pins[self.at] = [a + across, b + across];
        pins
    }
}

impl Selection {
    /// Release the pin whose handle is under `at`. Returns whether one went.
    pub fn release_pin(&self, drawing: &mut Document, at: Point, zoom: f64) -> bool {
        let Some(Handle::Mid(i)) = self.handle_at(drawing, at, zoom) else { return false };
        let Some(line) = self.single_line(drawing).filter(|e| e.style.line == LineShape::Elbow).cloned() else { return false };
        let points = line.points();
        if i + 1 >= points.len() || !line.pins.iter().any(|&pin| holds(&points, i, pin)) {
            return false;
        }
        change(drawing, &[line], |e| {
            let mut new = e.clone();
            new.pins.retain(|&pin| !holds(&points, i, pin));
            new
        })
    }
}
