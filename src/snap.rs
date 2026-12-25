//! Snapping what is moved or drawn to the other shapes: to their corners, centres and line
//! points, and to gaps of equal size between them, with the guides that show what was met.
//! No `egui` here, so it can be tested on its own.

use std::collections::BTreeSet;
use std::sync::Arc;

use vello_common::kurbo::{Point, Rect, Vec2};

use crate::doc::{Element, Shape};
use crate::geom;

/// In screen points: how near a moving point has to come.
const REACH: f64 = 8.0;
/// Offsets this small count as met, in drawing units.
const MET: f64 = 1e-6;
/// Gaps are between pairs of shapes; above this many shapes they are left out.
const MOST_BOXES: usize = 300;

/// What is shown for a snap.
#[derive(Clone, PartialEq, Debug)]
pub enum Guide {
    /// Points in one straight line, in order.
    Points(Vec<Point>),
    /// One of two equal gaps, from edge to edge.
    Gap(Point, Point),
}

/// The space between two shapes that lie beside each other, along one axis.
struct Gap {
    start: Rect,
    end: Rect,
    length: f64,
    /// The stretch of the other axis both shapes cover.
    shared: (f64, f64),
}

/// Everything that can be snapped to, gathered once when a drag starts.
pub struct Targets {
    points: Vec<Point>,
    /// Gaps side by side, and (with x and y swapped) gaps one above the other.
    gaps: [Vec<Gap>; 2],
}

/// The points of a shape that snap: corners (side middles for diamonds and ellipses) and the
/// centre; for a line its ends and bends.
pub fn points_of(e: &Element) -> Vec<Point> {
    if e.shape.is_line() {
        return e.points();
    }
    let r = e.extent();
    let c = r.center();
    let mut points = match e.shape {
        Shape::Diamond | Shape::Ellipse => vec![Point::new(r.x0, c.y), Point::new(c.x, r.y0), Point::new(r.x1, c.y), Point::new(c.x, r.y1)],
        _ => geom::corners(r).to_vec(),
    };
    points.push(c);
    if e.angle != 0.0 {
        let turn = e.turn();
        points.iter_mut().for_each(|p| *p = turn * *p);
    }
    points
}

/// The points that snap for several shapes moved together: their common box.
pub fn box_points(r: Rect) -> Vec<Point> {
    let mut points = geom::corners(r).to_vec();
    points.push(r.center());
    points
}

/// How much further than `by` to move the shapes `original` so that they line up, on the axes
/// `free` to change. One shape snaps by its own points, several by their common box.
pub fn moved(targets: &Targets, original: &[Arc<Element>], by: Vec2, free: [bool; 2], zoom: f64) -> (Vec2, Vec<Guide>) {
    let Some(area) = geom::group(original) else { return (Vec2::ZERO, Vec::new()) };
    let points = match original {
        [one] => points_of(one),
        _ => box_points(area),
    };
    let points: Vec<Point> = points.into_iter().map(|p| p + by).collect();
    targets.snap(&points, Some(area + by), free, zoom)
}

/// Axis 0 as it is; axis 1 with x and y swapped, so one piece of code serves both.
fn swapped(axis: usize, p: Point) -> Point {
    if axis == 0 {
        p
    } else {
        Point::new(p.y, p.x)
    }
}

fn swapped_box(axis: usize, r: Rect) -> Rect {
    if axis == 0 {
        r
    } else {
        Rect::new(r.y0, r.x0, r.y1, r.x1)
    }
}

fn overlap(a: (f64, f64), b: (f64, f64)) -> Option<(f64, f64)> {
    let shared = (a.0.max(b.0), a.1.min(b.1));
    (shared.0 <= shared.1).then_some(shared)
}

fn gaps(boxes: &[Rect]) -> Vec<Gap> {
    let mut found = Vec::new();
    for &start in boxes {
        for &end in boxes {
            if start.x1 >= end.x0 {
                continue;
            }
            if let Some(shared) = overlap((start.y0, start.y1), (end.y0, end.y1)) {
                found.push(Gap { start, end, length: end.x0 - start.x1, shared });
            }
        }
    }
    found
}

/// Where a box (in the gap's axis) would have to move to repeat `gap` or to halve it: how far,
/// and the two equal gaps there would then be.
fn gap_offsets(gap: &Gap, b: Rect) -> impl Iterator<Item = (f64, [(f64, f64); 2])> {
    let (s, e, length) = (gap.start, gap.end, gap.length);
    let beside = overlap((b.y0, b.y1), gap.shared).is_some();
    let between = (length > b.width()).then(|| {
        let by = s.x1 + length / 2.0 - b.center().x;
        (by, [(s.x1, b.x0 + by), (b.x1 + by, e.x0)])
    });
    let after = {
        let by = e.x1 + length - b.x0;
        (by, [(s.x1, e.x0), (e.x1, b.x0 + by)])
    };
    let before = {
        let by = s.x0 - length - b.x1;
        (by, [(b.x1 + by, s.x0), (s.x1, e.x0)])
    };
    between.into_iter().chain([after, before]).filter(move |_| beside)
}

impl Targets {
    /// Everything but `moving`, and but the lines attached to it, which move along.
    pub fn new(elements: &[Arc<Element>], moving: &BTreeSet<u64>) -> Self {
        let still: Vec<&Arc<Element>> =
            elements.iter().filter(|e| !moving.contains(&e.id) && !e.bind.iter().flatten().any(|b| moving.contains(&b.id))).collect();
        let points = still.iter().flat_map(|e| points_of(e)).collect();
        let boxes: Vec<Rect> = still.iter().filter(|e| !e.shape.is_line()).map(|e| geom::bounds(e)).collect();
        let gaps = if boxes.len() > MOST_BOXES {
            [Vec::new(), Vec::new()]
        } else {
            [0, 1].map(|axis| gaps(&boxes.iter().map(|&r| swapped_box(axis, r)).collect::<Vec<_>>()))
        };
        Self { points, gaps }
    }

    /// The smallest move along `axis`, no further than `reach`, that meets something.
    fn nearest(&self, axis: usize, points: &[Point], area: Option<Rect>, reach: f64) -> Option<f64> {
        let to_points = points.iter().flat_map(|&p| self.points.iter().map(move |&t| swapped(axis, t).x - swapped(axis, p).x));
        let to_gaps = area.into_iter().flat_map(|area| {
            let b = swapped_box(axis, area);
            self.gaps[axis].iter().flat_map(move |gap| gap_offsets(gap, b).map(|(by, _)| by))
        });
        to_points.chain(to_gaps).filter(|by| by.abs() <= reach).min_by(|a, b| a.abs().total_cmp(&b.abs()))
    }

    /// What `points` and `area`, where they are now, line up with along `axis`.
    fn met(&self, axis: usize, points: &[Point], area: Option<Rect>, guides: &mut Vec<Guide>) {
        let mut lines: Vec<(f64, Vec<Point>)> = Vec::new();
        for &p in points {
            for &t in &self.points {
                let at = swapped(axis, t).x;
                if (at - swapped(axis, p).x).abs() > MET {
                    continue;
                }
                match lines.iter_mut().find(|(x, _)| (*x - at).abs() <= MET) {
                    Some((_, line)) => line.extend([p, t]),
                    None => lines.push((at, vec![p, t])),
                }
            }
        }
        for (_, mut line) in lines {
            line.sort_by(|a, b| swapped(axis, *a).y.total_cmp(&swapped(axis, *b).y));
            line.dedup_by(|a, b| a.distance(*b) <= MET);
            guides.push(Guide::Points(line));
        }
        let Some(area) = area else { return };
        let b = swapped_box(axis, area);
        for gap in &self.gaps[axis] {
            for (by, spaces) in gap_offsets(gap, b) {
                if by.abs() > MET {
                    continue;
                }
                let Some((low, high)) = overlap((b.y0, b.y1), gap.shared) else { continue };
                let across = (low + high) / 2.0;
                for (from, to) in spaces {
                    let guide = Guide::Gap(swapped(axis, Point::new(from, across)), swapped(axis, Point::new(to, across)));
                    if !guides.contains(&guide) {
                        guides.push(guide);
                    }
                }
            }
        }
    }

    /// How much further to move `points` (and `area`, their box, for equal gaps) so that they
    /// line up, on the axes `free` to change. Also what to show for it.
    pub fn snap(&self, points: &[Point], area: Option<Rect>, free: [bool; 2], zoom: f64) -> (Vec2, Vec<Guide>) {
        let reach = REACH / zoom;
        let [x, y] = [0, 1].map(|axis| if free[axis] { self.nearest(axis, points, area, reach) } else { None });
        let by = Vec2::new(x.unwrap_or(0.0), y.unwrap_or(0.0));
        let points: Vec<Point> = points.iter().map(|&p| p + by).collect();
        let area = area.map(|r| r + by);
        let mut guides = Vec::new();
        for (axis, found) in [x, y].into_iter().enumerate() {
            if found.is_some() {
                self.met(axis, &points, area, &mut guides);
            }
        }
        (by, guides)
    }

    /// One point pulled onto what is near it.
    pub fn snap_point(&self, at: Point, zoom: f64) -> (Point, Vec<Guide>) {
        let (by, guides) = self.snap(&[at], None, [true, true], zoom);
        (at + by, guides)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::Style;

    fn square(id: u64, x: f64, y: f64) -> Arc<Element> {
        let from = Point::new(x, y);
        Arc::new(Element { id, shape: Shape::Rectangle, from, to: from + Vec2::new(100.0, 100.0), mid: Vec::new(), angle: 0.0, style: Style::default(), seed: id, text: String::new(), bind: [None; 2], pins: Vec::new(), picture: None, mirror: [false; 2], link: String::new(), groups: Vec::new(), locked: false, note: None, crop: None, frame: None, outline: None, wrap: None, force: Vec::new() })
    }

    fn moving(targets: &Targets, r: Rect, free: [bool; 2]) -> (Vec2, Vec<Guide>) {
        targets.snap(&box_points(r), Some(r), free, 1.0)
    }

    #[test]
    fn corners_and_centres_line_up() {
        let targets = Targets::new(&[square(1, 0.0, 0.0)], &BTreeSet::new());
        let (by, guides) = moving(&targets, Rect::new(3.0, 300.0, 103.0, 400.0), [true, true]);
        assert_eq!(by, Vec2::new(-3.0, 0.0));
        assert!(guides.iter().any(|g| matches!(g, Guide::Points(p) if p.len() > 1 && p.iter().all(|p| p.x == 0.0))));
        assert_eq!(moving(&targets, Rect::new(3.0, 300.0, 103.0, 400.0), [false, true]).0, Vec2::ZERO);
        assert_eq!(moving(&targets, Rect::new(30.0, 300.0, 130.0, 400.0), [true, true]), (Vec2::ZERO, Vec::new()));
        assert_eq!(targets.snap_point(Point::new(96.0, 104.0), 1.0).0, Point::new(100.0, 100.0));
        // nothing is near at a deep zoom
        assert_eq!(targets.snap_point(Point::new(96.0, 104.0), 10.0).0, Point::new(96.0, 104.0));
    }

    #[test]
    fn gaps_repeat_and_halve() {
        let targets = Targets::new(&[square(1, 0.0, 0.0), square(2, 150.0, 0.0)], &BTreeSet::new());
        // 50 apart: the next one snaps to 50 after the second, level with neither's edges
        let (by, guides) = moving(&targets, Rect::new(303.0, 20.0, 343.0, 60.0), [true, false]);
        assert_eq!(by, Vec2::new(-3.0, 0.0));
        assert_eq!(guides.iter().filter(|g| matches!(g, Guide::Gap(..))).count(), 2);
        let wide = Targets::new(&[square(1, 0.0, 0.0), square(2, 300.0, 0.0)], &BTreeSet::new());
        assert_eq!(moving(&wide, Rect::new(182.0, 20.0, 222.0, 60.0), [true, false]).0, Vec2::new(-2.0, 0.0));
        // one above the other works the same way
        let tall = Targets::new(&[square(1, 0.0, 0.0), square(2, 0.0, 150.0)], &BTreeSet::new());
        assert_eq!(moving(&tall, Rect::new(20.0, 303.0, 60.0, 343.0), [false, true]).0, Vec2::new(0.0, -3.0));
    }

    #[test]
    fn what_moves_is_no_target() {
        let targets = Targets::new(&[square(1, 0.0, 0.0)], &BTreeSet::from([1]));
        assert_eq!(targets.snap_point(Point::new(1.0, 1.0), 1.0).0, Point::new(1.0, 1.0));
    }
}
