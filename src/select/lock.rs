//! Locked shapes: left where they are. They cannot be picked, marked or erased until unlocked.
//! No `egui` here, so it can be tested on its own.

use std::sync::Arc;

use super::{groups::mates, Selection};
use crate::doc::Document;
use crate::geom;
use vello_common::kurbo::Point;

/// Whether any shape of the drawing is locked.
pub fn any_locked(drawing: &Document) -> bool {
    drawing.elements.iter().any(|e| e.locked)
}

/// The topmost locked shape under `p`.
pub fn locked_at(drawing: &Document, p: Point, tolerance: f64) -> Option<u64> {
    drawing.elements.iter().rev().find(|e| e.locked && geom::hit(e, p, tolerance)).map(|e| e.id)
}

impl Selection {
    /// Unlock the shape `id`, with its group, and select it.
    pub fn unlock(&mut self, drawing: &mut Document, id: u64) -> bool {
        let group = mates(&drawing.elements, id, true);
        if !drawing.elements.iter().any(|e| e.locked && group.contains(&e.id)) {
            return false;
        }
        self.clear();
        for e in Arc::make_mut(&mut drawing.elements) {
            if group.contains(&e.id) {
                Arc::make_mut(e).locked = false;
                self.ids.insert(e.id);
            }
        }
        true
    }

    /// Lock the selected shapes, which lets go of them.
    pub fn lock(&mut self, drawing: &mut Document) -> bool {
        if self.is_empty() {
            return false;
        }
        for e in Arc::make_mut(&mut drawing.elements) {
            if self.ids.contains(&e.id) {
                Arc::make_mut(e).locked = true;
            }
        }
        self.clear();
        true
    }

    /// Unlock every shape and select those that were locked.
    pub fn unlock_all(&mut self, drawing: &mut Document) -> bool {
        if !any_locked(drawing) {
            return false;
        }
        self.clear();
        for e in Arc::make_mut(&mut drawing.elements) {
            if e.locked {
                self.ids.insert(e.id);
                Arc::make_mut(e).locked = false;
            }
        }
        true
    }
}
