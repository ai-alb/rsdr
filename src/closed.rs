//! Lines and freehand strokes that end where they began: their fill, and what is inside them.

use vello_common::kurbo::{self, BezPath, PathEl, Point, Shape as _};

use crate::doc::{Element, Fill, Shape};
use crate::shapes::{Item, Paint, Rng};

/// How far a flattened curve may stray, in drawing units.
const NEAR: f64 = 0.1;

/// The closed outline of a loop, without any wobble or turn.
fn outline(e: &Element) -> BezPath {
    let mut path = if e.shape == Shape::Line {
        e.line_path()
    } else {
        let points = e.points();
        let mut path = BezPath::new();
        path.move_to(points[0]);
        points[1..].iter().for_each(|&p| path.line_to(p));
        path
    };
    path.close_path();
    path
}

/// The corners of the outline once its curves are cut into straight pieces.
fn ring(path: &BezPath) -> Vec<Point> {
    let mut ring = Vec::new();
    kurbo::flatten(path.iter(), NEAR, |step| {
        if let PathEl::MoveTo(p) | PathEl::LineTo(p) = step {
            ring.push(p);
        }
    });
    ring
}

/// Every side of the ring, the last one back to the first corner.
fn sides(ring: &[Point]) -> impl Iterator<Item = (Point, Point)> + '_ {
    ring.iter().copied().zip(ring.iter().copied().cycle().skip(1))
}

/// Whether `p` (not turned) lies inside the loop. Where it crosses itself, every other part is in.
pub fn holds(e: &Element, p: Point) -> bool {
    let ring = ring(&outline(e));
    let crossed = sides(&ring)
        .filter(|(a, b)| (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x))
        .count();
    crossed % 2 == 1
}

/// The background of a loop: one colour, or 45 degree lines like a box has.
pub fn fill(e: &Element, rng: &mut Rng) -> Item {
    let style = e.style;
    let path = outline(e);
    if style.fill == Fill::Solid {
        return Item { path, paint: Paint::Fill, color: style.fill_color };
    }
    let r = path.bounding_box();
    let ring = ring(&path);
    let gap = (style.width * 3.0 + 4.0).max(7.0).max((r.width() + r.height()) / 1500.0);
    let wobble = style.look.amount() / 2.0;
    let mut lines = BezPath::new();
    // each hachure line is all points with the same x + y
    let mut at = r.x0 + r.y0 + gap / 2.0;
    while at < r.x1 + r.y1 {
        let sum = at + rng.jitter(wobble);
        let mut cuts: Vec<f64> = sides(&ring)
            .filter_map(|(a, b)| {
                let (from, to) = (a.x + a.y - sum, b.x + b.y - sum);
                ((from > 0.0) != (to > 0.0)).then(|| a.x + (b.x - a.x) * from / (from - to))
            })
            .collect();
        cuts.sort_by(f64::total_cmp);
        for pair in cuts.chunks_exact(2) {
            lines.move_to(Point::new(pair[0], sum - pair[0]));
            lines.line_to(Point::new(pair[1], sum - pair[1]));
        }
        at += gap;
    }
    Item { path: lines, paint: Paint::Stroke((style.width * 0.9).max(1.4)), color: style.fill_color }
}
