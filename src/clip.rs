//! Cut a path down to what matters for one view, so a huge path does not fill the renderer's
//! buffers with work that is off screen. Both functions look at the box around a segment's
//! points, which holds the whole curve. No `egui` here, so it can be tested on its own.

use vello_common::kurbo::{BezPath, CubicBez, PathEl, PathSeg, Point, QuadBez, Rect};

/// Which sides of `area` the whole segment is beyond. 0: it may be visible.
fn outside(seg: &PathSeg, area: Rect) -> u8 {
    let b = match *seg {
        PathSeg::Line(l) => Rect::from_points(l.p0, l.p1),
        PathSeg::Quad(q) => Rect::from_points(q.p0, q.p1).union_pt(q.p2),
        PathSeg::Cubic(c) => Rect::from_points(c.p0, c.p1).union_pt(c.p2).union_pt(c.p3),
    };
    u8::from(b.x1 < area.x0) | u8::from(b.x0 > area.x1) << 1 | u8::from(b.y1 < area.y0) << 2 | u8::from(b.y0 > area.y1) << 3
}

struct Subpath {
    start: Point,
    segments: Vec<PathSeg>,
    closed: bool,
}

/// Call `each` for every subpath that has segments. `closed` = it ends in `ClosePath`,
/// and then the closing line is one of the segments.
fn subpaths(path: &BezPath, mut each: impl FnMut(&Subpath)) {
    let mut sub = Subpath { start: Point::ZERO, segments: Vec::new(), closed: false };
    let mut at = Point::ZERO;
    let mut flush = |sub: &mut Subpath| {
        if !sub.segments.is_empty() {
            each(sub);
        }
        sub.segments.clear();
        sub.closed = false;
    };
    for el in path.elements() {
        match *el {
            PathEl::MoveTo(p) => {
                flush(&mut sub);
                sub.start = p;
                at = p;
            }
            PathEl::LineTo(p) => {
                sub.segments.push(PathSeg::Line((at, p).into()));
                at = p;
            }
            PathEl::QuadTo(a, p) => {
                sub.segments.push(PathSeg::Quad(QuadBez::new(at, a, p)));
                at = p;
            }
            PathEl::CurveTo(a, b, p) => {
                sub.segments.push(PathSeg::Cubic(CubicBez::new(at, a, b, p)));
                at = p;
            }
            PathEl::ClosePath => {
                if at != sub.start {
                    sub.segments.push(PathSeg::Line((at, sub.start).into()));
                }
                sub.closed = true;
                flush(&mut sub);
                at = sub.start;
            }
        }
    }
    flush(&mut sub);
}

fn push(path: &mut BezPath, seg: &PathSeg) {
    match *seg {
        PathSeg::Line(l) => path.line_to(l.p1),
        PathSeg::Quad(q) => path.quad_to(q.p1, q.p2),
        PathSeg::Cubic(c) => path.curve_to(c.p1, c.p2, c.p3),
    }
}

/// For a fill: the winding number of every point inside `area` stays the same. A run of
/// segments beyond one side of `area` becomes one straight line, and a subpath wholly
/// beyond one side is dropped.
pub fn fill(path: &BezPath, area: Rect) -> BezPath {
    let mut out = BezPath::new();
    subpaths(path, |sub| {
        let end = sub.segments.last().map_or(sub.start, end_of);
        // a fill closes every subpath, written or not
        let closing = (end != sub.start).then(|| PathSeg::Line((end, sub.start).into()));
        let all = || sub.segments.iter().chain(closing.as_ref());
        if all().fold(0b1111, |sides, s| sides & outside(s, area)) != 0 {
            return;
        }
        out.move_to(sub.start);
        // the sides the current run is beyond, and where it ends
        let mut run: Option<(u8, Point)> = None;
        for seg in all() {
            let sides = outside(seg, area);
            if let Some((shared, at)) = run {
                if shared & sides != 0 {
                    run = Some((shared & sides, end_of(seg)));
                    continue;
                }
                out.line_to(at);
                run = None;
            }
            if sides == 0 {
                push(&mut out, seg);
            } else {
                run = Some((sides, end_of(seg)));
            }
        }
        if let Some((_, at)) = run {
            out.line_to(at);
        }
        out.close_path();
    });
    out
}

/// For a stroke: segments that cannot be seen are left out. `area` must already be larger
/// than the view by the reach of the line width. Cut ends therefore lie out of sight, and
/// with round caps and joins a subpath reopened at its start looks the same.
pub fn stroke(path: &BezPath, area: Rect) -> BezPath {
    let mut out = BezPath::new();
    subpaths(path, |sub| {
        let whole = sub.segments.iter().all(|s| outside(s, area) == 0);
        let mut drawing = false;
        for seg in &sub.segments {
            if outside(seg, area) != 0 {
                drawing = false;
                continue;
            }
            if !drawing {
                out.move_to(start_of(seg));
                drawing = true;
            }
            push(&mut out, seg);
        }
        if whole && sub.closed {
            out.close_path();
        }
    });
    out
}

fn start_of(seg: &PathSeg) -> Point {
    match *seg {
        PathSeg::Line(l) => l.p0,
        PathSeg::Quad(q) => q.p0,
        PathSeg::Cubic(c) => c.p0,
    }
}

fn end_of(seg: &PathSeg) -> Point {
    match *seg {
        PathSeg::Line(l) => l.p1,
        PathSeg::Quad(q) => q.p2,
        PathSeg::Cubic(c) => c.p3,
    }
}
