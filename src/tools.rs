//! The drawing tools: which one is chosen, and the shape being dragged out.
//! No `egui` here, so it can be tested on its own.

use vello_common::kurbo::{Point, Vec2};

use crate::doc::{Dash, Element, Face, Fill, LineShape, Look, Shape, Style, TextAlign, MOST_BENDS};
use crate::snap::{Guide, Targets};

/// Drags that end closer to their start than this many screen points are thrown away.
const TINY: f64 = 3.0;
/// A freehand stroke takes a new point once the pointer is this many screen points from the last.
const SPACING: f64 = 1.2;
/// A click this many screen points from the last point of a clicked line ends it.
const CLICK_NEAR: f64 = 8.0;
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
    /// Click to put down a sticky note.
    Note,
    /// Click a shape to fill it.
    Bucket,
    /// Drag a loop round shapes to select them.
    Lasso,
    /// Drag to point at things with a fading trail.
    Laser,
    /// Draw freehand, and get the shape that was meant.
    AutoShape,
    /// Drag a box round the part of the drawing to export.
    ExportArea,
    /// Drag the edges of the picture with this id.
    Crop(u64),
    Draw(Shape),
}

/// A frame looks the same whatever the style card says: a thin grey outline and a small name.
pub fn frame_style(style: Style) -> Style {
    Style { stroke: [160, 160, 160], ink: None, fill: Fill::None, width: 1.0, look: Look::Clean, round: true, dash: Dash::Solid, opacity: 100, face: Face::Sans, size: 14.0, align: TextAlign::Left, ..style }
}

/// A shape between the press and the release of the mouse button.
pub struct Draft {
    element: Element,
    targets: Option<Targets>,
    /// The ends snap to other shapes.
    pub snapping: bool,
    guides: Vec<Guide>,
    /// A line put down point by point with clicks: `from` and `mid` are set, `to` follows
    /// the pointer.
    pub clicking: bool,
    /// What a pen last reported it is pressed with.
    force: Option<u8>,
    /// Where the drag started.
    origin: Point,
    /// A shape grows about its start instead of from it (`Alt`).
    pub centred: bool,
}

impl Draft {
    /// `number` is new for every shape: it is its id and fixes its wobble.
    pub fn new(shape: Shape, style: Style, number: u64, at: Point) -> Self {
        let style = if shape == Shape::Frame { frame_style(style) } else { style };
        Self { element: Element { id: number, shape, from: at, to: at, mid: Vec::new(), angle: 0.0, style, seed: number, text: String::new(), bind: [None; 2], pins: Vec::new(), picture: None, mirror: [false; 2], link: String::new(), groups: Vec::new(), locked: false, note: None, crop: None, frame: None, outline: None, wrap: None, force: Vec::new() }, targets: None, snapping: false, guides: Vec::new(), clicking: false, force: None, origin: at, centred: false }
    }

    /// A sticky note being dragged to its size.
    pub fn note(style: Style, number: u64, at: Point) -> Self {
        let mut draft = Self::new(Shape::Rectangle, crate::tool_extra::paper(style), number, at);
        draft.element.note = Some(crate::note::Note { day: crate::note::today(), base: crate::note::SIDE });
        draft
    }

    /// Give the shape things to snap to and pull its start onto them. The pen never snaps.
    pub fn aim(&mut self, targets: Targets, zoom: f64) {
        if self.element.shape == Shape::Pen {
            return;
        }
        if self.snapping {
            let from = targets.snap_point(self.element.from, zoom).0;
            (self.element.from, self.element.to) = (from, from);
            self.origin = from;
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
        let anchor = self.anchor();
        // a note stays square unless Shift frees it, the other way round from a shape
        let constrain = constrain != self.element.note.is_some();
        self.element.to = match &self.targets {
            // a line's step is taken from its last set point
            _ if constrain => constrained(self.element.shape, anchor, to),
            Some(targets) if self.snapping => {
                let (to, guides) = targets.snap_point(to, zoom);
                self.guides = guides;
                to
            }
            _ => to,
        };
        if !self.element.shape.is_line() {
            let (start, end) = (self.origin, self.element.to);
            self.element.from = if self.centred { Point::new(2.0 * start.x - end.x, 2.0 * start.y - end.y) } else { start };
        }
    }

    /// The last point of a line that is set; the start of any other shape.
    fn anchor(&self) -> Point {
        let e = &self.element;
        if e.shape.is_line() { e.mid.last().copied().unwrap_or(e.from) } else { self.origin }
    }

    /// A click while a line is put down: sets the point under the pointer. True if that ends
    /// the line: the click was on the last point, or the line has an elbow route, which only
    /// has two ends.
    pub fn click(&mut self, zoom: f64) -> bool {
        if self.element.to.distance(self.anchor()) * zoom <= CLICK_NEAR {
            self.end_at_last();
            return true;
        }
        if self.element.style.line == LineShape::Elbow || self.element.mid.len() >= MOST_BENDS {
            return true;
        }
        self.element.mid.push(self.element.to);
        false
    }

    /// Drop the point that follows the pointer: the line ends on the last one set.
    pub fn end_at_last(&mut self) {
        self.element.to = self.element.mid.pop().unwrap_or(self.element.from);
        self.guides.clear();
    }

    /// A pen is pressed with `force`, 0 to 1: the points that follow carry it.
    pub fn press(&mut self, force: f32) {
        let force = (force.clamp(0.0, 1.0) * 255.0).round() as u8;
        self.force = Some(force);
        let e = &mut self.element;
        // only from the start of a stroke, so that there is one for every point
        if e.force.is_empty() && e.mid.is_empty() && e.from == e.to {
            e.force = vec![force; 2];
        }
    }

    /// Whether a real pen draws this.
    pub fn pressed(&self) -> bool {
        self.force.is_some()
    }

    fn extend(&mut self, to: Point, zoom: f64) {
        let force = self.force;
        let e = &mut self.element;
        if to.distance(e.to) * zoom <= SPACING || e.mid.len() >= MOST_BENDS {
            return;
        }
        // the first point stands for both ends until there is a second one
        if e.from != e.to || !e.mid.is_empty() {
            e.mid.push(e.to);
            if !e.force.is_empty() {
                e.force.extend(force);
            }
        } else if let (Some(last), Some(force)) = (e.force.last_mut(), force) {
            *last = force;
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
        let size = if self.element.shape.is_line() {
            // a clicked line may come back to its start
            self.element.mid.iter().fold(d.hypot(), |far, p| far.max(p.distance(self.element.from)))
        } else {
            d.x.abs().max(d.y.abs())
        };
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
