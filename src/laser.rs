//! The laser pointer: a red trail that fades away. It only shows on screen, the drawing never
//! holds it. No `egui` here.

use std::collections::VecDeque;

use vello_common::kurbo::Point;

/// How long a point lasts, in seconds.
const LIFE: f64 = 1.0;
/// Width of a fresh trail, in screen points.
const WIDTH: f64 = 5.0;
/// Most points kept, so a long drag cannot grow without end.
const MOST: usize = 2000;

struct Dot {
    at: Point,
    time: f64,
    /// The first point of a drag: nothing joins it to the one before.
    first: bool,
}

#[derive(Default)]
pub struct Laser {
    /// In drawing coordinates, oldest first.
    dots: VecDeque<Dot>,
    /// The button is down.
    pub on: bool,
}

impl Laser {
    /// The pointer is at `at` at time `now`; `first` starts a new trail.
    pub fn add(&mut self, at: Point, now: f64, first: bool) {
        if !first && self.dots.back().is_some_and(|d| d.at == at) {
            return;
        }
        if self.dots.len() >= MOST {
            self.dots.pop_front();
        }
        self.dots.push_back(Dot { at, time: now, first });
    }

    /// Drop what has faded. True while something is left to show.
    pub fn age(&mut self, now: f64) -> bool {
        while self.dots.front().is_some_and(|d| now - d.time > LIFE) {
            self.dots.pop_front();
        }
        !self.dots.is_empty()
    }

    /// The pieces of the trail at time `now`, each with its width: thinner the older it is.
    pub fn pieces(&self, now: f64) -> impl Iterator<Item = (Point, Point, f64)> + '_ {
        self.dots.iter().zip(self.dots.iter().skip(1)).filter_map(move |(from, to)| {
            let width = WIDTH * (1.0 - (now - to.time) / LIFE).clamp(0.0, 1.0);
            (!to.first && width > 0.0).then_some((from.at, to.at, width))
        })
    }
}
