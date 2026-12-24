//! Locked shapes: left where they are. They cannot be picked, marked or erased until unlocked.
//! No `egui` here, so it can be tested on its own.

use std::sync::Arc;

use super::Selection;
use crate::doc::Document;

/// Whether any shape of the drawing is locked.
pub fn any_locked(drawing: &Document) -> bool {
    drawing.elements.iter().any(|e| e.locked)
}

impl Selection {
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
