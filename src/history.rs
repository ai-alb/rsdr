//! Undo and redo. A step is the list of elements as it was; elements are shared with the
//! drawing, so a step costs little.
//! No `egui` here, so it can be tested on its own.

use std::collections::VecDeque;
use std::sync::Arc;

use crate::doc::{Document, Element};

pub type Snapshot = Arc<Vec<Arc<Element>>>;

const STEPS: usize = 200;
/// Arrow key moves closer together than this many seconds are one step.
const NUDGE_GAP: f64 = 0.6;

#[derive(Default)]
pub struct History {
    past: VecDeque<Snapshot>,
    future: Vec<Snapshot>,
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
        self.past.push_back(before);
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

    /// Change every step, for a change that is no step of its own.
    pub fn rewrite(&mut self, change: impl Fn(&[Arc<Element>]) -> Vec<Arc<Element>>) {
        for step in self.past.iter_mut().chain(&mut self.future) {
            *step = Arc::new(change(step.as_slice()));
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.past.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.future.is_empty()
    }

    /// Returns whether the drawing changed.
    pub fn undo(&mut self, drawing: &mut Document) -> bool {
        let Some(before) = self.past.pop_back() else { return false };
        self.future.push(std::mem::replace(&mut drawing.elements, before));
        self.nudged_at = None;
        true
    }

    /// Returns whether the drawing changed.
    pub fn redo(&mut self, drawing: &mut Document) -> bool {
        let Some(after) = self.future.pop() else { return false };
        self.past.push_back(std::mem::replace(&mut drawing.elements, after));
        self.nudged_at = None;
        true
    }
}
