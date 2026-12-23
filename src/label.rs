//! The text written inside a box shape: how much room it has. It is centred in the shape, wraps to
//! that room and turns with the shape. No `egui` here, so it can be tested on its own.

use vello_common::kurbo::BezPath;

use crate::doc::{Element, Shape};

/// Space kept between a rectangle's sides and its label, both sides together.
const PAD: f64 = 16.0;

/// The width the label wraps to: what fits inside the outline, never less than one letter.
pub fn room(e: &Element) -> f64 {
    let width = e.rect().width();
    let room = match e.shape {
        Shape::Ellipse => width * 0.75,
        Shape::Diamond => width * 0.55,
        _ => width - PAD,
    };
    room.max(e.style.size)
}

/// The outlines of the label's letters, in the shape's upright form.
pub fn outline(e: &Element) -> BezPath {
    crate::text::outline_centred(&e.text, e.style.face, e.style.size, e.rect().center(), room(e))
}
