//! A diamond with rounded corners, as Excalidraw draws it: each corner is a curve from a quarter
//! of the way along one side to a quarter of the way along the next, pulled to the sharp point.

use vello_common::kurbo::{BezPath, CubicBez, ParamCurve, Point, Rect};

use super::{line, CORNER_STEPS};
use crate::shapes::Rng;

/// How far along a side a corner starts.
const PART: f64 = 0.25;

/// Each corner as the point it starts at, the sharp point and the point it ends at: top, right,
/// bottom, left.
fn corners(r: Rect) -> [(Point, Point, Point); 4] {
    let c = r.center();
    let sharp = [Point::new(c.x, r.y0), Point::new(r.x1, c.y), Point::new(c.x, r.y1), Point::new(r.x0, c.y)];
    std::array::from_fn(|k| (sharp[k].lerp(sharp[(k + 3) % 4], PART), sharp[k], sharp[k].lerp(sharp[(k + 1) % 4], PART)))
}

/// The outline as a convex polygon.
pub(super) fn polygon(r: Rect) -> Vec<Point> {
    let mut points = Vec::with_capacity(4 * (CORNER_STEPS + 1));
    for (from, sharp, to) in corners(r) {
        let curve = CubicBez::new(from, sharp, sharp, to);
        points.extend((0..=CORNER_STEPS).map(|k| curve.eval(k as f64 / CORNER_STEPS as f64)));
    }
    points
}

/// The clean outline, with true curves.
pub(super) fn true_curves(r: Rect) -> BezPath {
    let mut path = BezPath::new();
    for (k, (from, sharp, to)) in corners(r).into_iter().enumerate() {
        if k == 0 {
            path.move_to(from);
        } else {
            path.line_to(from);
        }
        path.curve_to(sharp, sharp, to);
    }
    path.close_path();
    path
}

/// The hand-drawn outline: two passes round each corner and bowed sides.
pub(super) fn outline(path: &mut BezPath, r: Rect, amount: f64, rng: &mut Rng) {
    let all = corners(r);
    let m = (amount * 1.3).min((r.width().min(r.height()) / 24.0).max(0.3));
    for k in 0..4 {
        let (from, sharp, to) = all[k];
        for _ in 0..2 {
            path.move_to(rng.near(from, m));
            let control = rng.near(sharp, m * 0.6);
            path.curve_to(control, control, rng.near(to, m));
        }
        line(path, to, all[(k + 1) % 4].0, amount, 2, rng);
    }
}
