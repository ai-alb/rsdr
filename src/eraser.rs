//! The eraser: a drag marks every shape the pointer passes over, the release removes them as one
//! step. Holding Alt takes marks off again. No `egui` here, so it can be tested on its own.

use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;

use vello_common::kurbo::Point;

use crate::doc::{Document, Element};
use crate::geom;
use crate::select::members;
use crate::history::Snapshot;
use crate::links;

/// How near the pointer has to come, and how far apart it is sampled along its way, in screen points.
const REACH: f64 = 8.0;
const STEP: f64 = 6.0;
/// Most samples of one movement, so a jump across a deeply zoomed drawing cannot stall.
const MOST_SAMPLES: f64 = 2000.0;
/// A marked shape keeps one part in this many of its opacity.
const FADE: u8 = 5;
/// The trail behind the pointer: how long a point lasts in seconds, how many points are drawn, and
/// its width at the pointer in screen points.
const TRAIL_TIME: f64 = 0.2;
const TRAIL_POINTS: usize = 10;
const TRAIL_WIDTH: f64 = 5.0;

pub struct Eraser {
    /// The marked shapes by number, each as it is shown while marked.
    marked: BTreeMap<u64, Arc<Element>>,
    last: Point,
    /// Where the pointer has just been (drawing coordinates) and when, oldest first.
    trail: VecDeque<(Point, f64)>,
}

impl Eraser {
    /// The button went down at `at`. Also returns whether something was marked.
    pub fn start(drawing: &Document, at: Point, zoom: f64) -> (Self, bool) {
        let mut eraser = Self { marked: BTreeMap::new(), last: at, trail: VecDeque::new() };
        let changed = eraser.touch(drawing, at, zoom, false);
        (eraser, changed)
    }

    /// The pointer moved to `to`. `restore` takes marks off. Returns whether the marks changed.
    pub fn drag(&mut self, drawing: &Document, to: Point, zoom: f64, restore: bool) -> bool {
        if to == self.last {
            return false;
        }
        let way = to - self.last;
        let samples = (way.hypot() * zoom / STEP).ceil().clamp(1.0, MOST_SAMPLES);
        let mut changed = false;
        for k in 1..=samples as u32 {
            changed |= self.touch(drawing, self.last + way * (f64::from(k) / samples), zoom, restore);
        }
        self.last = to;
        changed
    }

    fn touch(&mut self, drawing: &Document, at: Point, zoom: f64, restore: bool) -> bool {
        let reach = REACH / zoom;
        let mut changed = false;
        for e in drawing.elements.iter() {
            // the mark is looked at first: it is cheaper than the hit test
            if e.locked || self.marked.contains_key(&e.id) != restore || !geom::hit(e, at, reach) || !crate::frames::shows(&drawing.elements, e, at) {
                continue;
            }
            // a group goes and stays as a whole
            let group = members(&drawing.elements, e.id);
            for e in drawing.elements.iter().filter(|e| group.contains(&e.id)) {
                if restore {
                    self.marked.remove(&e.id);
                } else {
                    let mut faded = Element::clone(e);
                    faded.style.opacity = (faded.style.opacity / FADE).max(1);
                    self.marked.insert(e.id, Arc::new(faded));
                }
            }
            changed = true;
        }
        changed
    }

    /// How a shape is shown, if it is marked.
    pub fn faded(&self, id: u64) -> Option<&Arc<Element>> {
        self.marked.get(&id)
    }

    pub fn is_empty(&self) -> bool {
        self.marked.is_empty()
    }

    /// Note where the pointer is at time `now`, in seconds.
    pub fn follow(&mut self, at: Point, now: f64) {
        if self.trail.back().is_none_or(|(last, _)| *last != at) {
            self.trail.push_back((at, now));
        }
        while self.trail.len() > TRAIL_POINTS || self.trail.front().is_some_and(|(_, t)| now - t > TRAIL_TIME) {
            self.trail.pop_front();
        }
    }

    /// The pieces of the trail at time `now`, each with its width: thinner the older it is.
    pub fn trail(&self, now: f64) -> Vec<(Point, Point, f64)> {
        let count = self.trail.len();
        self.trail
            .iter()
            .zip(self.trail.iter().skip(1))
            .enumerate()
            .filter_map(|(k, ((from, _), (to, t)))| {
                let age = (1.0 - (now - t) / TRAIL_TIME).clamp(0.0, 1.0);
                let place = (k + 2) as f64 / count as f64;
                let width = TRAIL_WIDTH * age.min(place);
                (width > 0.0).then_some((*from, *to, width))
            })
            .collect()
    }

    /// The button came up: remove what is marked. Returns the list to go back to on undo, if
    /// anything went. Dropping the eraser without this keeps everything.
    pub fn finish(self, drawing: &mut Document) -> Option<Snapshot> {
        if self.marked.is_empty() {
            return None;
        }
        let before = drawing.elements.clone();
        let elements = Arc::make_mut(&mut drawing.elements);
        elements.retain(|e| !self.marked.contains_key(&e.id));
        links::update(elements);
        Some(before)
    }
}
