//! Lines and arrows attached to box shapes and texts: which shape is meant, and where an attached end lies.
//! The rules follow Excalidraw's: an end dropped well inside a shape stays there, any other
//! (at or near an outline, or on a text) aims at a spot on the shape's diagonals and stops at the outline.
//! No `egui` here, so it can be tested on its own.

use std::collections::HashMap;
use std::sync::Arc;

use vello_common::kurbo::{Point, Vec2};

use crate::doc::{Bind, Element, Shape};
use crate::geom;

/// Space between an outline and an end attached to it, in drawing units, half the line's width
/// not counted.
const GAP: f64 = 5.0;
/// How near an outline, or the middle of a side, an end attaches: in drawing units at 100 %
/// and closer, up to twice as far when zoomed out.
const REACH: f64 = 15.0;
/// An end stays on its spot only if that lies this far inside the outline, in drawing units.
/// Nearer the edge it slides: a drop meant for the outline easily lands just inside it.
const DEEP: f64 = 15.0;
/// A rectangle's diagonals are aimed at only this far in from the corners.
const CORNER: f64 = 15.0;
/// Halvings when looking for the outline along a ray; far more exact than a pixel.
const STEPS: usize = 48;
/// The middles of the four sides.
const SIDES: [(f64, f64); 4] = [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)];

/// Whether the offset `at` from the middle is inside a shape with these half sides.
fn within(shape: Shape, half: Vec2, at: Vec2) -> bool {
    let (x, y) = ((at.x / half.x.max(1e-9)).abs(), (at.y / half.y.max(1e-9)).abs());
    match shape {
        Shape::Ellipse => x * x + y * y <= 1.0,
        Shape::Diamond => x + y <= 1.0,
        _ => x <= 1.0 && y <= 1.0,
    }
}

fn half_of(e: &Element) -> Vec2 {
    Vec2::new(e.rect().width() / 2.0, e.rect().height() / 2.0)
}

/// `at` as an offset from the middle of the shape, before its turn.
fn local(e: &Element, at: Point) -> Vec2 {
    e.turn().inverse() * at - e.rect().center()
}

/// Whether a line's end can attach to this kind of element.
fn takes_ends(shape: Shape) -> bool {
    shape.is_box() || shape == Shape::Text
}

/// Whether `at` is inside the box shape or text, filled or not.
pub fn inside(e: &Element, at: Point) -> bool {
    takes_ends(e.shape) && within(e.shape, half_of(e), local(e, at))
}

fn reach(zoom: f64) -> f64 {
    (REACH / (zoom.min(1.0) * 1.5)).clamp(REACH, REACH * 2.0)
}

/// The box shape or text that an end dropped at `at` attaches to, the topmost of its kind.
/// A box shape wins, so a text written in one does not take its ends; a text that `at` is on
/// wins over a box shape that is only near.
pub fn target(elements: &[Arc<Element>], at: Point, zoom: f64) -> Option<&Arc<Element>> {
    let top = |text: bool| {
        elements.iter().rev().find(|e| takes_ends(e.shape) && (e.shape == Shape::Text) == text && (inside(e, at) || geom::hit(e, at, reach(zoom))))
    };
    match (top(false), top(true)) {
        (Some(shape), Some(text)) if !inside(shape, at) && inside(text, at) => Some(text),
        (shape, text) => shape.or(text),
    }
}

/// The offset `at` from the middle as shares of the half sides, pulled into the shape.
fn share(shape: &Element, at: Vec2) -> (f64, f64) {
    let half = half_of(shape);
    let part = |v: f64, half: f64| if half > 1e-9 { (v / half).clamp(-1.0, 1.0) } else { 0.0 };
    let (fx, fy) = (part(at.x, half.x), part(at.y, half.y));
    // a spot in the corner of the box lies outside an ellipse or diamond
    let out = match shape.shape {
        Shape::Ellipse => fx.hypot(fy),
        Shape::Diamond => fx.abs() + fy.abs(),
        _ => 1.0,
    };
    if out > 1.0 {
        (fx / out, fy / out)
    } else {
        (fx, fy)
    }
}

/// Where the segments `a`-`b` and `c`-`d` cross.
fn crossing(a: Vec2, b: Vec2, c: Vec2, d: Vec2) -> Option<Vec2> {
    let (r, s) = (b - a, d - c);
    let denom = r.cross(s);
    if denom.abs() < 1e-9 {
        return None;
    }
    let (t, u) = ((c - a).cross(s) / denom, (c - a).cross(r) / denom);
    ((0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u)).then(|| a + r * t)
}

/// The spot on a diagonal (a centre line of an ellipse or diamond) that the line from `from`
/// through `at` meets first. All in the shape's own frame.
fn on_diagonal(shape: &Element, from: Vec2, at: Vec2) -> Option<Vec2> {
    let h = half_of(shape);
    let lines = match shape.shape {
        Shape::Ellipse | Shape::Diamond => [(Vec2::new(0.0, -h.y), Vec2::new(0.0, h.y)), (Vec2::new(-h.x, 0.0), Vec2::new(h.x, 0.0))],
        _ => {
            let length = h.hypot();
            let k = if length > CORNER { 1.0 - CORNER / length } else { 0.0 };
            let (a, b) = (Vec2::new(h.x, h.y) * k, Vec2::new(h.x, -h.y) * k);
            [(-a, a), (b, -b)]
        }
    };
    let way = at - from;
    if way.hypot() < 1e-9 {
        return None;
    }
    let far = from + way / way.hypot() * (2.0 * way.hypot() + 2.0 * h.hypot());
    lines
        .iter()
        .filter_map(|&(c, d)| crossing(from, far, c, d))
        .min_by(|a, b| (*a - from).hypot().total_cmp(&(*b - from).hypot()))
        .filter(|&p| within(shape.shape, h, p))
}

/// An end that stops at the outline, aiming along the line from `from` through `at`.
fn orbit(shape: &Element, at: Point, from: Point) -> Option<Bind> {
    let spot = on_diagonal(shape, local(shape, from), local(shape, at))?;
    let (fx, fy) = share(shape, spot);
    Some(Bind { id: shape.id, fx, fy, inside: false })
}

/// The attachment of an end dropped on `shape` at `at`, on a line that comes from `from`.
pub fn bind_at(shape: &Element, at: Point, from: Point, zoom: f64) -> Bind {
    let (half, centre) = (half_of(shape), shape.rect().center());
    let id = shape.id;
    if inside(shape, at) {
        let (fx, fy) = share(shape, local(shape, at));
        return Bind { id, fx, fy, inside: true };
    }
    for (fx, fy) in SIDES {
        let side = shape.turn() * (centre + Vec2::new(fx * half.x, fy * half.y));
        if side.distance(at) <= reach(zoom) + shape.style.width / 2.0 {
            return Bind { id, fx, fy, inside: false };
        }
    }
    // a line that passes by every diagonal aims at the pointer
    orbit(shape, at, from).unwrap_or_else(|| {
        let (fx, fy) = share(shape, local(shape, at));
        Bind { id, fx, fy, inside: false }
    })
}

/// The spot an attached end aims at.
fn focus(shape: &Element, bind: Bind) -> Point {
    let half = half_of(shape);
    shape.turn() * (shape.rect().center() + Vec2::new(bind.fx * half.x, bind.fy * half.y))
}

/// Whether an end dropped inside stays on its spot.
fn pinned(shape: &Element, bind: Bind) -> bool {
    let half = half_of(shape);
    let room = half - Vec2::new(DEEP, DEEP);
    let at = Vec2::new(bind.fx * half.x, bind.fy * half.y);
    bind.inside && shape.shape != Shape::Text && room.x > 0.0 && room.y > 0.0 && within(shape.shape, room, at)
}

/// Where an end attached to `shape` lies when the line runs on towards `toward`.
/// `gap`: space left to the outline.
fn end(shape: &Element, bind: Bind, toward: Point, gap: f64) -> Point {
    if pinned(shape, bind) {
        return focus(shape, bind);
    }
    let half = half_of(shape) + Vec2::new(gap, gap);
    let from = local(shape, focus(shape, bind));
    let to = local(shape, toward);
    // the other point is inside too: there is no outline between them
    if within(shape.shape, half, to) || !within(shape.shape, half, from) {
        return focus(shape, bind);
    }
    let (mut near, mut far) = (0.0, 1.0);
    for _ in 0..STEPS {
        let middle = (near + far) / 2.0;
        if within(shape.shape, half, from.lerp(to, middle)) {
            near = middle;
        } else {
            far = middle;
        }
    }
    shape.turn() * (shape.rect().center() + from.lerp(to, near))
}

/// Put every attached end where its shape is now. An end whose shape is gone lets go.
/// Returns whether anything changed.
pub fn update(elements: &mut [Arc<Element>]) -> bool {
    if elements.iter().all(|e| e.bind == [None; 2]) {
        return false;
    }
    let shapes: HashMap<u64, Arc<Element>> = elements.iter().filter(|e| takes_ends(e.shape)).map(|e| (e.id, e.clone())).collect();
    let mut changed = false;
    for slot in elements.iter_mut().filter(|e| e.shape.is_line() && e.bind != [None; 2]) {
        let mut new = Element::clone(slot);
        new.bind = new.bind.map(|b| b.filter(|b| shapes.contains_key(&b.id)));
        let points = slot.points();
        let last = points.len() - 1;
        // the point each end looks at: its neighbour, or the spot the other end aims at when
        // nothing lies between them
        let toward = |other: usize, neighbour: Point| match new.bind[other] {
            Some(b) if last == 1 => shapes.get(&b.id).map_or(neighbour, |s| focus(s, b)),
            _ => neighbour,
        };
        let looks = [toward(1, points[1]), toward(0, points[last - 1])];
        let gap = GAP + new.style.width / 2.0;
        for (k, look) in looks.into_iter().enumerate() {
            let Some(bind) = new.bind[k] else { continue };
            let Some(shape) = shapes.get(&bind.id) else { continue };
            let at = end(shape, bind, look, gap);
            if k == 0 {
                new.from = at;
            } else {
                new.to = at;
            }
        }
        if new != **slot {
            *slot = Arc::new(new);
            changed = true;
        }
    }
    changed
}

/// Attach the chosen ends of line `id` to whatever shapes they lie on. Both ends on one shape
/// stay free: such a line would have nowhere to go.
pub fn attach(elements: &mut [Arc<Element>], id: u64, ends: [bool; 2], zoom: f64) {
    let Some(i) = elements.iter().position(|e| e.id == id && e.shape.is_line()) else { return };
    let mut new = Element::clone(&elements[i]);
    let points = new.points();
    let last = points.len() - 1;
    let at = [points[0], points[last]];
    let found = at.map(|at| target(elements, at, zoom));
    // where each end's line comes from: the spot the other end aims at if that stays as it
    // is, else the neighbouring point
    let from = |k: usize| {
        let other = 1 - k;
        let kept = new.bind[other].filter(|_| !ends[other] && last == 1);
        kept.and_then(|b| elements.iter().find(|e| e.id == b.id).map(|s| focus(s, b)))
            .unwrap_or_else(|| points[if k == 0 { 1 } else { last - 1 }])
    };
    let mut bind = new.bind;
    for k in 0..2 {
        if ends[k] {
            bind[k] = found[k].map(|s| bind_at(s, at[k], from(k), zoom));
        }
    }
    match [bind[0], bind[1]] {
        [Some(a), Some(b)] if a.id == b.id => {
            for k in 0..2 {
                if ends[k] {
                    bind[k] = None;
                }
            }
        }
        // a new line that began inside a shape and has left it: the start moves to the outline
        [Some(start), other] if ends == [true, true] && start.inside => {
            if let Some(shape) = found[0] {
                let toward = other.and_then(|b| found[1].map(|s| focus(s, b))).unwrap_or(points[1]);
                if !inside(shape, at[1]) {
                    bind[0] = orbit(shape, at[0], toward).or(bind[0]);
                }
            }
        }
        _ => {}
    }
    new.bind = bind;
    if new != *elements[i] {
        elements[i] = Arc::new(new);
        update(elements);
    }
}

/// How a line still being drawn will lie once let go: both ends attached to what they are on.
pub fn preview(elements: &[Arc<Element>], line: &Element, zoom: f64) -> Element {
    let mut all = elements.to_vec();
    all.push(Arc::new(line.clone()));
    attach(&mut all, line.id, [true, true], zoom);
    all.pop().map_or_else(|| line.clone(), |e| Element::clone(&e))
}

/// The outline of a box shape, `grow` outside it, as the corners of a closed line.
pub fn outline(shape: &Element, grow: f64) -> Vec<Point> {
    const ROUND: u32 = 64;
    let half = half_of(shape) + Vec2::new(grow, grow);
    let at: Vec<Vec2> = match shape.shape {
        Shape::Ellipse => (0..ROUND)
            .map(|k| {
                let a = Vec2::from_angle(f64::from(k) / f64::from(ROUND) * std::f64::consts::TAU);
                Vec2::new(a.x * half.x, a.y * half.y)
            })
            .collect(),
        Shape::Diamond => [(1.0, 0.0), (0.0, 1.0), (-1.0, 0.0), (0.0, -1.0)].iter().map(|&(x, y)| Vec2::new(x * half.x, y * half.y)).collect(),
        _ => [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].iter().map(|&(x, y)| Vec2::new(x * half.x, y * half.y)).collect(),
    };
    at.into_iter().map(|at| shape.turn() * (shape.rect().center() + at)).collect()
}

/// `new` was made from `old` by moving, turning or sizing the elements `moving`: an end that has
/// moved away while its shape stays put lets go.
pub fn loosen(old: &Element, new: &mut Element, moving: impl Fn(u64) -> bool) {
    for (k, moved) in [old.from != new.from, old.to != new.to].into_iter().enumerate() {
        if moved && new.bind[k].is_some_and(|b| !moving(b.id)) {
            new.bind[k] = None;
        }
    }
}

/// Give copied or imported elements new ids from `next` on. Ends attached to a shape that came
/// along follow it to its new id; other ends let go.
pub fn renumber(elements: &mut [Element], next: &mut u64) {
    let mut ids = HashMap::new();
    for e in elements.iter_mut() {
        // id 0: an older file, which has no ids and no attached ends
        if e.id != 0 {
            ids.insert(e.id, *next);
        }
        e.id = *next;
        *next += 1;
    }
    for e in elements {
        e.bind = e.bind.map(|b| b.and_then(|b| ids.get(&b.id).map(|&id| Bind { id, ..b })));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::Style;

    fn made(id: u64, shape: Shape, from: (f64, f64), to: (f64, f64)) -> Element {
        let style = Style { width: 4.0, ..Style::default() };
        Element { id, shape, from: from.into(), to: to.into(), mid: Vec::new(), angle: 0.0, style, seed: id, text: String::new(), bind: [None; 2] }
    }

    fn near(a: Point, b: (f64, f64)) -> bool {
        a.distance(b.into()) < 0.01
    }

    fn list(shape: Shape) -> Vec<Arc<Element>> {
        [made(1, shape, (0.0, 0.0), (100.0, 100.0)), made(2, shape, (300.0, 0.0), (400.0, 100.0)), made(3, Shape::Arrow, (110.0, 50.0), (290.0, 50.0))].map(Arc::new).into()
    }

    #[test]
    fn ends_stop_outside_the_outline_and_follow() {
        for shape in [Shape::Rectangle, Shape::Ellipse, Shape::Diamond] {
            let mut d = list(shape);
            let mut line = Element::clone(&d[2]);
            line.bind = [1, 2].map(|id| Some(Bind { id, fx: 0.0, fy: 0.0, inside: false }));
            d[2] = Arc::new(line);
            assert!(update(&mut d));
            // 5 of space and 2 of line width
            assert!(near(d[2].from, (107.0, 50.0)) && near(d[2].to, (293.0, 50.0)), "{shape:?} {:?} {:?}", d[2].from, d[2].to);
            assert!(!update(&mut d), "settled");
            d[1] = Arc::new(made(2, shape, (0.0, 300.0), (100.0, 400.0)));
            assert!(update(&mut d));
            assert!(near(d[2].from, (50.0, 107.0)) && near(d[2].to, (50.0, 293.0)), "{shape:?} {:?}", d[2]);
        }
    }

    #[test]
    fn a_side_middle_snaps_and_turns_with_its_shape() {
        let shape = made(1, Shape::Rectangle, (0.0, 0.0), (100.0, 40.0));
        let from = Point::new(500.0, 20.0);
        let bind = bind_at(&shape, Point::new(110.0, 24.0), from, 1.0);
        assert_eq!((bind.fx, bind.fy, bind.inside), (1.0, 0.0, false));
        let mut turned = shape.clone();
        turned.angle = std::f64::consts::FRAC_PI_2;
        assert!(near(end(&turned, bind, Point::new(50.0, 500.0), 8.0), (50.0, 78.0)));
        let big = made(1, Shape::Rectangle, (0.0, 0.0), (100.0, 100.0));
        let held = bind_at(&big, Point::new(20.0, 30.0), from, 1.0);
        assert_eq!((held.fx, held.fy, held.inside), (-0.6, -0.4, true));
        assert!(near(end(&big, held, from, 8.0), (20.0, 30.0)));
    }

    #[test]
    fn an_end_outside_aims_at_a_diagonal() {
        let shape = made(1, Shape::Ellipse, (0.0, 0.0), (200.0, 200.0));
        // level with a line 40 above the middle: the upright centre line is met
        let bind = bind_at(&shape, Point::new(195.0, 60.0), Point::new(500.0, 60.0), 1.0);
        assert!(!bind.inside && bind.fx.abs() < 1e-9 && (bind.fy + 0.4).abs() < 1e-9, "{bind:?}");
    }

    #[test]
    fn both_ends_slide_round_as_a_box_circles_a_text() {
        let text = made(2, Shape::Text, (0.0, 0.0), (60.0, 20.0));
        let mut line = made(3, Shape::Arrow, (0.0, 0.0), (1.0, 1.0));
        line.bind = [Some(Bind { id: 1, fx: 1.0, fy: 0.0, inside: false }), Some(Bind { id: 2, fx: 0.0, fy: 0.0, inside: false })];
        // the box on the right of, left of, below and above the text
        for (x, y) in [(200.0, -30.0), (-200.0, -30.0), (-10.0, 150.0), (-10.0, -250.0)] {
            let shape = made(1, Shape::Rectangle, (x, y), (x + 80.0, y + 80.0));
            let mut d: Vec<Arc<Element>> = [shape, text.clone(), line.clone()].map(Arc::new).into();
            update(&mut d);
            let (from, to) = (d[2].from, d[2].to);
            assert!(!inside(&d[0], from) && !inside(&d[1], to), "{x} {y}: {from:?} {to:?}");
            // each end is on the side that faces the other element
            assert!(from.distance(d[1].rect().center()) < d[0].rect().center().distance(d[1].rect().center()), "{x} {y}: {from:?}");
            assert!(to.distance(d[0].rect().center()) < d[1].rect().center().distance(d[0].rect().center()), "{x} {y}: {to:?}");
        }
    }

    #[test]
    fn a_text_takes_ends_but_its_box_goes_first() {
        let text = made(2, Shape::Text, (20.0, 40.0), (80.0, 60.0));
        let alone = [Arc::new(text.clone())];
        assert_eq!(target(&alone, Point::new(90.0, 50.0), 1.0).map(|e| e.id), Some(2));
        let boxed = [made(1, Shape::Rectangle, (0.0, 0.0), (100.0, 100.0)), text.clone()].map(Arc::new);
        assert_eq!(target(&boxed, Point::new(50.0, 50.0), 1.0).map(|e| e.id), Some(1));
        let beside = [made(1, Shape::Rectangle, (90.0, 0.0), (190.0, 100.0)), text].map(Arc::new);
        assert_eq!(target(&beside, Point::new(78.0, 50.0), 1.0).map(|e| e.id), Some(2));
    }

    #[test]
    fn ends_dropped_on_an_edge_or_a_text_slide() {
        let shape = |x: f64, y: f64| made(1, Shape::Rectangle, (x, y), (x + 100.0, y + 100.0));
        let text = made(2, Shape::Text, (200.0, 40.0), (300.0, 64.0));
        // start dropped on the right edge of the box, end on the letters
        let mut line = made(3, Shape::Arrow, (100.0, 50.0), (205.0, 55.0));
        let start = bind_at(&shape(0.0, 0.0), line.from, line.to, 1.0);
        let finish = bind_at(&text, line.to, line.from, 1.0);
        assert!(start.inside && finish.inside);
        line.bind = [Some(start), Some(finish)];
        // the box moved to the other side of the text
        let mut d: Vec<Arc<Element>> = [shape(400.0, 0.0), text, line].map(Arc::new).into();
        update(&mut d);
        let (from, to) = (d[2].from, d[2].to);
        assert!(from.x < 400.0 && to.x > 300.0, "{from:?} {to:?}");
    }

    #[test]
    fn a_line_drawn_out_of_a_shape_starts_at_its_outline() {
        let mut d = list(Shape::Rectangle);
        d[2] = Arc::new(made(3, Shape::Arrow, (50.0, 50.0), (200.0, 50.0)));
        attach(&mut d, 3, [true, true], 1.0);
        assert!(!d[2].bind[0].is_some_and(|b| b.inside));
        assert!(near(d[2].from, (107.0, 50.0)) && near(d[2].to, (200.0, 50.0)), "{:?}", d[2]);
    }

    #[test]
    fn gone_shapes_let_go_and_one_shape_is_not_both_ends() {
        let mut d = list(Shape::Rectangle);
        attach(&mut d, 3, [true, true], 1.0);
        d.remove(0);
        assert!(update(&mut d));
        assert!(d[1].bind[0].is_none() && d[1].bind[1].is_some());
        let mut d = list(Shape::Rectangle);
        d[2] = Arc::new(made(3, Shape::Arrow, (20.0, 20.0), (80.0, 80.0)));
        attach(&mut d, 3, [true, true], 1.0);
        assert_eq!(d[2].bind, [None; 2]);
    }

    #[test]
    fn copies_stay_linked_among_themselves() {
        let mut d = list(Shape::Rectangle);
        attach(&mut d, 3, [true, true], 1.0);
        let mut copies: Vec<Element> = [&d[1], &d[2]].map(|e| Element::clone(e)).into();
        let mut next = 10;
        renumber(&mut copies, &mut next);
        assert_eq!((copies[0].id, copies[1].id, next), (10, 11, 12));
        assert_eq!(copies[1].bind.map(|b| b.map(|b| b.id)), [None, Some(10)]);
    }
}
