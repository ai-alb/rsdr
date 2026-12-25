//! What is drawn for each element of the drawing: outline, fill, hachure, arrowhead, and the
//! hand-drawn wobble. No `egui` here, so it can be tested on its own.
//! Over 500 lines: a third of it is tests of the functions here.

mod diamond;
mod freehand;
use vello_common::kurbo::{self, BezPath, Ellipse, Point, Rect, Shape as _, Vec2};

use crate::doc::{self, Dash, Element, Fill, Head, LineShape, Shape};
use crate::shapes::{self, Item, Paint, Rng};

/// How far a flattened curve may stray, in drawing units.
const TOLERANCE: f64 = 0.001;
/// Steps of one rounded corner in the polygon that hachure and the hand-drawn look use. A clean
/// outline and a solid fill are true curves, or the steps show when zoomed in.
const CORNER_STEPS: usize = 24;
/// Angle between an open arrowhead's side and the shaft, in radians.
const HEAD_ANGLE: f64 = 0.45;
/// The same for a triangle.
const TRIANGLE_ANGLE: f64 = 0.4;
/// An element with this many path segments is cut to the view before drawing. Set high, because
/// a cut element is encoded anew for every frame.
const BIG: usize = 100_000;

pub fn element(e: &Element) -> shapes::Element {
    build(e, true)
}

/// A shape or line without the letters of its label, which are written apart. A line keeps the
/// gap for them.
pub fn without_letters(e: &Element) -> shapes::Element {
    build(e, false)
}

fn build(e: &Element, letters: bool) -> shapes::Element {
    if let Some(picture) = &e.picture {
        return shapes::Element::framed(picture.clone(), e.rect(), e.turn(), e.mirror, e.style.opacity, crate::crop::window(e));
    }
    if let Some(path) = &e.outline {
        return outlined(e, path);
    }
    let style = e.style;
    let amount = style.look.amount();
    // separate generators, so a changing number of hachure lines does not reshuffle the outline
    let mut rng = Rng::new(e.seed);
    let mut fill_rng = Rng::new(e.seed ^ 0x5EED);
    let mut items = Vec::new();
    let mut outline = BezPath::new();
    // under the line or stroke, whichever way that is drawn
    if style.fill != Fill::None && e.loops() {
        items.push(crate::closed::fill(e, &mut fill_rng));
    }
    if e.shape == Shape::Text {
        let (at, part) = (e.rect().origin(), style.align.part(e.shape));
        let letters = match e.wrap {
            Some(width) => crate::text::outline_wrapped(&e.text, style.face, style.size, width, part, |_| at),
            None => crate::text::outline(&e.text, style.face, style.size, at, part),
        };
        items.push(Item { path: letters, paint: Paint::Solid, color: style.stroke });
    } else if e.shape == Shape::Pen && style.pressure && style.dash == Dash::Solid {
        let path = freehand::outline(&e.points(), style.width, &e.force);
        items.push(Item { path, paint: Paint::Solid, color: style.stroke });
    } else if e.shape == Shape::Pen {
        stroke(&mut outline, &e.points());
        outline = dashed(outline, style.dash, style.width);
    } else if e.shape.is_line() {
        let arrow = e.shape == Shape::Arrow;
        let (tail, tip) = if arrow { (style.tail, style.head) } else { (Head::None, Head::None) };
        let mut points = e.points();
        let last = points.len() - 1;
        let curved = style.line == LineShape::Curved && last > 1;
        let length: f64 = points.windows(2).map(|p| p[0].distance(p[1])).sum();
        let size = (style.width * 4.0 + 8.0).max(12.0).min(length * 0.5);
        // which way the line runs where it starts and where it ends
        let along = |a: Point, b: Point| {
            let d = b - a;
            if d.hypot() > 0.0 { d / d.hypot() } else { Vec2::new(1.0, 0.0) }
        };
        let pieces = curved.then(|| doc::curves(&points));
        let (start, end) = match &pieces {
            Some(c) => (along(c[0].p0, c[0].p1), along(c[last - 1].p2, c[last - 1].p3)),
            None => (along(points[0], points[1]), along(points[last - 1], points[last])),
        };
        // the shaft stops at the back of a hollow head instead of running through it
        points[0] += start * (head_back(tail) * size);
        points[last] = points[last] - end * (head_back(tip) * size);
        if curved {
            curved_line(&mut outline, &points, amount, &mut rng);
        } else {
            for pair in points.windows(2) {
                line(&mut outline, pair[0], pair[1], amount, 2, &mut rng);
            }
        }
        outline = dashed(outline, style.dash, style.width);
        // the line stops short of its label
        if !e.text.is_empty() {
            outline = crate::label::cut(&outline, crate::label::area(e));
        }
        // the heads are never broken up
        let mut solid = BezPath::new();
        head(&mut outline, &mut solid, tip, e.to, end, size, amount, &mut rng);
        head(&mut outline, &mut solid, tail, e.from, -start, size, amount, &mut rng);
        if !solid.elements().is_empty() {
            items.push(Item { path: solid, paint: Paint::Solid, color: style.stroke });
        }
    } else {
        let r = e.rect();
        let radius = match (style.round && e.shape == Shape::Rectangle, e.note) {
            (false, _) => 0.0,
            (true, Some(_)) => crate::note::corner_radius(r),
            (true, None) => corner_radius(r),
        };
        let soft = style.round && e.shape == Shape::Diamond;
        let corners = polygon(e.shape, r).map(|c| if radius > 0.0 { rounded(r, radius) } else if soft { diamond::polygon(r) } else { c.to_vec() });
        let curves = if radius > 0.0 { Some(true_curves(r, radius)) } else if soft { Some(diamond::true_curves(r)) } else { None };
        if e.note.is_some() {
            // paper on its shadow; a note has no outline
            let mut path = BezPath::new();
            match (&curves, &corners) {
                (Some(c), _) => path = c.clone(),
                (None, Some(c)) => polyline(&mut path, c),
                (None, None) => {}
            }
            let mut shadow = path.clone();
            shadow.apply_affine(vello_common::kurbo::Affine::translate((crate::note::SHADOW, crate::note::SHADOW)));
            items.push(Item { path: shadow, paint: Paint::Shade, color: crate::note::SHADE });
            items.push(Item { path, paint: Paint::Paper, color: style.fill_color });
        } else if style.fill != Fill::None {
            items.push(fill(e, r, corners.as_deref(), curves.as_ref(), &mut fill_rng));
        }
        match &corners {
            _ if e.note.is_some() => {}
            Some(_) if amount == 0.0 && curves.is_some() => outline.extend(curves.iter().flat_map(|c| c.elements().iter().copied())),
            Some(c) if amount == 0.0 => polyline(&mut outline, c),
            Some(_) if radius > 0.0 => rounded_outline(&mut outline, r, radius, amount, &mut rng),
            Some(_) if soft => diamond::outline(&mut outline, r, amount, &mut rng),
            Some(c) => {
                for k in 0..c.len() {
                    line(&mut outline, c[k], c[(k + 1) % c.len()], amount, 2, &mut rng);
                }
            }
            None => ellipse(&mut outline, r, amount, &mut rng),
        }
        outline = dashed(outline, style.dash, style.width);
    }
    items.push(Item { path: outline, paint: Paint::Stroke(style.width), color: style.stroke });
    if e.shape == Shape::Frame && e.text.is_empty() {
        // a frame without a name of its own still says what it is
        let at = e.rect().origin() - Vec2::new(0.0, style.size * 1.25 + 4.0);
        items.push(Item { path: crate::text::outline("Frame", style.face, style.size, at, 0.0), paint: Paint::Solid, color: style.stroke });
    }
    if let Some(path) = crate::note::date_path(e) {
        items.push(Item { path, paint: Paint::Solid, color: e.ink() });
    }
    if letters && (e.shape.is_box() || e.shape.is_line()) && !e.text.is_empty() {
        items.push(Item { path: crate::label::outline(e), paint: e.under_letters().map_or(Paint::Solid, Paint::Label), color: e.ink() });
    }
    // a shape too small for any hachure line has an empty path, whose box would be at the origin
    items.retain(|i| !i.path.elements().is_empty());
    if e.angle != 0.0 {
        let turn = e.turn();
        items.iter_mut().for_each(|i| i.path.apply_affine(turn));
    }
    let margin = style.width + 2.0;
    let bounds = items.iter().map(|i| i.path.bounding_box()).reduce(|a, b| a.union(b)).unwrap_or_else(|| e.rect());
    let big = items.iter().map(|i| i.path.elements().len()).sum::<usize>() >= BIG;
    let mut made = shapes::Element::new(bounds.inflate(margin, margin), items, big);
    made.alpha = f32::from(style.opacity.min(100)) / 100.0;
    made
}

/// A path from an SVG: its fill, then its outline, if it has a width.
fn outlined(e: &Element, outline: &crate::vector::Outline) -> shapes::Element {
    let style = e.style;
    let mut path = outline.in_box(e.rect(), e.mirror);
    if e.angle != 0.0 {
        path.apply_affine(e.turn());
    }
    let bounds = path.bounding_box();
    let mut items = Vec::new();
    if style.fill != Fill::None {
        items.push(Item { path: path.clone(), paint: Paint::Fill, color: style.fill_color });
    }
    if style.width > 0.0 {
        items.push(Item { path: dashed(path, style.dash, style.width), paint: Paint::Stroke(style.width), color: style.stroke });
    }
    let big = items.iter().map(|i| i.path.elements().len()).sum::<usize>() >= BIG;
    let margin = style.width + 2.0;
    let mut made = shapes::Element::new(bounds.inflate(margin, margin), items, big);
    made.alpha = f32::from(style.opacity.min(100)) / 100.0;
    made
}

fn corner_radius(r: Rect) -> f64 {
    (r.width().min(r.height()) / 4.0).min(32.0)
}

/// The middles of the four corner circles, each with the angle its quarter starts at: clockwise
/// on screen from the top left.
fn quarters(r: Rect, radius: f64) -> [(Point, f64); 4] {
    let i = r.inflate(-radius, -radius);
    let quarter = std::f64::consts::FRAC_PI_2;
    [
        (Point::new(i.x0, i.y0), 2.0 * quarter),
        (Point::new(i.x1, i.y0), 3.0 * quarter),
        (Point::new(i.x1, i.y1), 0.0),
        (Point::new(i.x0, i.y1), quarter),
    ]
}

/// A rounded rectangle as a convex polygon.
fn rounded(r: Rect, radius: f64) -> Vec<Point> {
    let mut points = Vec::with_capacity(4 * (CORNER_STEPS + 1));
    for (middle, from) in quarters(r, radius) {
        for k in 0..=CORNER_STEPS {
            let angle = from + std::f64::consts::FRAC_PI_2 * k as f64 / CORNER_STEPS as f64;
            points.push(middle + Vec2::from_angle(angle) * radius);
        }
    }
    points
}

/// A rounded rectangle with true quarter circles.
fn true_curves(r: Rect, radius: f64) -> BezPath {
    let mut path = BezPath::new();
    for (k, (middle, from)) in quarters(r, radius).into_iter().enumerate() {
        let start = middle + Vec2::from_angle(from) * radius;
        if k == 0 {
            path.move_to(start);
        } else {
            path.line_to(start);
        }
        let arc = kurbo::Arc::new(middle, (radius, radius), from, std::f64::consts::FRAC_PI_2, 0.0);
        arc.to_cubic_beziers(TOLERANCE, |a, b, c| path.curve_to(a, b, c));
    }
    path.close_path();
    path
}

/// The hand-drawn outline of a rounded rectangle: bowed sides and two passes round each corner.
fn rounded_outline(path: &mut BezPath, r: Rect, radius: f64, amount: f64, rng: &mut Rng) {
    let q = quarters(r, radius);
    let ends = q.map(|(middle, from)| {
        let at = |angle: f64| middle + Vec2::from_angle(angle) * radius;
        (at(from), at(from + std::f64::consts::FRAC_PI_2))
    });
    // where the two sides of a corner would meet
    let sharp = [Point::new(r.x0, r.y0), Point::new(r.x1, r.y0), Point::new(r.x1, r.y1), Point::new(r.x0, r.y1)];
    let m = (amount * 1.3).min((radius / 6.0).max(0.3));
    for k in 0..4 {
        let (start, end) = ends[k];
        for _ in 0..2 {
            path.move_to(rng.near(start, m));
            let control = rng.near(sharp[k].lerp(q[k].0, 0.1), m * 0.6);
            path.quad_to(control, rng.near(end, m));
        }
        line(path, end, ends[(k + 1) % 4].0, amount, 2, rng);
    }
}

/// Break a path into dashes or dots.
fn dashed(path: BezPath, dash: Dash, width: f64) -> BezPath {
    let pattern = match dash {
        Dash::Solid => return path,
        Dash::Dashed => [width * 4.0 + 5.0, width * 3.0 + 4.0],
        Dash::Dotted => [0.1, width * 2.5 + 3.0],
    };
    // a huge shape gets longer dashes instead of millions of them
    let around = path.bounding_box();
    let longest = (around.width() + around.height()) / 1500.0;
    let stretch = (longest / (pattern[0] + pattern[1])).max(1.0);
    let pattern = pattern.map(|v| v * stretch);
    kurbo::dash(path.elements().iter().copied(), 0.0, &pattern).collect()
}

/// The corners of a straight-sided shape. `None`: an ellipse.
fn polygon(shape: Shape, r: Rect) -> Option<[Point; 4]> {
    let c = r.center();
    match shape {
        Shape::Rectangle | Shape::Frame => Some([Point::new(r.x0, r.y0), Point::new(r.x1, r.y0), Point::new(r.x1, r.y1), Point::new(r.x0, r.y1)]),
        Shape::Diamond => Some([Point::new(c.x, r.y0), Point::new(r.x1, c.y), Point::new(c.x, r.y1), Point::new(r.x0, c.y)]),
        _ => None,
    }
}

fn polyline(path: &mut BezPath, corners: &[Point]) {
    path.move_to(corners[0]);
    for &p in &corners[1..] {
        path.line_to(p);
    }
    path.close_path();
}

fn round(r: Rect) -> Ellipse {
    Ellipse::new(r.center(), (r.width().max(0.02) / 2.0, r.height().max(0.02) / 2.0), 0.0)
}

fn fill(e: &Element, r: Rect, corners: Option<&[Point]>, curves: Option<&BezPath>, rng: &mut Rng) -> Item {
    let style = e.style;
    if style.fill == Fill::Solid {
        let mut path = BezPath::new();
        match (curves, corners) {
            (Some(c), _) => path = c.clone(),
            (None, Some(c)) => polyline(&mut path, c),
            (None, None) => path = round(r).to_path(TOLERANCE),
        }
        return Item { path, paint: Paint::Fill, color: style.fill_color };
    }
    // 45 degree lines, each cut to the shape
    let (w, h) = (r.width(), r.height());
    let gap = (style.width * 3.0 + 4.0).max(7.0).max((w + 2.0 * h) / 3000.0);
    let wobble = style.look.amount() / 2.0;
    let mut path = BezPath::new();
    let mut d = -h;
    while d < w + h {
        let x = r.x0 + d + rng.jitter(wobble);
        let (a, b) = (Point::new(x, r.y1), Point::new(x + h, r.y0));
        let span = match corners {
            Some(c) => cut_to_polygon(a, b, c),
            None => cut_to_ellipse(a, b, r),
        };
        if let Some((t0, t1)) = span {
            path.move_to(a.lerp(b, t0));
            path.line_to(a.lerp(b, t1));
        }
        d += gap;
    }
    Item { path, paint: Paint::Stroke((style.width * 0.9).max(1.4)), color: style.fill_color }
}

/// The part of `a`..`b` (as 0..1) inside a convex polygon whose corners go clockwise on screen.
fn cut_to_polygon(a: Point, b: Point, corners: &[Point]) -> Option<(f64, f64)> {
    let (mut t0, mut t1) = (0.0_f64, 1.0_f64);
    let d = b - a;
    for k in 0..corners.len() {
        let edge = corners[(k + 1) % corners.len()] - corners[k];
        // positive on the inner side
        let at = edge.cross(a - corners[k]);
        let change = edge.cross(d);
        if change == 0.0 {
            if at < 0.0 {
                return None;
            }
        } else if change > 0.0 {
            t0 = t0.max(-at / change);
        } else {
            t1 = t1.min(-at / change);
        }
    }
    (t0 < t1).then_some((t0, t1))
}

fn cut_to_ellipse(a: Point, b: Point, r: Rect) -> Option<(f64, f64)> {
    let (c, rx, ry) = (r.center(), r.width().max(0.02) / 2.0, r.height().max(0.02) / 2.0);
    // in the space where the ellipse is the unit circle
    let p = Vec2::new((a.x - c.x) / rx, (a.y - c.y) / ry);
    let d = Vec2::new((b.x - a.x) / rx, (b.y - a.y) / ry);
    let (qa, qb, qc) = (d.dot(d), 2.0 * p.dot(d), p.dot(p) - 1.0);
    let disc = qb * qb - 4.0 * qa * qc;
    if qa <= 0.0 || disc <= 0.0 {
        return None;
    }
    let (t0, t1) = (((-qb - disc.sqrt()) / (2.0 * qa)).max(0.0), ((-qb + disc.sqrt()) / (2.0 * qa)).min(1.0));
    (t0 < t1).then_some((t0, t1))
}

/// A straight line, or `passes` slightly bowed strokes over it when hand-drawn.
fn line(path: &mut BezPath, a: Point, b: Point, amount: f64, passes: usize, rng: &mut Rng) {
    if amount == 0.0 {
        path.move_to(a);
        path.line_to(b);
        return;
    }
    let d = b - a;
    let len = d.hypot();
    let m = (amount * 1.3).min((len / 14.0).max(0.3));
    let normal = if len > 0.0 { Vec2::new(-d.y, d.x) / len } else { Vec2::ZERO };
    for _ in 0..passes {
        let bow = normal * rng.jitter(m * 1.4);
        let start = rng.near(a, m);
        let c1 = rng.near(a + d * 0.33 + bow, m * 0.6);
        let c2 = rng.near(a + d * 0.66 + bow, m * 0.6);
        path.move_to(start);
        path.curve_to(c1, c2, rng.near(b, m));
    }
}

fn ellipse(path: &mut BezPath, r: Rect, amount: f64, rng: &mut Rng) {
    if amount == 0.0 {
        path.extend(round(r).path_elements(TOLERANCE));
        // `kurbo` leaves it open: two line ends would lie on each other and show as a nub
        path.close_path();
        return;
    }
    let (c, rx, ry) = (r.center(), r.width().max(0.02) / 2.0, r.height().max(0.02) / 2.0);
    let m = (amount * 1.2).min((rx.min(ry) / 8.0).max(0.3));
    let n = (((rx + ry) / 7.0).round() + 12.0).clamp(14.0, 44.0) as usize;
    for _ in 0..2 {
        let from = rng.unit() * std::f64::consts::TAU;
        // a little more than one turn, so the ends overlap like a pen stroke
        let sweep = std::f64::consts::TAU + 0.12 + rng.unit() * 0.2;
        let points: Vec<Point> = (0..=n)
            .map(|i| {
                let (sin, cos) = (from + sweep * i as f64 / n as f64).sin_cos();
                rng.near(c + Vec2::new(cos * rx, sin * ry), m)
            })
            .collect();
        smooth(path, &points);
    }
}

/// A smooth curve through the middles of the segments between `points` (at least two).
fn smooth(path: &mut BezPath, points: &[Point]) {
    path.move_to(points[0]);
    for pair in points[1..].windows(2) {
        path.quad_to(pair[0], pair[0].midpoint(pair[1]));
    }
    path.line_to(points[points.len() - 1]);
}

/// A freehand stroke, smoothed. A single point is a dot.
fn stroke(path: &mut BezPath, points: &[Point]) {
    match points {
        &[a, b] => {
            path.move_to(a);
            // without any length the round ends would not be drawn
            path.line_to(if a == b { b + Vec2::new(0.01, 0.0) } else { b });
        }
        _ => smooth(path, points),
    }
}

/// A smooth curve through `points`; hand-drawn: two strokes through slightly moved points.
fn curved_line(path: &mut BezPath, points: &[Point], amount: f64, rng: &mut Rng) {
    for _ in 0..if amount == 0.0 { 1 } else { 2 } {
        let moved: Vec<Point> = if amount == 0.0 { points.to_vec() } else { points.iter().map(|&p| rng.near(p, amount * 1.3)).collect() };
        path.move_to(moved[0]);
        for c in doc::curves(&moved) {
            path.curve_to(c.p1, c.p2, c.p3);
        }
    }
}

/// How much of the shaft a hollow head takes, as a part of the head's size.
fn head_back(kind: Head) -> f64 {
    match kind {
        Head::HollowTriangle => 0.92,
        Head::HollowDiamond => 1.0,
        Head::HollowDot => 0.6,
        _ => 0.0,
    }
}

/// One arrowhead at `tip`, pointing along `dir` (of length 1). Strokes go to `path`, the areas of
/// filled heads to `solid` too.
#[allow(clippy::too_many_arguments)]
fn head(path: &mut BezPath, solid: &mut BezPath, kind: Head, tip: Point, dir: Vec2, size: f64, amount: f64, rng: &mut Rng) {
    let side = Vec2::new(-dir.y, dir.x);
    // `back` from the tip along the shaft, `across` to one side of it
    let at = |back: f64, across: f64| tip - dir * back - side * across;
    let wing = |angle: f64| tip - Vec2::from_angle(dir.atan2() + angle) * size;
    let mut vee = |path: &mut BezPath, base: Point, angles: &[f64]| {
        for &a in angles {
            line(path, base, base - Vec2::from_angle(dir.atan2() + a) * size, amount, 1, rng);
        }
    };
    let segment = |path: &mut BezPath, a: Point, b: Point| {
        path.move_to(a);
        path.line_to(b);
    };
    match kind {
        Head::None => {}
        Head::Open => vee(path, tip, &[-HEAD_ANGLE, HEAD_ANGLE]),
        Head::Half => vee(path, tip, &[HEAD_ANGLE]),
        Head::Double => {
            vee(path, tip, &[-HEAD_ANGLE, HEAD_ANGLE]);
            vee(path, at(size * 0.7, 0.0), &[-HEAD_ANGLE, HEAD_ANGLE]);
        }
        Head::Triangle | Head::HollowTriangle => {
            let corners = [tip, wing(-TRIANGLE_ANGLE), wing(TRIANGLE_ANGLE)];
            polyline(path, &corners);
            if kind == Head::Triangle {
                polyline(solid, &corners);
            }
        }
        Head::Diamond | Head::HollowDiamond => {
            let corners = [tip, at(size / 2.0, size * 0.35), at(size, 0.0), at(size / 2.0, -size * 0.35)];
            polyline(path, &corners);
            if kind == Head::Diamond {
                polyline(solid, &corners);
            }
        }
        Head::Dot | Head::HollowDot => {
            let middle = if kind == Head::Dot { tip } else { at(size * 0.3, 0.0) };
            let circle = kurbo::Circle::new(middle, size * 0.3);
            path.extend(circle.path_elements(TOLERANCE));
            if kind == Head::Dot {
                solid.extend(circle.path_elements(TOLERANCE));
            }
        }
        Head::Bar => segment(path, at(0.0, -size * 0.5), at(0.0, size * 0.5)),
        Head::Crow => {
            for p in [-0.45, 0.0, 0.45] {
                segment(path, at(size, 0.0), at(0.0, p * size));
            }
        }
        Head::Cross => {
            let k = size * 0.35;
            segment(path, at(k, k), at(-k, -k));
            segment(path, at(k, -k), at(-k, k));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::{Look, Style};

    fn made(shape: Shape, fill: Fill, look: Look) -> shapes::Element {
        let style = Style { fill, look, ..Style::default() };
        element(&Element { id: 7, shape, from: Point::new(500.0, 400.0), to: Point::new(700.0, 520.0), mid: Vec::new(), angle: 0.0, style, seed: 7, text: String::new(), bind: [None; 2], pins: Vec::new(), picture: None, mirror: [false; 2], link: String::new(), groups: Vec::new(), locked: false, note: None, crop: None, frame: None, outline: None, wrap: None, force: Vec::new() })
    }

    #[test]
    fn every_shape_stays_near_its_box() {
        let near = Rect::new(500.0, 400.0, 700.0, 520.0).inflate(30.0, 30.0);
        for shape in [Shape::Rectangle, Shape::Diamond, Shape::Ellipse, Shape::Line, Shape::Arrow] {
            for fill in [Fill::None, Fill::Hatch, Fill::Solid] {
                for look in [Look::Clean, Look::Sketch, Look::Rough] {
                    let b = made(shape, fill, look).bounds();
                    assert!(near.union(b) == near, "{shape:?} {fill:?} {look:?} {b:?}");
                }
            }
        }
    }

    #[test]
    fn hachure_lies_inside_the_shape() {
        for shape in [Shape::Rectangle, Shape::Diamond, Shape::Ellipse] {
            let e = made(shape, Fill::Hatch, Look::Clean);
            let items = e.items();
            assert_eq!(items.len(), 2);
            assert!(items[0].path.elements().len() > 10, "{shape:?}");
        }
        let diamond = polygon(Shape::Diamond, Rect::new(0.0, 0.0, 100.0, 100.0)).unwrap();
        let (a, b) = (Point::new(0.0, 100.0), Point::new(100.0, 0.0));
        assert_eq!(cut_to_polygon(a, b, &diamond), Some((0.25, 0.75)));
    }

    #[test]
    fn corners_dashes_and_opacity() {
        let of = |round, dash, look, opacity| {
            let style = Style { round, dash, look, opacity, fill: Fill::Hatch, ..Style::default() };
            element(&Element { id: 1, shape: Shape::Rectangle, from: Point::ZERO, to: Point::new(200.0, 120.0), mid: Vec::new(), angle: 0.0, style, seed: 1, text: String::new(), bind: [None; 2], pins: Vec::new(), picture: None, mirror: [false; 2], link: String::new(), groups: Vec::new(), locked: false, note: None, crop: None, frame: None, outline: None, wrap: None, force: Vec::new() })
        };
        let moves = |e: &shapes::Element| e.items()[1].path.elements().iter().filter(|p| matches!(p, kurbo::PathEl::MoveTo(_))).count();
        assert_eq!(moves(&of(false, Dash::Solid, Look::Clean, 100)), 1);
        assert!(moves(&of(false, Dash::Dashed, Look::Clean, 100)) > 10);
        assert!(moves(&of(false, Dash::Dotted, Look::Sketch, 100)) > moves(&of(false, Dash::Dashed, Look::Sketch, 100)));
        assert_eq!(moves(&of(true, Dash::Solid, Look::Sketch, 100)), 16);
        assert_eq!(of(false, Dash::Solid, Look::Clean, 40).alpha, 0.4);
        let near = Rect::new(-20.0, -20.0, 220.0, 140.0);
        for look in [Look::Clean, Look::Rough] {
            let b = of(true, Dash::Solid, look, 100).bounds();
            assert!(near.union(b) == near, "{b:?}");
        }
        // the sharp corner is cut off
        assert!(rounded(Rect::new(0.0, 0.0, 200.0, 120.0), 30.0).iter().all(|p| p.distance(Point::ZERO) > 10.0));
    }

    #[test]
    fn the_same_element_wobbles_the_same_way() {
        let a = made(Shape::Ellipse, Fill::Hatch, Look::Sketch);
        let b = made(Shape::Ellipse, Fill::Hatch, Look::Sketch);
        assert_eq!(a.items()[1].path.elements(), b.items()[1].path.elements());
    }

    #[test]
    fn every_arrowhead_is_drawn_where_it_belongs() {
        use Head::*;
        let of = |shape, tail, head| {
            let style = Style { tail, head, ..Style::default() };
            element(&Element { id: 1, shape, from: Point::ZERO, to: Point::new(200.0, 0.0), mid: Vec::new(), angle: 0.0, style, seed: 1, text: String::new(), bind: [Option::None; 2], pins: Vec::new(), picture: Option::None, mirror: [false; 2], link: String::new(), groups: Vec::new(), locked: false, note: None, crop: None, frame: None, outline: None, wrap: None, force: Vec::new() })
        };
        let bare = of(Shape::Arrow, None, None).items()[0].path.elements().len();
        for kind in [Open, Double, Half, Triangle, HollowTriangle, Diamond, HollowDiamond, Dot, HollowDot, Bar, Crow, Cross] {
            for made in [of(Shape::Arrow, None, kind), of(Shape::Arrow, kind, None)] {
                let items = made.items();
                let filled = matches!(kind, Triangle | Diamond | Dot);
                assert_eq!(items.len(), if filled { 2 } else { 1 }, "{kind:?}");
                assert!(items.last().unwrap().path.elements().len() > bare, "{kind:?}");
                let b = made.bounds();
                assert!(b.x0 >= -20.0 && b.x1 <= 220.0 && b.y0 >= -20.0 && b.y1 <= 20.0, "{kind:?} {b:?}");
            }
        }
        // a plain line has no heads, whatever its style says
        assert_eq!(of(Shape::Line, Triangle, Triangle).items().len(), 1);
    }
}
