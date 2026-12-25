//! Point mode of a single line, arrow or path: choose several of its points, then move, remove
//! or copy them together. What a path's points are: `curve`.
//! No `egui` here, so it can be tested on its own.

use std::collections::BTreeSet;
use std::sync::Arc;

use vello_common::kurbo::{Point, Vec2};

use super::curve;
use super::nodes::with_points;
use super::{change, Selection};
use crate::doc::{Document, Element, LineShape, Shape, MOST_BENDS};

/// How far a copied point lands from the one it was copied from.
const COPY_BY: f64 = 16.0;

/// The shape in point mode, and which of its points are chosen.
pub(super) struct Points {
    pub id: u64,
    pub chosen: BTreeSet<usize>,
}

impl Selection {
    /// The selected line, if it can have its points edited: one line, not an elbow arrow,
    /// whose route is worked out.
    pub fn editable_line<'a>(&'a self, drawing: &'a Document) -> Option<&'a Arc<Element>> {
        self.single_line(drawing).filter(|e| e.style.line != LineShape::Elbow)
    }

    /// The selected line or path, if it can have its points edited.
    pub fn editable<'a>(&'a self, drawing: &'a Document) -> Option<&'a Arc<Element>> {
        let path = || (self.ids.len() == 1).then(|| self.elements(drawing).next()).flatten().filter(|e| curve::nodes(e).is_some());
        self.editable_line(drawing).or_else(path)
    }

    /// The shape in point mode and its chosen points. Gone once something else is selected.
    pub(super) fn point_mode<'a>(&'a self, drawing: &'a Document) -> Option<(&'a Arc<Element>, &'a BTreeSet<usize>)> {
        let points = self.points.as_ref()?;
        let line = self.editable(drawing).filter(|e| e.id == points.id)?;
        Some((line, &points.chosen))
    }

    pub fn editing_points(&self, drawing: &Document) -> bool {
        self.point_mode(drawing).is_some()
    }

    /// Enter point mode, or leave it.
    pub fn edit_points(&mut self, drawing: &Document, on: bool) {
        self.points = self.editable(drawing).filter(|_| on).map(|e| Points { id: e.id, chosen: BTreeSet::new() });
    }

    pub fn point_chosen(&self, drawing: &Document, node: usize) -> bool {
        self.point_mode(drawing).is_some_and(|(_, chosen)| chosen.contains(&node))
    }

    /// Choose just these points, if in point mode.
    pub(super) fn choose_points(&mut self, nodes: impl IntoIterator<Item = usize>) {
        if let Some(points) = &mut self.points {
            points.chosen = nodes.into_iter().collect();
        }
    }

    /// A press that hit no handle, on the element `under` if any: off the line it leaves point
    /// mode, on the line between its points it only drops the choice.
    pub(super) fn press_off_points(&mut self, under: Option<u64>) {
        if under == self.points.as_ref().map(|p| p.id) {
            self.choose_points([]);
        } else {
            self.points = None;
        }
    }

    /// A press on point `node`. Returns the points to drag along with it, none if Shift took
    /// it out of the choice.
    pub(super) fn press_point(&mut self, node: usize, shift: bool) -> Vec<usize> {
        let Some(points) = &mut self.points else { return Vec::new() };
        if shift {
            if !points.chosen.remove(&node) {
                points.chosen.insert(node);
            }
        } else if !points.chosen.contains(&node) {
            points.chosen = BTreeSet::from([node]);
        }
        if points.chosen.contains(&node) {
            points.chosen.iter().copied().collect()
        } else {
            Vec::new()
        }
    }

    /// Remove the chosen points; at least two always stay.
    pub fn delete_points(&mut self, drawing: &mut Document) -> bool {
        let Some((line, chosen)) = self.point_mode(drawing) else { return false };
        let line = line.clone();
        if line.shape == Shape::Path {
            let Some(new) = curve::removed(&line, chosen) else { return false };
            self.choose_points([]);
            return change(drawing, &[line], |_| new.clone());
        }
        let kept: Vec<Point> = line.points().into_iter().enumerate().filter(|(i, _)| !chosen.contains(i)).map(|(_, p)| p).collect();
        if chosen.is_empty() || kept.len() < 2 {
            return false;
        }
        self.choose_points([]);
        change(drawing, &[line], |e| with_points(e, &kept))
    }

    /// Put a copy after each chosen point, a little off it, and choose the copies.
    pub fn copy_points(&mut self, drawing: &mut Document) -> bool {
        let Some((line, chosen)) = self.point_mode(drawing) else { return false };
        let line = line.clone();
        if line.shape == Shape::Path {
            // on a path: a point half way along the piece after each chosen one
            let Some((new, added)) = curve::split(&line, chosen) else { return false };
            self.choose_points(added);
            return change(drawing, &[line], |_| new.clone());
        }
        let mut points = Vec::new();
        let mut copies = Vec::new();
        for (i, p) in line.points().into_iter().enumerate() {
            points.push(p);
            if chosen.contains(&i) {
                copies.push(points.len());
                points.push(p + Vec2::new(COPY_BY, COPY_BY));
            }
        }
        // more would not load again
        if copies.is_empty() || points.len() > MOST_BENDS + 2 {
            return false;
        }
        self.choose_points(copies);
        change(drawing, &[line], |e| with_points(e, &points))
    }

    /// Move the chosen points (arrow keys).
    pub fn nudge_points(&self, drawing: &mut Document, by: Vec2) -> bool {
        let Some((line, chosen)) = self.point_mode(drawing) else { return false };
        let nodes: Vec<usize> = chosen.iter().copied().collect();
        let line = line.clone();
        change(drawing, &[line], |e| points_moved(e, &nodes, by))
    }
}

/// `e` with each of the points `nodes` moved by `by`.
pub(super) fn points_moved(e: &Element, nodes: &[usize], by: Vec2) -> Element {
    if e.shape == Shape::Path {
        return curve::moved(e, nodes, by);
    }
    let mut points = e.points();
    for &i in nodes {
        if let Some(p) = points.get_mut(i) {
            *p += by;
        }
    }
    with_points(e, &points)
}
