//! The eraser: a drag removes every shape the pointer passes over, as one step.
//! No `egui` here, so it can be tested on its own.

use std::sync::Arc;

use vello_common::kurbo::Point;

use crate::doc::Document;
use crate::geom;
use crate::history::Snapshot;
use crate::links;

/// How near the pointer has to come, and how far apart it is sampled along its way, in screen points.
const REACH: f64 = 8.0;
const STEP: f64 = 6.0;
/// Most samples of one movement, so a jump across a deeply zoomed drawing cannot stall.
const MOST_SAMPLES: f64 = 2000.0;

pub struct Eraser {
    /// The elements as they were when the button went down.
    before: Snapshot,
    last: Point,
}

fn erase(drawing: &mut Document, at: Point, zoom: f64) -> bool {
    let reach = REACH / zoom;
    // looked at first, so a pass over nothing does not copy the list
    if !drawing.elements.iter().any(|e| geom::hit(e, at, reach)) {
        return false;
    }
    let elements = Arc::make_mut(&mut drawing.elements);
    elements.retain(|e| !geom::hit(e, at, reach));
    links::update(elements);
    true
}

impl Eraser {
    /// The button went down at `at`. Also returns whether something was removed.
    pub fn start(drawing: &mut Document, at: Point, zoom: f64) -> (Self, bool) {
        let eraser = Self { before: drawing.elements.clone(), last: at };
        let changed = erase(drawing, at, zoom);
        (eraser, changed)
    }

    /// The pointer moved to `to`. Returns whether something was removed.
    pub fn drag(&mut self, drawing: &mut Document, to: Point, zoom: f64) -> bool {
        if to == self.last {
            return false;
        }
        let way = to - self.last;
        let samples = (way.hypot() * zoom / STEP).ceil().clamp(1.0, MOST_SAMPLES);
        let mut changed = false;
        for k in 1..=samples as u32 {
            changed |= erase(drawing, self.last + way * (f64::from(k) / samples), zoom);
        }
        self.last = to;
        changed
    }

    /// The button came up: the list to go back to on undo.
    pub fn finish(self) -> Snapshot {
        self.before
    }

    /// Put everything back. Returns whether anything had gone.
    pub fn cancel(self, drawing: &mut Document) -> bool {
        let changed = !Arc::ptr_eq(&drawing.elements, &self.before);
        drawing.elements = self.before;
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::{Element, Shape, Style};

    fn drawing() -> Document {
        let mut d = Document::default();
        for (id, x) in [(1, 0.0), (2, 100.0), (3, 200.0)] {
            d.add(Element { id, shape: Shape::Line, from: Point::new(x, -10.0), to: Point::new(x, 10.0), mid: Vec::new(), angle: 0.0, style: Style::default(), seed: id, text: String::new(), bind: [None; 2] });
        }
        d
    }

    #[test]
    fn a_fast_drag_takes_everything_on_its_way_and_can_be_put_back() {
        let mut d = drawing();
        let (mut eraser, changed) = Eraser::start(&mut d, Point::new(50.0, 0.0), 1.0);
        assert!(!changed);
        assert!(eraser.drag(&mut d, Point::new(150.0, 0.0), 1.0));
        assert_eq!(d.elements.iter().map(|e| e.id).collect::<Vec<_>>(), [1, 3]);
        assert!(!eraser.drag(&mut d, Point::new(160.0, 0.0), 1.0));
        assert_eq!(eraser.finish().len(), 3);

        let (mut eraser, changed) = Eraser::start(&mut d, Point::new(0.0, 0.0), 1.0);
        assert!(changed && d.elements.len() == 1);
        eraser.drag(&mut d, Point::new(200.0, 0.0), 1.0);
        assert!(d.elements.is_empty());
        assert!(eraser.cancel(&mut d));
        assert_eq!(d.elements.len(), 2);
    }
}
