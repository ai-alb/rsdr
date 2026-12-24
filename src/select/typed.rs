//! Numbers typed into the stats card (Excalidraw `Stats/`). No `egui` here.

use std::collections::HashMap;
use std::sync::Arc;

use vello_common::kurbo::{Rect, Vec2};

use crate::doc::{Document, Element, LineShape, Shape, TEXT_SIZES};
use crate::geom;

use super::{change, change_then, resized, scaled, turned, Scale, Selection};

/// A side shorter than this cannot be scaled up again.
pub const LEAST_SIDE: f64 = 0.5;

/// Which side of a box a number is for.
#[derive(Clone, Copy, PartialEq)]
pub enum Axis {
    Width,
    Height,
}

/// What a typed size applies to: each outer group as one, every other element on its own.
fn units<'a>(chosen: impl Iterator<Item = &'a Arc<Element>>) -> Vec<Vec<Arc<Element>>> {
    let mut units: Vec<Vec<Arc<Element>>> = Vec::new();
    let mut groups: HashMap<u64, usize> = HashMap::new();
    for e in chosen {
        match e.groups.last() {
            Some(&group) => {
                let at = *groups.entry(group).or_insert(units.len());
                if at == units.len() {
                    units.push(Vec::new());
                }
                units[at].push(e.clone());
            }
            None => units.push(vec![e.clone()]),
        }
    }
    units
}

/// The box whose sides are shown for a unit.
fn unit_box(unit: &[Arc<Element>]) -> Rect {
    match unit {
        [one] => one.extent(),
        _ => geom::group(unit.iter()).unwrap_or_default(),
    }
}

fn side(area: Rect, axis: Axis) -> f64 {
    match axis {
        Axis::Width => area.width(),
        Axis::Height => area.height(),
    }
}

/// Whether this side of the unit can be typed: a routed arrow finds its own shape, and a side
/// without length cannot be scaled.
fn sizable(unit: &[Arc<Element>], axis: Axis) -> bool {
    let routed = matches!(unit, [one] if one.shape.is_line() && one.style.line == LineShape::Elbow);
    !routed && side(unit_box(unit), axis) >= LEAST_SIDE
}

/// A group keeps its proportions, and so do pictures and letters.
fn unit_resized(unit: &[Arc<Element>], axis: Axis, new: f64) -> Vec<Element> {
    let area = unit_box(unit);
    let factor = new.max(LEAST_SIDE) / side(area, axis);
    if let [one] = unit {
        let both = matches!(one.shape, Shape::Image | Shape::Text) && area.width() >= LEAST_SIDE && area.height() >= LEAST_SIDE;
        let x = if both || axis == Axis::Width { factor } else { 1.0 };
        let y = if both || axis == Axis::Height { factor } else { 1.0 };
        return vec![resized(one, Scale { anchor: area.origin(), x, y })];
    }
    unit.iter().map(|e| scaled(e, Scale { anchor: area.origin(), x: factor, y: factor })).collect()
}

/// Lines keep no angle, frames are not turned, and a group member would leave its group's shape.
fn turnable(e: &Element) -> bool {
    !e.shape.is_line() && e.shape != Shape::Frame && e.groups.is_empty()
}

/// Whether the element shows letters whose size can be set.
fn lettered(e: &Element) -> bool {
    e.shape == Shape::Text || (e.shape != Shape::Frame && !e.text.is_empty())
}

impl Selection {
    /// Give the one selected element another width and height, before its turn, keeping its
    /// top left corner where it is on screen.
    pub fn set_size(&self, drawing: &mut Document, width: f64, height: f64) -> bool {
        let chosen: Vec<_> = self.elements(drawing).cloned().collect();
        let [one] = chosen.as_slice() else { return false };
        let old = one.extent();
        // a level or upright line has no second side to scale
        let factor = |new: f64, old: f64| if old < LEAST_SIDE { 1.0 } else { new.max(LEAST_SIDE) / old };
        let by = Vec2::new(factor(width, old.width()), factor(height, old.height()));
        let before = drawing.elements.clone();
        let frame = one.shape == Shape::Frame;
        change_then(drawing, &chosen, |e| resized(e, Scale { anchor: old.origin(), x: by.x, y: by.y }), |elements| {
            if frame {
                crate::frames::resized(elements, &before);
            }
        })
    }

    /// That side of every unit that can be given another one.
    pub fn sides(&self, drawing: &Document, axis: Axis) -> Vec<f64> {
        units(self.elements(drawing)).iter().filter(|u| sizable(u, axis)).map(|u| side(unit_box(u), axis)).collect()
    }

    /// Give every unit this width or height, each keeping its own top left corner.
    pub fn set_sides(&self, drawing: &mut Document, axis: Axis, new: f64) -> bool {
        let mut original = Vec::new();
        let mut made: HashMap<u64, Element> = HashMap::new();
        for unit in units(self.elements(drawing)).into_iter().filter(|u| sizable(u, axis)) {
            made.extend(unit_resized(&unit, axis, new).into_iter().map(|e| (e.id, e)));
            original.extend(unit);
        }
        let before = drawing.elements.clone();
        change_then(drawing, &original, |e| made.get(&e.id).unwrap_or(e).clone(), |elements| crate::frames::resized(elements, &before))
    }

    /// The angles, in degrees, of the shapes that can be given one.
    pub fn angles(&self, drawing: &Document) -> Vec<f64> {
        self.elements(drawing).filter(|e| turnable(e)).map(|e| e.angle.to_degrees().rem_euclid(360.0)).collect()
    }

    /// Turn each of those shapes about its own middle to this angle.
    pub fn set_angles(&self, drawing: &mut Document, degrees: f64) -> bool {
        let chosen: Vec<_> = self.elements(drawing).filter(|e| turnable(e)).cloned().collect();
        change(drawing, &chosen, |e| turned(e, e.extent().center(), degrees.to_radians() - e.angle))
    }

    /// The letter sizes in the selection.
    pub fn font_sizes(&self, drawing: &Document) -> Vec<f64> {
        self.elements(drawing).filter(|e| lettered(e)).map(|e| e.style.size).collect()
    }

    pub fn set_font_sizes(&self, drawing: &mut Document, size: f64) -> bool {
        let chosen: Vec<_> = self.elements(drawing).filter(|e| lettered(e)).cloned().collect();
        change(drawing, &chosen, |e| {
            let mut new = e.clone();
            new.style.size = size.clamp(TEXT_SIZES.0, TEXT_SIZES.1);
            new.fit();
            new
        })
    }
}
