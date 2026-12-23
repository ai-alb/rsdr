//! The drawing itself. An element is never changed in place (a change makes a new one), so a
//! clone of the document is a cheap snapshot that a worker thread can keep.
//! No `egui` here, so it can be tested on its own.

use std::sync::Arc;

use vello_common::kurbo::Rect;

/// Shapes a document can hold so far.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Shape {
    Rectangle,
    Ellipse,
}

#[derive(Debug)]
pub struct Element {
    pub shape: Shape,
    /// Box in drawing coordinates.
    pub rect: Rect,
}

#[derive(Clone, Default)]
pub struct Document {
    /// In drawing order: the last one is on top.
    pub elements: Arc<Vec<Arc<Element>>>,
}

impl Document {
    /// The box around every element. `None`: the document is empty.
    pub fn bounds(&self) -> Option<Rect> {
        self.elements.iter().map(|e| e.rect).reduce(|all, r| all.union(r))
    }

    /// Test drawing: `count` rectangles and ellipses in turn, in a square grid.
    pub fn test_grid(count: usize) -> Self {
        let columns = (count as f64).sqrt().ceil() as usize;
        let elements = (0..count)
            .map(|i| {
                let x = (i % columns) as f64 * 90.0 + 20.0;
                let y = (i / columns) as f64 * 70.0 + 20.0;
                let shape = if i % 2 == 1 { Shape::Ellipse } else { Shape::Rectangle };
                Arc::new(Element { shape, rect: Rect::new(x, y, x + 70.0, y + 50.0) })
            })
            .collect();
        Self { elements: Arc::new(elements) }
    }
}
