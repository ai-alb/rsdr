//! `Draw to shape`: which shape a freehand stroke was meant to be. A closed stroke is measured
//! against the rectangle, diamond and ellipse of its box, an open one against a straight line
//! and an arrow drawn in one go. Nothing near enough: the stroke stays as it is. Shapes come
//! out upright. No `egui` here, so it can be tested on its own.

use vello_common::kurbo::{Line, ParamCurveNearest as _, Point, Rect};

use crate::doc::{Element, Shape};

/// Strokes smaller than this many screen points stay freehand.
const LEAST: f64 = 20.0;
/// The ends of a closed stroke are no further apart than this part of its box's diagonal.
const GAP: f64 = 0.25;
/// Mean distance from an outline, as a part of the mean side of the box.
const NEAR: f64 = 0.06;
/// How far a straight stretch may bulge, as a part of its length.
const BOW: f64 = 0.08;

/// The shape `stroke`, a pen element, stands for, with the same number and settings.
pub fn shape(stroke: &Element, zoom: f64) -> Option<Element> {
    let points = stroke.points();
    let (&first, &last) = (points.first()?, points.last()?);
    let around = points.iter().fold(Rect::from_points(first, first), |r, &p| r.union_pt(p));
    let diagonal = around.width().hypot(around.height());
    if diagonal * zoom < LEAST {
        return None;
    }
    let made = |shape, from, to| {
        let mut e = stroke.clone();
        (e.shape, e.from, e.to) = (shape, from, to);
        e.mid.clear();
        e
    };
    let walked = length(&points);
    if first.distance(last) <= GAP * diagonal && walked > 1.8 * diagonal {
        let shape = closed(&points, around, walked)?;
        return Some(made(shape, around.origin(), Point::new(around.x1, around.y1)));
    }
    if straight(&points) {
        return Some(made(Shape::Line, first, last));
    }
    arrow_tip(&points).map(|tip| made(Shape::Arrow, first, tip))
}

fn length(points: &[Point]) -> f64 {
    points.windows(2).map(|s| s[0].distance(s[1])).sum()
}

fn to_segment(p: Point, a: Point, b: Point) -> f64 {
    Line::new(a, b).nearest(p, 1e-6).distance_sq.sqrt()
}

/// Whether the stroke runs from its first point to its last without much of a bend or a
/// way back.
fn straight(points: &[Point]) -> bool {
    let (Some(&a), Some(&b)) = (points.first(), points.last()) else { return false };
    let chord = a.distance(b);
    chord > 0.0 && length(points) <= 1.2 * chord && points.iter().all(|&p| to_segment(p, a, b) <= BOW * chord)
}

/// A straight shaft and then a head drawn back from its end: the end is the point furthest
/// from the start.
fn arrow_tip(points: &[Point]) -> Option<Point> {
    let start = *points.first()?;
    let (at, &tip) = points.iter().enumerate().max_by(|a, b| start.distance_squared(*a.1).total_cmp(&start.distance_squared(*b.1)))?;
    let shaft = start.distance(tip);
    let (stem, head) = (&points[..=at], &points[at..]);
    let drawn = length(head);
    let small = head.iter().all(|&p| p.distance(tip) <= 0.45 * shaft);
    // a head leaves the shaft's line; going back along it is not one
    let spread = head.iter().any(|&p| to_segment(p, start, tip) >= 0.05 * shaft);
    (straight(stem) && small && spread && drawn >= 0.15 * shaft && drawn <= 2.0 * shaft).then_some(tip)
}

/// The box shape whose outline the stroke keeps nearest to, if it goes about once round it.
fn closed(points: &[Point], r: Rect, walked: f64) -> Option<Shape> {
    let (w, h) = (r.width(), r.height());
    // too flat to be a shape
    if w.min(h) < 0.15 * w.max(h) {
        return None;
    }
    let (c, rx, ry) = (r.center(), w / 2.0, h / 2.0);
    let corners = [r.origin(), Point::new(r.x1, r.y0), Point::new(r.x1, r.y1), Point::new(r.x0, r.y1)];
    let middles = [Point::new(c.x, r.y0), Point::new(r.x1, c.y), Point::new(c.x, r.y1), Point::new(r.x0, c.y)];
    let to_polygon = |p: Point, poly: &[Point; 4]| (0..4).map(|k| to_segment(p, poly[k], poly[(k + 1) % 4])).fold(f64::MAX, f64::min);
    // along the line from the middle, near enough to the true distance
    let to_ellipse = |p: Point| {
        let t = ((p.x - c.x) / rx).hypot((p.y - c.y) / ry);
        if t == 0.0 { rx.min(ry) } else { p.distance(c) * (1.0 - 1.0 / t).abs() }
    };
    // measured at even steps, so that slow parts of the stroke do not count for more
    let samples = even(points, walked);
    let mean = |from: &dyn Fn(Point) -> f64| samples.iter().map(|&p| from(p)).sum::<f64>() / samples.len() as f64;
    let ramanujan = std::f64::consts::PI * (3.0 * (rx + ry) - ((3.0 * rx + ry) * (rx + 3.0 * ry)).sqrt());
    let fits = [
        (Shape::Rectangle, mean(&|p| to_polygon(p, &corners)), 2.0 * (w + h)),
        (Shape::Diamond, mean(&|p| to_polygon(p, &middles)), 4.0 * rx.hypot(ry)),
        (Shape::Ellipse, mean(&to_ellipse), ramanujan),
    ];
    let (shape, off, round) = fits.into_iter().min_by(|a, b| a.1.total_cmp(&b.1))?;
    (off <= NEAR * (w + h) / 2.0 && walked >= 0.75 * round && walked <= 1.5 * round).then_some(shape)
}

/// Points at even steps along the stroke.
fn even(points: &[Point], walked: f64) -> Vec<Point> {
    const COUNT: usize = 96;
    let step = walked / COUNT as f64;
    let mut out = Vec::with_capacity(COUNT + 1);
    let mut gone = 0.0;
    for s in points.windows(2) {
        let long = s[0].distance(s[1]);
        while long > 0.0 && out.len() as f64 * step <= gone + long && out.len() < COUNT {
            out.push(s[0].lerp(s[1], (out.len() as f64 * step - gone) / long));
        }
        gone += long;
    }
    out
}
