//! The text written inside a box shape: how much room it has. It is centred in the shape, wraps to
//! that room and turns with the shape. No `egui` here, so it can be tested on its own.

use vello_common::kurbo::{BezPath, Point};

use crate::doc::{Element, Shape, VAlign};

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

/// The top left corner of a label `height` high, in the shape's upright form.
pub fn corner(e: &Element, height: f64) -> Point {
    let rect = e.rect();
    // the outline of an ellipse or diamond is further in at the top and bottom
    let inset = match e.shape {
        Shape::Ellipse => rect.height() * 0.125,
        Shape::Diamond => rect.height() * 0.225,
        _ => PAD / 2.0,
    };
    let top = match e.style.valign {
        VAlign::Top => rect.y0 + inset,
        VAlign::Middle => rect.center().y - height / 2.0,
        VAlign::Bottom => rect.y1 - inset - height,
    };
    Point::new(rect.center().x - room(e) / 2.0, top)
}

/// The outlines of the label's letters, in the shape's upright form.
pub fn outline(e: &Element) -> BezPath {
    let (face, size, width) = (e.style.face, e.style.size, room(e));
    let corner = |height| corner(e, height);
    crate::text::outline_wrapped(&e.text, face, size, width, e.style.align.part(e.shape), corner)
}
