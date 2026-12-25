//! Line selected shapes up, or space them evenly. A group counts as one shape.
//! No `egui` here, so it can be tested on its own.

use std::collections::{BTreeMap, HashMap};

use vello_common::kurbo::{Rect, Vec2};

use super::{change, moved_by, Selection};
use crate::doc::{Document, Element, Shape};
use crate::geom;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Align {
    Left,
    Centre,
    Right,
    Top,
    Middle,
    Bottom,
    /// Equal gaps from left to right, or from top to bottom; the outermost two stay.
    Across,
    Down,
}

impl Align {
    /// How many shapes or groups it takes for this to mean anything.
    pub fn needs(self) -> usize {
        match self {
            Align::Across | Align::Down => 3,
            _ => 2,
        }
    }
}

/// How far each box has to move, in the order given.
fn shifts(boxes: &[Rect], how: Align) -> Vec<Vec2> {
    let Some(all) = boxes.iter().copied().reduce(|a, b| a.union(b)) else { return Vec::new() };
    let level = how == Align::Across;
    if matches!(how, Align::Across | Align::Down) {
        let start = |r: Rect| if level { r.x0 } else { r.y0 };
        let length = |r: Rect| if level { r.width() } else { r.height() };
        let mut order: Vec<usize> = (0..boxes.len()).collect();
        let middle = |r: Rect| if level { r.center().x } else { r.center().y };
        order.sort_by(|&a, &b| middle(boxes[a]).total_cmp(&middle(boxes[b])));
        let mut moves = vec![Vec2::ZERO; boxes.len()];
        let (Some(&first), Some(&last)) = (order.first(), order.last()) else { return moves };
        let inside: f64 = order.iter().map(|&i| length(boxes[i])).sum();
        let gaps = order.len().saturating_sub(1).max(1) as f64;
        let gap = (start(boxes[last]) + length(boxes[last]) - start(boxes[first]) - inside) / gaps;
        let mut at = start(boxes[first]);
        for &i in &order {
            let by = at - start(boxes[i]);
            moves[i] = if level { Vec2::new(by, 0.0) } else { Vec2::new(0.0, by) };
            at += length(boxes[i]) + gap;
        }
        return moves;
    }
    boxes
        .iter()
        .map(|r| match how {
            Align::Left => Vec2::new(all.x0 - r.x0, 0.0),
            Align::Centre => Vec2::new(all.center().x - r.center().x, 0.0),
            Align::Right => Vec2::new(all.x1 - r.x1, 0.0),
            Align::Top => Vec2::new(0.0, all.y0 - r.y0),
            Align::Middle => Vec2::new(0.0, all.center().y - r.center().y),
            _ => Vec2::new(0.0, all.y1 - r.y1),
        })
        .collect()
}

impl Selection {
    /// The selected shapes and what their frames hold, taken unit by unit: a group is one, and
    /// so is a frame with its contents. Gives each element's unit and each unit's box.
    fn units(&self, drawing: &Document) -> (HashMap<u64, usize>, Vec<Rect>) {
        let mut unit_of = HashMap::new();
        let mut groups = BTreeMap::new();
        let mut frames = HashMap::new();
        let mut boxes: Vec<Rect> = Vec::new();
        let all = self.with_contents(drawing);
        let held = |e: &Element| e.frame.filter(|f| self.ids.contains(f));
        for e in all.iter().filter(|e| held(e).is_none()) {
            let bounds = geom::bounds(e);
            let unit = match e.groups.last() {
                Some(&g) => *groups.entry(g).or_insert(boxes.len()),
                None => boxes.len(),
            };
            match boxes.get_mut(unit) {
                Some(all) => *all = all.union(bounds),
                None => boxes.push(bounds),
            }
            unit_of.insert(e.id, unit);
            if e.shape == Shape::Frame {
                frames.insert(e.id, unit);
            }
        }
        // what a frame holds goes where the frame goes, and adds nothing to its box
        for e in &all {
            if let Some(&unit) = held(e).and_then(|f| frames.get(&f)) {
                unit_of.insert(e.id, unit);
            }
        }
        (unit_of, boxes)
    }

    /// How many shapes or groups are selected.
    pub fn unit_count(&self, drawing: &Document) -> usize {
        self.units(drawing).1.len()
    }

    pub fn align(&self, drawing: &mut Document, how: Align) -> bool {
        let (unit_of, boxes) = self.units(drawing);
        if boxes.len() < how.needs() {
            return false;
        }
        let moves = shifts(&boxes, how);
        let chosen = self.with_contents(drawing);
        change(drawing, &chosen, |e| match unit_of.get(&e.id).and_then(|&u| moves.get(u)) {
            Some(&by) => moved_by(e, by),
            None => e.clone(),
        })
    }
}
