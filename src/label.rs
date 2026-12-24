//! The text written inside a box shape or on a line: how much room it has. In a shape it is
//! centred, wraps to that room and turns with the shape. On a line it is level, its middle on the
//! middle of the line, and the line leaves a gap for it. No `egui` here, so it can be tested on
//! its own.

use vello_common::kurbo::{self, BezPath, ParamCurve as _, ParamCurveArclen as _, PathEl, Point, Rect};

use crate::doc::{Element, Shape, VAlign};

/// Space kept between a rectangle's sides and its label, both sides together.
const PAD: f64 = 16.0;
/// A line's label wraps to this part of the line's length, or to this many letter sizes if more.
const PART: f64 = 0.7;
const LEAST: f64 = 8.0;
/// Space between a line's label and the two ends of the gap, in letter sizes.
const CLEAR: f64 = 0.2;
/// How far a length or a flattened curve may be off, in drawing units.
const NEAR: f64 = 0.01;

/// The width the label wraps to: what fits inside the outline, never less than one letter.
pub fn room(e: &Element) -> f64 {
    if e.shape.is_line() {
        let length: f64 = e.line_path().segments().map(|s| s.arclen(NEAR)).sum();
        return (length * PART).max(e.style.size * LEAST);
    }
    let width = e.rect().width();
    if e.note.is_some() {
        return (width - 2.0 * crate::note::PAD).max(16.0);
    }
    if e.shape == Shape::Frame {
        return width.max(200.0);
    }
    let room = match e.shape {
        Shape::Ellipse => width * 0.75,
        Shape::Diamond => width * 0.55,
        _ => width - PAD,
    };
    room.max(e.style.size)
}

/// Where a frame's name stands, above its top left corner.
pub fn name_area(e: &Element) -> Rect {
    let name = if e.text.is_empty() { "Frame" } else { e.text.as_str() };
    let wide = crate::text::measure(name, e.style.face, e.style.size).x.min(room(e));
    let high = e.style.size * 1.25;
    let r = e.rect();
    Rect::new(r.x0, r.y0 - high - 4.0, r.x0 + wide, r.y0)
}

/// The size the label's letters are drawn at.
pub fn size(e: &Element) -> f64 {
    crate::note::size(e)
}

/// The top left corner of a label `height` high, in the shape's upright form.
pub fn corner(e: &Element, height: f64) -> Point {
    if e.shape.is_line() {
        let middle = middle(e);
        return Point::new(middle.x - room(e) / 2.0, middle.y - height / 2.0);
    }
    let rect = e.rect();
    if e.note.is_some() {
        let (first, last) = (rect.y0 + crate::note::PAD, rect.y1 - crate::note::PAD - crate::note::footer(e.style.date_size) - height);
        let top = match e.style.valign {
            VAlign::Top => first,
            VAlign::Middle => (rect.center().y - height / 2.0).min(last).max(first),
            VAlign::Bottom => last,
        };
        return Point::new(rect.center().x - room(e) / 2.0, top);
    }
    // a frame's name stands above its top left corner
    if e.shape == Shape::Frame {
        return Point::new(rect.x0, rect.y0 - height - 4.0);
    }
    // the outline of an ellipse or diamond is further in at the top and bottom
    let inset = match e.shape {
        Shape::Ellipse => rect.height() * 0.125,
        Shape::Diamond => rect.height() * 0.225,
        _ => PAD / 2.0,
    };
    let top = match e.style.valign {
        VAlign::Top => rect.y0 + inset,
        VAlign::Middle => rect.center().y - height / 2.0,
        VAlign::Bottom => rect.y1 - inset - height,
    };
    Point::new(rect.center().x - room(e) / 2.0, top)
}

/// The outlines of the label's letters, in the shape's upright form.
pub fn outline(e: &Element) -> BezPath {
    let (face, size, width) = (e.style.face, size(e), room(e));
    let corner = |height| corner(e, height);
    crate::text::outline_wrapped(&e.text, face, size, width, e.style.align.part(e.shape), corner)
}

/// The point half way along a line.
fn middle(e: &Element) -> Point {
    let path = e.line_path();
    let mut left = path.segments().map(|s| s.arclen(NEAR)).sum::<f64>() / 2.0;
    for piece in path.segments() {
        let length = piece.arclen(NEAR);
        if left <= length && length > 0.0 {
            return piece.eval(piece.inv_arclen(left, NEAR));
        }
        left -= length;
    }
    e.from
}

/// The box a line's label takes, with the space round it.
pub fn area(e: &Element) -> Rect {
    let (face, size, width) = (e.style.face, e.style.size, room(e));
    let wide = crate::text::measure(&e.text, face, size).x.min(width);
    let high = crate::text::wrapped_height(&e.text, face, size, width);
    Rect::from_center_size(middle(e), (wide + 2.0 * CLEAR * size, high))
}

/// `path` without what lies inside `hole`, as straight pieces.
pub fn cut(path: &BezPath, hole: Rect) -> BezPath {
    let mut out = BezPath::new();
    let (mut at, mut first, mut pen) = (Point::ZERO, Point::ZERO, None);
    kurbo::flatten(path.iter(), NEAR, |step| {
        let to = match step {
            PathEl::MoveTo(p) => {
                (at, first) = (p, p);
                return;
            }
            PathEl::LineTo(p) => p,
            PathEl::ClosePath => first,
            _ => return,
        };
        for (from, end) in outside(at, to, hole).into_iter().flatten() {
            if pen != Some(from) {
                out.move_to(from);
            }
            out.line_to(end);
            pen = Some(end);
        }
        at = to;
    });
    out
}

/// The parts of the piece from `a` to `b` that are outside `hole`: before it and after it.
fn outside(a: Point, b: Point, hole: Rect) -> [Option<(Point, Point)>; 2] {
    let step = b - a;
    // the part of the way from `a` to `b` that lies inside
    let (mut enter, mut leave) = (0.0_f64, 1.0_f64);
    for (from, by, low, high) in [(a.x, step.x, hole.x0, hole.x1), (a.y, step.y, hole.y0, hole.y1)] {
        if by == 0.0 {
            if from <= low || from >= high {
                return [Some((a, b)), None];
            }
        } else {
            let (one, two) = ((low - from) / by, (high - from) / by);
            enter = enter.max(one.min(two));
            leave = leave.min(one.max(two));
        }
    }
    if enter >= leave {
        return [Some((a, b)), None];
    }
    [(enter > 0.0).then(|| (a, a.lerp(b, enter))), (leave < 1.0).then(|| (a.lerp(b, leave), b))]
}
