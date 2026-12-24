//! Changes to the whole of the selected shapes, asked for by keys and buttons.
//! No `egui` here, so it can be tested on its own.

use std::sync::Arc;

use vello_common::kurbo::Vec2;

use super::{change, contents::contents, moved_by, Selection};
use crate::doc::{Document, Element, Shape};
use crate::links;

/// The kind a shape can be changed to next; `None`: it stays what it is.
fn next_kind(e: &Element) -> Option<Shape> {
    match e.shape {
        // a sticky note is its own thing
        _ if e.note.is_some() => None,
        Shape::Rectangle => Some(Shape::Diamond),
        Shape::Diamond => Some(Shape::Ellipse),
        Shape::Ellipse => Some(Shape::Rectangle),
        Shape::Line => Some(Shape::Arrow),
        Shape::Arrow => Some(Shape::Line),
        _ => None,
    }
}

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

    /// What `switch_shape` would make of the first box, or else of the first line.
    pub fn switches_to(&self, drawing: &Document) -> Option<Shape> {
        let first = |boxed: bool| self.elements(drawing).filter(|e| e.shape.is_box() == boxed).find_map(|e| next_kind(e));
        first(true).or_else(|| first(false))
    }

    /// Boxes become the next of rectangle, diamond and ellipse, lines and arrows each other. All
    /// follow the first one, so what was chosen ends up alike.
    pub fn switch_shape(&self, drawing: &mut Document) -> bool {
        let chosen: Vec<_> = self.elements(drawing).filter(|e| next_kind(e).is_some()).cloned().collect();
        let boxes = chosen.iter().find(|e| e.shape.is_box()).and_then(|e| next_kind(e));
        let lines = chosen.iter().find(|e| e.shape.is_line()).and_then(|e| next_kind(e));
        change(drawing, &chosen, |e| {
            let mut new = e.clone();
            if let Some(kind) = if e.shape.is_box() { boxes } else { lines } {
                new.shape = kind;
            }
            new
        })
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
