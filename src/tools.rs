//! The drawing tools: which one is chosen, and the shape being dragged out.
//! No `egui` here, so it can be tested on its own.

use vello_common::kurbo::{Point, Vec2};

use crate::doc::{Element, Shape, Style};

/// Drags that end closer to their start than this many screen points are thrown away.
const TINY: f64 = 3.0;
/// Shift turns lines in steps of this angle.
const ANGLE_STEP: f64 = std::f64::consts::PI / 12.0;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tool {
    /// Drag to move the view.
    Hand,
    Select,
    /// Drag to remove shapes.
    Erase,
    Draw(Shape),
}

/// A shape between the press and the release of the mouse button.
pub struct Draft {
    element: Element,
}

impl Draft {
    /// `number` is new for every shape: it is its id and fixes its wobble.
    pub fn new(shape: Shape, style: Style, number: u64, at: Point) -> Self {
        Self { element: Element { id: number, shape, from: at, to: at, mid: Vec::new(), angle: 0.0, style, seed: number } }
    }

    /// Move the free end to `to`. `constrain` (Shift): square, circle, or a 15 degree step.
    pub fn drag(&mut self, to: Point, constrain: bool) {
        self.element.to = if constrain { constrained(self.element.shape, self.element.from, to) } else { to };
    }

    pub fn element(&self) -> &Element {
        &self.element
    }

    /// Whether the shape is big enough at `zoom` to be meant.
    pub fn is_meant(&self, zoom: f64) -> bool {
        let d = self.element.to - self.element.from;
        let size = if self.element.shape.is_line() { d.hypot() } else { d.x.abs().max(d.y.abs()) };
        size * zoom > TINY
    }
}

pub fn constrained(shape: Shape, from: Point, to: Point) -> Point {
    let d = to - from;
    if shape.is_line() {
        let angle = (d.atan2() / ANGLE_STEP).round() * ANGLE_STEP;
        from + Vec2::from_angle(angle) * d.hypot()
    } else {
        let side = d.x.abs().max(d.y.abs());
        from + Vec2::new(side.copysign(d.x), side.copysign(d.y))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shift_makes_squares_and_steps() {
        let from = Point::new(10.0, 10.0);
        assert_eq!(constrained(Shape::Rectangle, from, Point::new(40.0, 0.0)), Point::new(40.0, -20.0));
        let level = constrained(Shape::Line, from, Point::new(110.0, 13.0));
        assert!((level.y - 10.0).abs() < 1e-9 && (level.x - 10.0 - 100.0_f64.hypot(3.0)).abs() < 1e-9);
    }

    #[test]
    fn tiny_drags_are_dropped_at_the_current_zoom() {
        let mut draft = Draft::new(Shape::Ellipse, Style::default(), 1, Point::ZERO);
        draft.drag(Point::new(2.0, 1.0), false);
        assert!(!draft.is_meant(1.0));
        assert!(draft.is_meant(4.0));
    }
}
