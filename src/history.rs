//! Undo and redo. A step is the list of elements as it was; elements are shared with the
//! drawing, so a step costs little.
//! No `egui` here, so it can be tested on its own.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use crate::doc::{Document, Element};

pub type Snapshot = Arc<Vec<Arc<Element>>>;

const STEPS: usize = 200;
/// Arrow key moves closer together than this many seconds are one step.
const NUDGE_GAP: f64 = 0.6;

/// Numbers in the order things happen, so undo can tell whether a change to a drawing or the
/// removal of a whole drawing came last.
static CLOCK: AtomicU64 = AtomicU64::new(1);
/// The number of the newest change recorded in any drawing.
static RECORDED: AtomicU64 = AtomicU64::new(0);

pub fn stamp() -> u64 {
    CLOCK.fetch_add(1, Ordering::Relaxed)
}

pub fn last_record() -> u64 {
    RECORDED.load(Ordering::Relaxed)
}

#[derive(Default)]
pub struct History {
    past: VecDeque<(u64, Snapshot)>,
    future: Vec<(u64, Snapshot)>,
    nudged_at: Option<f64>,
}

impl History {
    /// Note a finished change: `before` is the list as it was, `after` as it is.
    pub fn record(&mut self, before: Snapshot, after: &Snapshot) {
        if *before == **after {
            return;
        }
        if self.past.len() == STEPS {
            self.past.pop_front();
        }
        let at = stamp();
        RECORDED.store(at, Ordering::Relaxed);
        self.past.push_back((at, before));
        self.future.clear();
        self.nudged_at = None;
    }

    /// Like `record`, for an arrow key move at `now` seconds.
    pub fn record_nudge(&mut self, before: Snapshot, after: &Snapshot, now: f64) {
        let merge = self.nudged_at.is_some_and(|at| now - at < NUDGE_GAP);
        if !merge {
            self.record(before, after);
        }
        self.nudged_at = Some(now);
    }

    pub fn can_undo(&self) -> bool {
        !self.past.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.future.is_empty()
    }

    /// When the step that `undo` would take back was made.
    pub fn undo_stamp(&self) -> Option<u64> {
        self.past.back().map(|step| step.0)
    }

    /// When the step that `redo` would do again was taken back.
    pub fn redo_stamp(&self) -> Option<u64> {
        self.future.last().map(|step| step.0)
    }

    /// Returns whether the drawing changed.
    pub fn undo(&mut self, drawing: &mut Document) -> bool {
        let Some((_, before)) = self.past.pop_back() else { return false };
        self.future.push((stamp(), std::mem::replace(&mut drawing.elements, before)));
        self.nudged_at = None;
        true
    }

    /// Returns whether the drawing changed.
    pub fn redo(&mut self, drawing: &mut Document) -> bool {
        let Some((_, after)) = self.future.pop() else { return false };
        self.past.push_back((stamp(), std::mem::replace(&mut drawing.elements, after)));
        self.nudged_at = None;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::{Shape, Style};
    use vello_common::kurbo::Point;

    fn element(id: u64) -> Element {
        Element { id, shape: Shape::Line, from: Point::ZERO, to: Point::new(1.0, 1.0), mid: Vec::new(), angle: 0.0, style: Style::default(), seed: id, text: String::new(), bind: [None; 2] }
    }

    #[test]
    fn undo_redo_and_the_limit() {
        let (mut h, mut d) = (History::default(), Document::default());
        for id in 0..(STEPS as u64 + 5) {
            let before = d.elements.clone();
            d.add(element(id));
            h.record(before, &d.elements);
        }
        h.record(d.elements.clone(), &d.elements);
        assert!(h.undo(&mut d) && d.elements.len() == STEPS + 4);
        assert!(h.redo(&mut d) && d.elements.len() == STEPS + 5);
        while h.undo(&mut d) {}
        assert_eq!(d.elements.len(), 5);
    }

    #[test]
    fn steps_are_numbered_in_order() {
        let (mut h, mut d) = (History::default(), Document::default());
        let start = stamp();
        let before = d.elements.clone();
        d.add(element(1));
        h.record(before, &d.elements);
        let made = h.undo_stamp().unwrap();
        assert!(made > start && last_record() >= made);
        let between = stamp();
        assert!(h.undo(&mut d) && h.undo_stamp().is_none());
        assert!(h.redo_stamp().unwrap() > between);
        assert!(h.redo(&mut d) && h.undo_stamp().unwrap() > between);
    }

    #[test]
    fn quick_nudges_are_one_step() {
        let (mut h, mut d) = (History::default(), Document::default());
        for (id, at) in [(1, 0.0), (2, 0.3), (3, 0.6), (4, 2.0)] {
            let before = d.elements.clone();
            d.add(element(id));
            h.record_nudge(before, &d.elements, at);
        }
        assert!(h.undo(&mut d) && d.elements.len() == 3);
        assert!(h.undo(&mut d) && d.elements.is_empty());
        assert!(!h.undo(&mut d));
    }
}
