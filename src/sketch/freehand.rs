//! A freehand stroke whose width follows how hard a pen pressed, or else the speed of the hand,
//! as Excalidraw draws it (`perfect-freehand`): for a mouse, points far apart mean a fast, thin
//! stretch.
//! The outline is many small pieces that overlap, all wound the same way, so a non-zero fill
//! shows their union, also where the stroke crosses itself.

use vello_common::kurbo::{BezPath, Circle, Point, Shape as _, Vec2};

use super::TOLERANCE;

/// How far each point moves from the one before towards where it was drawn.
const STREAMLINE: f64 = 0.575;
/// How much the width follows the pressure.
const THINNING: f64 = 0.6;
/// How fast the pressure follows the speed.
const CHANGE: f64 = 0.275;
/// The gap between points, in stroke widths, that counts as full speed.
const FAST: f64 = 4.25;
/// Half width at rest is the chosen width: this over `sin(pi / 4)`.
const SIZE: f64 = std::f64::consts::SQRT_2;

/// `force`: the pen's, one for each point; anything else is not used.
pub(super) fn outline(points: &[Point], width: f64, force: &[u8]) -> BezPath {
    let force = (force.len() == points.len()).then_some(force);
    let mut path = BezPath::new();
    let Some(&first) = points.first() else { return path };
    let mut pressure = 0.5;
    let mut last: Option<(Point, f64)> = None;
    let mut smooth = first;
    for (i, &p) in points.iter().enumerate() {
        // the stroke ends exactly where the hand did
        smooth = if i + 1 == points.len() { p } else { smooth.lerp(p, STREAMLINE) };
        let gap = last.map_or(0.0, |(before, _)| before.distance(smooth));
        if let Some(force) = force {
            let now = f64::from(force[i]) / 255.0;
            // half way from the last one, against a jittery pen
            pressure = if i == 0 { now } else { (pressure + now) / 2.0 };
        } else if last.is_some() {
            let speed = (gap / (width * FAST)).min(1.0);
            pressure = (pressure + (1.0 - speed - pressure) * speed * CHANGE).min(1.0);
        }
        let share = 0.5 - THINNING * (0.5 - pressure);
        let radius = width * SIZE * (share * std::f64::consts::FRAC_PI_2).sin();
        path.extend(Circle::new(smooth, radius).path_elements(TOLERANCE));
        if let Some((before, r)) = last.filter(|_| gap > 0.0) {
            join(&mut path, before, r, smooth, radius);
        }
        last = Some((smooth, radius));
    }
    path
}

/// The piece between two dots, wound like the circles.
fn join(path: &mut BezPath, a: Point, ra: f64, b: Point, rb: f64) {
    let d = (b - a) / a.distance(b);
    let n = Vec2::new(-d.y, d.x);
    path.move_to(a - n * ra);
    path.line_to(b - n * rb);
    path.line_to(b + n * rb);
    path.line_to(a + n * ra);
    path.close_path();
}
