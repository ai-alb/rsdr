//! `Draw to shape`: which shape a freehand stroke was meant to be. A closed stroke is measured
//! against the rectangle, diamond and ellipse of its box, a triangle and a five-pointed star, an open one against a straight line
//! and an arrow drawn in one go. Nothing near enough: the stroke stays as it is. Shapes come
//! out upright, but a triangle keeps its corners. No `egui` here, so it can be tested on its own.

use std::sync::Arc;

use vello_common::kurbo::{Line, ParamCurveNearest as _, Point, Rect};

use crate::doc::{Element, Shape};
use crate::vector::{Outline, Step};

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
        e.force.clear();
        (e.shape, e.from, e.to) = (shape, from, to);
        e.mid.clear();
        e
    };
    let walked = length(&points);
    if first.distance(last) <= GAP * diagonal && walked > 1.8 * diagonal {
        return Some(match closed(&points, around, walked)? {
            Closed::Box(shape) => made(shape, around.origin(), Point::new(around.x1, around.y1)),
            Closed::Corners(corners) => polygon(stroke, &corners),
        });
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

/// What a closed stroke was meant to be.
enum Closed {
    Box(Shape),
    /// A triangle or a star: the corners in drawing order.
    Corners(Vec<Point>),
}

/// The shape whose outline the stroke keeps nearest to, if it goes about once round it.
fn closed(points: &[Point], r: Rect, walked: f64) -> Option<Closed> {
    let (w, h) = (r.width(), r.height());
    // too flat to be a shape
    if w.min(h) < 0.15 * w.max(h) {
        return None;
    }
    let (c, rx, ry) = (r.center(), w / 2.0, h / 2.0);
    let corners = [r.origin(), Point::new(r.x1, r.y0), Point::new(r.x1, r.y1), Point::new(r.x0, r.y1)];
    let middles = [Point::new(c.x, r.y0), Point::new(r.x1, c.y), Point::new(c.x, r.y1), Point::new(r.x0, c.y)];
    // along the line from the middle, near enough to the true distance
    let to_ellipse = |p: Point| {
        let t = ((p.x - c.x) / rx).hypot((p.y - c.y) / ry);
        if t == 0.0 { rx.min(ry) } else { p.distance(c) * (1.0 - 1.0 / t).abs() }
    };
    // measured at even steps, so that slow parts of the stroke do not count for more
    let samples = even(points, walked);
    let mean = |from: &dyn Fn(Point) -> f64| samples.iter().map(|&p| from(p)).sum::<f64>() / samples.len() as f64;
    let ramanujan = std::f64::consts::PI * (3.0 * (rx + ry) - ((3.0 * rx + ry) * (rx + 3.0 * ry)).sqrt());
    let mut fits = vec![
        (Closed::Box(Shape::Rectangle), mean(&|p| to_polygon(p, &corners)), 2.0 * (w + h)),
        (Closed::Box(Shape::Diamond), mean(&|p| to_polygon(p, &middles)), 4.0 * rx.hypot(ry)),
        (Closed::Box(Shape::Ellipse), mean(&to_ellipse), ramanujan),
    ];
    let three = widest_triangle(&samples);
    let off = mean(&|p| to_polygon(p, &three));
    fits.push((Closed::Corners(three.to_vec()), off, round_of(&three)));
    // a star drawn round its edge, or as one stroke crossing itself
    let outer = star(r);
    let crossed = vec![outer[0], outer[4], outer[8], outer[2], outer[6]];
    for corners in [outer.clone(), crossed] {
        // all five points have to be reached
        let reached = outer.iter().step_by(2).all(|&tip| samples.iter().any(|&p| p.distance(tip) <= 0.18 * (w + h) / 2.0));
        if reached {
            let off = mean(&|p| to_polygon(p, &corners));
            let round = round_of(&corners);
            fits.push((Closed::Corners(corners), off, round));
        }
    }
    let (shape, off, round) = fits.into_iter().min_by(|a, b| a.1.total_cmp(&b.1))?;
    (off <= NEAR * (w + h) / 2.0 && walked >= 0.75 * round && walked <= 1.5 * round).then_some(shape)
}

/// How far `p` is from the closed line through `corners`.
fn to_polygon(p: Point, corners: &[Point]) -> f64 {
    (0..corners.len()).map(|k| to_segment(p, corners[k], corners[(k + 1) % corners.len()])).fold(f64::MAX, f64::min)
}

/// The length of that line.
fn round_of(corners: &[Point]) -> f64 {
    (0..corners.len()).map(|k| corners[k].distance(corners[(k + 1) % corners.len()])).sum()
}

/// The three points of the stroke that span the most: the corners, if it is a triangle.
fn widest_triangle(points: &[Point]) -> [Point; 3] {
    let mut best = ([points.first().copied().unwrap_or(Point::ZERO); 3], 0.0);
    for (i, &a) in points.iter().enumerate() {
        for (j, &b) in points.iter().enumerate().skip(i + 1) {
            for &c in points.iter().skip(j + 1) {
                let area = (b - a).cross(c - a).abs();
                if area > best.1 {
                    best = ([a, b, c], area);
                }
            }
        }
    }
    best.0
}

/// An upright five-pointed star filling `r`: ten corners, the top one first.
fn star(r: Rect) -> Vec<Point> {
    let at = |k: usize| {
        let angle = (36.0 * k as f64 - 90.0).to_radians();
        let out = if k % 2 == 0 { 1.0 } else { 0.382 };
        (out * angle.cos(), out * angle.sin())
    };
    let (right, bottom) = (18.0_f64.to_radians().cos(), 36.0_f64.to_radians().cos());
    (0..10)
        .map(|k| {
            let (x, y) = at(k);
            Point::new(r.x0 + (x + right) / (2.0 * right) * r.width(), r.y0 + (y + 1.0) / (1.0 + bottom) * r.height())
        })
        .collect()
}

/// A path element with these corners, keeping the settings of the stroke.
fn polygon(stroke: &Element, corners: &[Point]) -> Element {
    let around = corners.iter().fold(Rect::from_points(corners[0], corners[0]), |r, &p| r.union_pt(p));
    let part = |p: Point| [((p.x - around.x0) / around.width().max(1e-6)) as f32, ((p.y - around.y0) / around.height().max(1e-6)) as f32];
    let mut steps: Vec<Step> = corners.iter().enumerate().map(|(k, &p)| if k == 0 { Step::Move(part(p)) } else { Step::Line(part(p)) }).collect();
    steps.push(Step::Close);
    let mut e = stroke.clone();
    e.force.clear();
    (e.shape, e.from, e.to) = (Shape::Path, around.origin(), Point::new(around.x1, around.y1));
    e.mid.clear();
    e.outline = Some(Arc::new(Outline { steps, fill: None, even_odd: false, stroke: None }));
    e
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
