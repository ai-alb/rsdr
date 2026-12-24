//! The drawing tools: which one is chosen, and the shape being dragged out.
//! No `egui` here, so it can be tested on its own.

use vello_common::kurbo::{Point, Vec2};

use crate::doc::{Element, Shape, Style, MOST_BENDS};
use crate::snap::{Guide, Targets};

/// Drags that end closer to their start than this many screen points are thrown away.
const TINY: f64 = 3.0;
/// A freehand stroke takes a new point once the pointer is this many screen points from the last.
const SPACING: f64 = 1.2;
/// Shift turns lines in steps of this angle.
const ANGLE_STEP: f64 = std::f64::consts::PI / 12.0;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tool {
    /// Drag to move the view.
    Hand,
    Select,
    /// Drag to remove shapes.
    Erase,
    /// Click to type.
    Text,
    Draw(Shape),
}

/// A shape between the press and the release of the mouse button.
pub struct Draft {
    element: Element,
    targets: Option<Targets>,
    /// The ends snap to other shapes.
    pub snapping: bool,
    guides: Vec<Guide>,
}

impl Draft {
    /// `number` is new for every shape: it is its id and fixes its wobble.
    pub fn new(shape: Shape, style: Style, number: u64, at: Point) -> Self {
        Self { element: Element { id: number, shape, from: at, to: at, mid: Vec::new(), angle: 0.0, style, seed: number, text: String::new(), bind: [None; 2], pins: Vec::new(), picture: None, mirror: [false; 2], link: String::new(), groups: Vec::new(), locked: false }, targets: None, snapping: false, guides: Vec::new() }
    }

    /// Give the shape things to snap to and pull its start onto them. The pen never snaps.
    pub fn aim(&mut self, targets: Targets, zoom: f64) {
        if self.element.shape == Shape::Pen {
            return;
        }
        if self.snapping {
            let from = targets.snap_point(self.element.from, zoom).0;
            (self.element.from, self.element.to) = (from, from);
        }
        self.targets = Some(targets);
    }

    pub fn guides(&self) -> &[Guide] {
        &self.guides
    }

    /// Move the free end to `to`. `constrain` (Shift): square, circle, or a 15 degree step.
    pub fn drag(&mut self, to: Point, constrain: bool, zoom: f64) {
        if self.element.shape == Shape::Pen {
            self.extend(to, zoom);
            return;
        }
        self.guides.clear();
        self.element.to = match &self.targets {
            _ if constrain => constrained(self.element.shape, self.element.from, to),
            Some(targets) if self.snapping => {
                let (to, guides) = targets.snap_point(to, zoom);
                self.guides = guides;
                to
            }
            _ => to,
        };
    }

    fn extend(&mut self, to: Point, zoom: f64) {
        let e = &mut self.element;
        if to.distance(e.to) * zoom <= SPACING || e.mid.len() >= MOST_BENDS {
            return;
        }
        // the first point stands for both ends until there is a second one
        if e.from != e.to || !e.mid.is_empty() {
            e.mid.push(e.to);
        }
        e.to = to;
    }

    pub fn element(&self) -> &Element {
        &self.element
    }

    /// Whether the shape is big enough at `zoom` to be meant.
    pub fn is_meant(&self, zoom: f64) -> bool {
        // a single tap of the pen is a dot
        if self.element.shape == Shape::Pen {
            return true;
        }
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
        draft.drag(Point::new(2.0, 1.0), false, 1.0);
        assert!(!draft.is_meant(1.0));
        assert!(draft.is_meant(4.0));
    }

    #[test]
    fn a_stroke_keeps_its_points() {
        let mut draft = Draft::new(Shape::Pen, Style::default(), 1, Point::ZERO);
        assert!(draft.is_meant(1.0));
        for x in [0.5, 10.0, 10.5, 20.0, 0.0] {
            draft.drag(Point::new(x, 0.0), true, 1.0);
        }
        assert_eq!(draft.element().points(), [0.0, 10.0, 20.0, 0.0].map(|x| Point::new(x, 0.0)));
    }
}
