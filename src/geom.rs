//! Where elements are: boxes around them and what the pointer is on.
//! No `egui` here, so it can be tested on its own.

use std::sync::Arc;

use vello_common::kurbo::{ParamCurveNearest as _, Point, Rect};

use crate::doc::{Element, Fill, Shape};

/// The corners of the element's box as drawn: top left, top right, bottom right, bottom left
/// (before the turn).
pub fn corners(r: Rect) -> [Point; 4] {
    [Point::new(r.x0, r.y0), Point::new(r.x1, r.y0), Point::new(r.x1, r.y1), Point::new(r.x0, r.y1)]
}

/// The upright box around the element's geometry, turn included, line width not.
pub fn bounds(e: &Element) -> Rect {
    let r = e.extent();
    if e.angle == 0.0 {
        return r;
    }
    let turn = e.turn();
    let [a, b, c, d] = corners(r).map(|p| turn * p);
    Rect::from_points(a, b).union_pt(c).union_pt(d)
}

/// The box around all of `elements`. `None`: there are none.
pub fn group<'a>(elements: impl IntoIterator<Item = &'a Arc<Element>>) -> Option<Rect> {
    elements.into_iter().map(|e| bounds(e)).reduce(|all, r| all.union(r))
}

fn to_segment(p: Point, a: Point, b: Point) -> f64 {
    let d = b - a;
    let length = d.hypot2();
    let t = if length > 0.0 { ((p - a).dot(d) / length).clamp(0.0, 1.0) } else { 0.0 };
    (p - (a + d * t)).hypot()
}

/// Whether `p` is inside a convex polygon whose corners go clockwise on screen.
fn inside(p: Point, poly: &[Point; 4]) -> bool {
    (0..4).all(|k| (poly[(k + 1) % 4] - poly[k]).cross(p - poly[k]) >= 0.0)
}

/// Whether `p` is on the element, give or take `tolerance` drawing units. An unfilled shape is
/// only hit on its outline, so what lies inside it can still be picked.
pub fn hit(e: &Element, p: Point, tolerance: f64) -> bool {
    let reach = tolerance + e.style.width / 2.0;
    if e.shape.is_line() {
        if !e.text.is_empty() && crate::label::area(e).contains(p) {
            return true;
        }
        if e.style.fill != Fill::None && e.loops() && crate::closed::holds(e, p) {
            return true;
        }
        if e.mid.is_empty() {
            return to_segment(p, e.from, e.to) <= reach;
        }
        return e.line_path().segments().any(|s| s.nearest(p, 0.01).distance_sq <= reach * reach);
    }
    let p = if e.angle == 0.0 { p } else { e.turn().inverse() * p };
    if e.shape == Shape::Pen {
        if e.style.fill != Fill::None && e.loops() && crate::closed::holds(e, p) {
            return true;
        }
        if e.mid.is_empty() {
            return to_segment(p, e.from, e.to) <= reach;
        }
        return e.points().windows(2).any(|s| to_segment(p, s[0], s[1]) <= reach);
    }
    // a frame is picked by its name too
    if e.shape == Shape::Frame && crate::label::name_area(e).contains(p) {
        return true;
    }
    let r = e.rect();
    // text is picked anywhere in its box, also between the letters; so is a picture
    if matches!(e.shape, Shape::Text | Shape::Image | Shape::Path) {
        return r.inflate(tolerance, tolerance).contains(p);
    }
    let filled = e.style.fill != Fill::None;
    let c = r.center();
    let poly = match e.shape {
        Shape::Diamond => [Point::new(c.x, r.y0), Point::new(r.x1, c.y), Point::new(c.x, r.y1), Point::new(r.x0, c.y)],
        Shape::Ellipse => {
            let (rx, ry) = ((r.width() / 2.0).max(0.5), (r.height() / 2.0).max(0.5));
            let d = ((p.x - c.x) / rx).hypot((p.y - c.y) / ry);
            return (filled && d <= 1.0) || (d - 1.0).abs() * rx.min(ry) <= reach;
        }
        _ => corners(r),
    };
    // a box without area has no inside
    (filled && r.area() > 0.0 && inside(p, &poly)) || (0..4).any(|k| to_segment(p, poly[k], poly[(k + 1) % 4]) <= reach)
}

/// The topmost element under `p` that is not locked.
pub fn pick(elements: &[Arc<Element>], p: Point, tolerance: f64) -> Option<u64> {
    elements.iter().rev().find(|e| !e.locked && hit(e, p, tolerance) && crate::frames::shows(elements, e, p)).map(|e| e.id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::Style;

    fn made(shape: Shape, fill: Fill, angle: f64) -> Element {
        let style = Style { fill, ..Style::default() };
        Element { id: 1, shape, from: Point::ZERO, to: Point::new(100.0, 40.0), mid: Vec::new(), angle, style, seed: 1, text: String::new(), bind: [None; 2], pins: Vec::new(), picture: None, mirror: [false; 2], link: String::new(), groups: Vec::new(), locked: false, note: None, crop: None, frame: None, outline: None, wrap: None, force: Vec::new() }
    }

    #[test]
    fn outlines_and_insides() {
        for shape in [Shape::Rectangle, Shape::Diamond, Shape::Ellipse] {
            let middle = Point::new(50.0, 20.0);
            assert!(!hit(&made(shape, Fill::None, 0.0), middle, 4.0), "{shape:?}");
            assert!(hit(&made(shape, Fill::Solid, 0.0), middle, 4.0), "{shape:?}");
            assert!(hit(&made(shape, Fill::None, 0.0), Point::new(50.0, -3.0), 4.0), "{shape:?}");
            assert!(!hit(&made(shape, Fill::Solid, 0.0), Point::new(50.0, -20.0), 4.0), "{shape:?}");
        }
        assert!(hit(&made(Shape::Line, Fill::None, 0.0), Point::new(50.0, 20.0), 1.0));
    }

    #[test]
    fn a_turned_shape_is_hit_where_it_is_drawn() {
        let e = made(Shape::Rectangle, Fill::None, std::f64::consts::FRAC_PI_2);
        // 100 x 40 about (50, 20) turned upright: 40 x 100
        let b = bounds(&e);
        assert!((b.x0 - 30.0).abs() < 1e-9 && (b.y0 + 30.0).abs() < 1e-9 && (b.x1 - 70.0).abs() < 1e-9 && (b.y1 - 70.0).abs() < 1e-9);
        assert!(hit(&e, Point::new(30.0, 20.0), 1.0));
        assert!(!hit(&e, Point::new(0.0, 20.0), 1.0));
    }
}
