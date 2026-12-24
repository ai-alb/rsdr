//! Changes to the whole of the selected shapes, asked for by keys and buttons.
//! No `egui` here, so it can be tested on its own.

use std::sync::Arc;

use vello_common::kurbo::Vec2;

use super::{change, contents::contents, moved_by, Selection};
use crate::doc::{Document, Element, Shape};
use crate::links;

impl Selection {
    pub fn delete(&mut self, drawing: &mut Document) -> bool {
        if self.ids.is_empty() {
            return false;
        }
        // a deleted frame leaves what it holds, selected: a second delete takes that too
        let held: Vec<u64> = contents(drawing, &self.ids).iter().map(|e| e.id).collect();
        let elements = Arc::make_mut(&mut drawing.elements);
        elements.retain(|e| !self.ids.contains(&e.id));
        links::update(elements);
        self.ids = held.into_iter().collect();
        true
    }

    pub fn nudge(&self, drawing: &mut Document, by: Vec2) -> bool {
        let chosen = self.with_contents(drawing);
        change(drawing, &chosen, |e| moved_by(e, by))
    }

    /// Whether `make_circle` would change anything.
    pub fn has_oval(&self, drawing: &Document) -> bool {
        self.elements(drawing).any(|e| is_oval(e))
    }

    pub fn make_circle(&self, drawing: &mut Document) -> bool {
        let chosen: Vec<_> = self.elements(drawing).filter(|e| is_oval(e)).cloned().collect();
        change(drawing, &chosen, |e| {
            let r = e.rect();
            let half = (r.width() + r.height()) / 4.0;
            let mut new = e.clone();
            new.from = r.center() - Vec2::new(half, half);
            new.to = r.center() + Vec2::new(half, half);
            new
        })
    }
}

fn is_oval(e: &Element) -> bool {
    e.shape == Shape::Ellipse && (e.rect().width() - e.rect().height()).abs() > 0.01
}
