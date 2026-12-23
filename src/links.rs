//! Lines and arrows attached to box shapes: which shape is meant, and where an attached end lies.
//! No `egui` here, so it can be tested on its own.

use std::collections::HashMap;
use std::sync::Arc;

use vello_common::kurbo::{Point, Vec2};

use crate::doc::{Bind, Element, Shape};
use crate::geom;

/// Space between an outline and an end attached to it, in drawing units, half the line's width
/// not counted.
const GAP: f64 = 6.0;
/// In screen points: how near an outline still counts as on the shape, and how near the middle
/// of a side an end has to be to snap to it.
const REACH: f64 = 10.0;
const SNAP: f64 = 14.0;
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

/// Whether `at` is inside the box shape, filled or not.
pub fn inside(e: &Element, at: Point) -> bool {
    e.shape.is_box() && within(e.shape, half_of(e), local(e, at))
}

/// The topmost box shape that an end dropped at `at` attaches to.
pub fn target(elements: &[Arc<Element>], at: Point, zoom: f64) -> Option<&Arc<Element>> {
    elements.iter().rev().find(|e| e.shape.is_box() && (inside(e, at) || geom::hit(e, at, REACH / zoom)))
}

/// The attachment of an end dropped on `shape` at `at`.
pub fn bind_at(shape: &Element, at: Point, zoom: f64) -> Bind {
    let (half, centre) = (half_of(shape), shape.rect().center());
    for (fx, fy) in SIDES {
        let side = shape.turn() * (centre + Vec2::new(fx * half.x, fy * half.y));
        if side.distance(at) * zoom <= SNAP {
            return Bind { id: shape.id, fx, fy };
        }
    }
    let at = local(shape, at);
    let share = |v: f64, half: f64| if half > 1e-9 { (v / half).clamp(-1.0, 1.0) } else { 0.0 };
    let (mut fx, mut fy) = (share(at.x, half.x), share(at.y, half.y));
    // a spot in the corner of the box lies outside an ellipse or diamond: pull it in
    let out = match shape.shape {
        Shape::Ellipse => fx.hypot(fy),
        Shape::Diamond => fx.abs() + fy.abs(),
        _ => 1.0,
    };
    if out > 1.0 {
        (fx, fy) = (fx / out, fy / out);
    }
    Bind { id: shape.id, fx, fy }
}

/// The spot an attached end aims at.
fn focus(shape: &Element, bind: Bind) -> Point {
    let half = half_of(shape);
    shape.turn() * (shape.rect().center() + Vec2::new(bind.fx * half.x, bind.fy * half.y))
}

/// Where an end attached to `shape` lies when the line runs on towards `toward`.
/// `gap`: space left to the outline.
fn end(shape: &Element, bind: Bind, toward: Point, gap: f64) -> Point {
    let half = half_of(shape) + Vec2::new(gap, gap);
    // on the middle of a side the end stands straight off that side
    if SIDES.contains(&(bind.fx, bind.fy)) {
        let at = Vec2::new(bind.fx * half.x, bind.fy * half.y);
        return shape.turn() * (shape.rect().center() + at);
    }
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
    let shapes: HashMap<u64, Arc<Element>> = elements.iter().filter(|e| e.shape.is_box()).map(|e| (e.id, e.clone())).collect();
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
    let found = [new.from, new.to].map(|at| target(elements, at, zoom).map(|s| bind_at(s, at, zoom)));
    for k in 0..2 {
        if ends[k] {
            new.bind[k] = found[k];
        }
    }
    if let [Some(a), Some(b)] = new.bind {
        if a.id == b.id {
            for k in 0..2 {
                if ends[k] {
                    new.bind[k] = None;
                }
            }
        }
    }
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
        [made(1, shape, (0.0, 0.0), (100.0, 100.0)), made(2, shape, (300.0, 0.0), (400.0, 100.0)), made(3, Shape::Arrow, (50.0, 50.0), (350.0, 50.0))].map(Arc::new).into()
    }

    #[test]
    fn ends_stop_outside_the_outline_and_follow() {
        for shape in [Shape::Rectangle, Shape::Ellipse, Shape::Diamond] {
            let mut d = list(shape);
            attach(&mut d, 3, [true, true], 1.0);
            // 6 of space and 2 of line width
            assert!(near(d[2].from, (108.0, 50.0)) && near(d[2].to, (292.0, 50.0)), "{shape:?} {:?} {:?}", d[2].from, d[2].to);
            assert!(!update(&mut d), "settled");
            d[1] = Arc::new(made(2, shape, (0.0, 300.0), (100.0, 400.0)));
            assert!(update(&mut d));
            assert!(near(d[2].from, (50.0, 108.0)) && near(d[2].to, (50.0, 292.0)), "{shape:?} {:?}", d[2]);
        }
    }

    #[test]
    fn a_side_middle_snaps_and_turns_with_its_shape() {
        let shape = made(1, Shape::Rectangle, (0.0, 0.0), (100.0, 40.0));
        let bind = bind_at(&shape, Point::new(95.0, 24.0), 1.0);
        assert_eq!((bind.fx, bind.fy), (1.0, 0.0));
        let mut turned = shape.clone();
        turned.angle = std::f64::consts::FRAC_PI_2;
        assert!(near(end(&turned, bind, Point::new(500.0, 500.0), 8.0), (50.0, 78.0)));
        let free = bind_at(&shape, Point::new(20.0, 10.0), 1.0);
        assert_eq!((free.fx, free.fy), (-0.6, -0.5));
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
