//! `Alt` + drag: what is dragged is a copy, and the originals stay where they were.

use std::sync::Arc;

use vello_common::kurbo::Point;

use super::{Action, Selection, CLICK};
use crate::doc::{Document, Element};
use crate::links;

impl Selection {
    /// Call before `drag`. On the first real move of a move, put copies on the originals and
    /// hand the drag over to them; one undo step with the move. Returns whether it did.
    pub fn drag_copies(&mut self, drawing: &mut Document, at: Point, zoom: f64, next: &mut u64) -> bool {
        let Some(g) = &mut self.gesture else { return false };
        if g.moved || g.original.is_empty() || (at - g.start).hypot() * zoom < CLICK {
            return false;
        }
        let Action::Move { click } = &mut g.action else { return false };
        *click = None;
        // what a frame brought along is copied but not selected
        let selected: Vec<bool> = g.original.iter().map(|e| self.ids.contains(&e.id)).collect();
        let mut copies: Vec<Element> = g.original.iter().map(|e| Element::clone(e)).collect();
        links::renumber(&mut copies, next);
        let ids: Vec<u64> = copies.iter().map(|e| e.id).collect();
        self.ids = ids.iter().zip(&selected).filter(|(_, mine)| **mine).map(|(id, _)| *id).collect();
        copies.into_iter().for_each(|copy| drawing.add(copy));
        g.original = drawing.elements.iter().filter(|e| ids.contains(&e.id)).map(Arc::clone).collect();
        // the originals are now something to snap to
        g.targets = None;
        true
    }
}
