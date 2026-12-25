//! Point editing of a path (converted SVG part, triangle, star): move its points and the arms
//! that bend it, remove points, add points.
//!
//! Points are numbered subpath by subpath: first the points the curve runs through, then the
//! control points of its pieces. No `egui` here, so it can be tested on its own.

use std::collections::BTreeSet;
use std::sync::Arc;

use vello_common::kurbo::{Affine, Point, Rect, Vec2};

use crate::doc::{Element, Shape};
use crate::vector::{Outline, Step};

/// Most points that get handles; a path with more is not edited.
const MOST_POINTS: usize = 400;
/// How close, as a part of the box, the end of a closed subpath is to its start to be it.
const SAME: f32 = 1e-4;

#[derive(Clone, Copy)]
enum Seg {
    Line,
    Quad(Point),
    Cubic(Point, Point),
}

/// One subpath. Piece `i` runs from `at[i]` to the point after it, the last one of a closed
/// subpath back to `at[0]`, if it is written out.
struct Sub {
    at: Vec<Point>,
    segs: Vec<Seg>,
    closed: bool,
}

impl Sub {
    fn end(&self, piece: usize) -> Point {
        self.at[(piece + 1) % self.at.len()]
    }
}

/// The subpaths in the element's box before its turn, mirroring applied.
fn read(e: &Element) -> Option<Vec<Sub>> {
    let outline = e.outline.as_ref().filter(|_| e.shape == Shape::Path)?;
    let area = e.rect();
    let at = |[x, y]: [f32; 2]| {
        let (x, y) = (f64::from(x), f64::from(y));
        let x = if e.mirror[0] { 1.0 - x } else { x };
        let y = if e.mirror[1] { 1.0 - y } else { y };
        Point::new(area.x0 + x * area.width(), area.y0 + y * area.height())
    };
    let mut subs: Vec<Sub> = Vec::new();
    // where the subpath being read started and is now, as written
    let (mut first, mut last) = ([0.0_f32; 2], [0.0_f32; 2]);
    let mut open = false;
    let mut points = 0;
    for step in &outline.steps {
        let (seg, to) = match *step {
            Step::Move(p) => {
                subs.push(Sub { at: vec![at(p)], segs: Vec::new(), closed: false });
                (first, last, open) = (p, p, true);
                points += 1;
                continue;
            }
            Step::Close => {
                if let Some(sub) = subs.last_mut().filter(|_| open) {
                    sub.closed = true;
                    // written back to the start: that point is the start itself
                    if sub.at.len() > 1 && (first[0] - last[0]).abs() <= SAME && (first[1] - last[1]).abs() <= SAME {
                        sub.at.pop();
                    }
                }
                open = false;
                continue;
            }
            Step::Line(p) => (Seg::Line, p),
            Step::Quad(a, p) => (Seg::Quad(at(a)), p),
            Step::Cubic(a, b, p) => (Seg::Cubic(at(a), at(b)), p),
        };
        // a piece right after a close starts at the start of the closed subpath
        if !open {
            let from = subs.last()?.at[0];
            subs.push(Sub { at: vec![from], segs: Vec::new(), closed: false });
            open = true;
        }
        let sub = subs.last_mut()?;
        sub.segs.push(seg);
        sub.at.push(at(to));
        last = to;
        points += 3;
        // far more than can get handles: stop reading
        if points > 6 * MOST_POINTS {
            return None;
        }
    }
    subs.retain(|s| !s.segs.is_empty());
    (!subs.is_empty()).then_some(subs)
}

/// `e` with these subpaths, its box the one that holds all of their points.
fn write(e: &Element, subs: &[Sub]) -> Element {
    let Some(old) = e.outline.as_ref() else { return e.clone() };
    let mut all: Option<Rect> = None;
    for sub in subs {
        let arms = sub.segs.iter().flat_map(|s| match *s {
            Seg::Line => [None, None],
            Seg::Quad(a) => [Some(a), None],
            Seg::Cubic(a, b) => [Some(a), Some(b)],
        });
        for p in sub.at.iter().copied().chain(arms.flatten()) {
            all = Some(all.map_or(Rect::from_points(p, p), |r| r.union_pt(p)));
        }
    }
    let Some(all) = all else { return e.clone() };
    // a level or upright line has no extent one way
    let (wide, high) = (all.width().max(1e-6), all.height().max(1e-6));
    let unit = |p: Point| [((p.x - all.x0) / wide) as f32, ((p.y - all.y0) / high) as f32];
    let mut steps = Vec::new();
    for sub in subs {
        steps.push(Step::Move(unit(sub.at[0])));
        for (i, seg) in sub.segs.iter().enumerate() {
            let to = unit(sub.end(i));
            steps.push(match *seg {
                Seg::Line => Step::Line(to),
                Seg::Quad(a) => Step::Quad(unit(a), to),
                Seg::Cubic(a, b) => Step::Cubic(unit(a), unit(b), to),
            });
        }
        if sub.closed {
            steps.push(Step::Close);
        }
    }
    let mut new = e.clone();
    // the turn is about the middle of the box: keep every point where it shows
    let middle = e.turn() * all.center();
    let half = Vec2::new(wide / 2.0, high / 2.0);
    (new.from, new.to, new.mirror) = (middle - half, middle + half, [false; 2]);
    new.outline = Some(Arc::new(Outline { steps, ..Outline::clone(old) }));
    new
}

/// What point number `n` is.
#[derive(Clone, Copy)]
enum Spot {
    /// Subpath, point.
    At(usize, usize),
    /// Subpath, piece, which of its control points.
    Arm(usize, usize, usize),
}

fn spots(subs: &[Sub]) -> Vec<Spot> {
    let mut out = Vec::new();
    for (s, sub) in subs.iter().enumerate() {
        out.extend((0..sub.at.len()).map(|i| Spot::At(s, i)));
        for (i, seg) in sub.segs.iter().enumerate() {
            let arms = match seg {
                Seg::Line => 0,
                Seg::Quad(_) => 1,
                Seg::Cubic(..) => 2,
            };
            out.extend((0..arms).map(|k| Spot::Arm(s, i, k)));
        }
    }
    out
}

/// A point of a path, where it shows.
pub struct Node {
    pub at: Point,
    /// A control point, not a point the curve runs through.
    pub arm: bool,
}

/// The points of a path, in number order, and the lines from the control points to the points
/// they bend the curve at. `None`: not a path that can be edited.
pub fn nodes(e: &Element) -> Option<(Vec<Node>, Vec<(Point, Point)>)> {
    let subs = read(e)?;
    let spots = spots(&subs);
    if spots.len() > MOST_POINTS {
        return None;
    }
    let turn: Affine = e.turn();
    let mut nodes = Vec::with_capacity(spots.len());
    let mut arms = Vec::new();
    for spot in spots {
        match spot {
            Spot::At(s, i) => nodes.push(Node { at: turn * subs[s].at[i], arm: false }),
            Spot::Arm(s, i, k) => {
                let (from, to) = (subs[s].at[i], subs[s].end(i));
                let (p, ends) = match subs[s].segs[i] {
                    Seg::Line => continue,
                    Seg::Quad(a) => (a, [Some(from), Some(to)]),
                    Seg::Cubic(a, b) => {
                        if k == 0 {
                            (a, [Some(from), None])
                        } else {
                            (b, [Some(to), None])
                        }
                    }
                };
                nodes.push(Node { at: turn * p, arm: true });
                arms.extend(ends.into_iter().flatten().map(|end| (turn * end, turn * p)));
            }
        }
    }
    Some((nodes, arms))
}

/// `e` with the points `chosen` moved by `by`. A point the curve runs through takes its cubic
/// control points along.
pub fn moved(e: &Element, chosen: &[usize], by: Vec2) -> Element {
    let Some(mut subs) = read(e) else { return e.clone() };
    // the move, before the element's turn
    let by = (Affine::rotate(-e.angle) * by.to_point()).to_vec2();
    let spots = spots(&subs);
    let chosen: BTreeSet<usize> = chosen.iter().copied().collect();
    let held: BTreeSet<(usize, usize)> = chosen.iter().filter_map(|&n| match spots.get(n) {
        Some(&Spot::At(s, i)) => Some((s, i)),
        _ => None,
    }).collect();
    for (n, spot) in spots.iter().enumerate() {
        match *spot {
            Spot::At(s, i) => {
                if chosen.contains(&n) {
                    subs[s].at[i] += by;
                }
            }
            Spot::Arm(s, i, k) => {
                let next = (i + 1) % subs[s].at.len();
                match &mut subs[s].segs[i] {
                    Seg::Line => {}
                    Seg::Quad(a) => {
                        if chosen.contains(&n) {
                            *a += by;
                        }
                    }
                    Seg::Cubic(a, b) => {
                        let (arm, end) = if k == 0 { (a, i) } else { (b, next) };
                        if chosen.contains(&n) || held.contains(&(s, end)) {
                            *arm += by;
                        }
                    }
                }
            }
        }
    }
    write(e, &subs)
}

/// One piece in place of two that met at a removed point. `from`, `through`, `to`: the start of
/// the first, that point and the end of the second.
fn join(a: Seg, b: Seg, from: Point, to: Point) -> Seg {
    if matches!((a, b), (Seg::Line, Seg::Line)) {
        return Seg::Line;
    }
    let first = match a {
        Seg::Line => from,
        Seg::Quad(c) | Seg::Cubic(c, _) => c,
    };
    let second = match b {
        Seg::Line => to,
        Seg::Quad(c) | Seg::Cubic(_, c) => c,
    };
    Seg::Cubic(first, second)
}

/// Take point `i` out of `sub`.
fn remove(sub: &mut Sub, i: usize) {
    let n = sub.at.len();
    let pieces = sub.segs.len();
    if sub.closed && pieces == n && n > 1 {
        let (before, after) = ((i + n - 1) % n, i);
        let (from, to) = (sub.at[before], sub.end(after));
        sub.segs[before] = join(sub.segs[before], sub.segs[after], from, to);
        sub.segs.remove(after);
    } else if i == 0 {
        if pieces > 0 {
            sub.segs.remove(0);
        }
    } else if i + 1 == n {
        sub.segs.pop();
    } else {
        let (from, to) = (sub.at[i - 1], sub.at[i + 1]);
        sub.segs[i - 1] = join(sub.segs[i - 1], sub.segs[i], from, to);
        sub.segs.remove(i);
    }
    sub.at.remove(i);
}

/// `e` without the chosen points the curve runs through (control points stay with their
/// pieces). `None`: none of them is chosen, or nothing would be left.
pub fn removed(e: &Element, chosen: &BTreeSet<usize>) -> Option<Element> {
    let mut subs = read(e)?;
    let spots = spots(&subs);
    let gone: Vec<(usize, usize)> = chosen.iter().filter_map(|&n| match spots.get(n) {
        Some(&Spot::At(s, i)) => Some((s, i)),
        _ => None,
    }).collect();
    if gone.is_empty() {
        return None;
    }
    // from the last, so that the numbers still to come stay right
    for &(s, i) in gone.iter().rev() {
        if subs[s].at.len() > 1 {
            remove(&mut subs[s], i);
        }
    }
    subs.retain(|s| s.at.len() > 1 && !s.segs.is_empty());
    (!subs.is_empty()).then(|| write(e, &subs))
}

fn half(a: Point, b: Point) -> Point {
    a.midpoint(b)
}

/// The two halves of a piece, and the point where they meet.
fn halves(seg: Seg, from: Point, to: Point) -> (Seg, Point, Seg) {
    match seg {
        Seg::Line => (Seg::Line, half(from, to), Seg::Line),
        Seg::Quad(c) => {
            let (a, b) = (half(from, c), half(c, to));
            (Seg::Quad(a), half(a, b), Seg::Quad(b))
        }
        Seg::Cubic(c, d) => {
            let (ab, bc, cd) = (half(from, c), half(c, d), half(d, to));
            let (abc, bcd) = (half(ab, bc), half(bc, cd));
            (Seg::Cubic(ab, abc), half(abc, bcd), Seg::Cubic(bcd, cd))
        }
    }
}

/// `e` with a point added half way along the piece after each chosen point, the curve itself
/// unchanged, and the numbers of the new points. `None`: nothing to add.
pub fn split(e: &Element, chosen: &BTreeSet<usize>) -> Option<(Element, Vec<usize>)> {
    let mut subs = read(e)?;
    let before = spots(&subs);
    let after: Vec<(usize, usize)> = chosen.iter().filter_map(|&n| match before.get(n) {
        Some(&Spot::At(s, i)) if i < subs[s].segs.len() => Some((s, i)),
        _ => None,
    }).collect();
    if after.is_empty() || before.len() + 3 * after.len() > MOST_POINTS {
        return None;
    }
    for &(s, i) in after.iter().rev() {
        let sub = &mut subs[s];
        let (first, middle, second) = halves(sub.segs[i], sub.at[i], sub.end(i));
        sub.segs[i] = first;
        sub.segs.insert(i + 1, second);
        sub.at.insert(i + 1, middle);
    }
    // each point added earlier in its subpath pushes a later one along by one
    let mut added: BTreeSet<(usize, usize)> = BTreeSet::new();
    for &(s, i) in &after {
        let earlier = added.iter().filter(|a| a.0 == s).count();
        added.insert((s, i + 1 + earlier));
    }
    let numbers = spots(&subs).iter().enumerate().filter_map(|(n, spot)| match *spot {
        Spot::At(s, i) if added.contains(&(s, i)) => Some(n),
        _ => None,
    }).collect();
    Some((write(e, &subs), numbers))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::Style;

    /// A closed triangle filling a box of 100 by 100.
    fn triangle() -> Element {
        let steps = vec![Step::Move([0.0, 0.0]), Step::Line([1.0, 0.0]), Step::Line([0.0, 1.0]), Step::Close];
        let outline = Some(Arc::new(Outline { steps, fill: None, even_odd: false, stroke: None }));
        Element {
            id: 1,
            shape: Shape::Path,
            from: Point::ZERO,
            to: Point::new(100.0, 100.0),
            mid: Vec::new(),
            angle: 0.0,
            style: Style::default(),
            seed: 1,
            text: String::new(),
            bind: [None; 2],
            pins: Vec::new(),
            picture: None,
            mirror: [false; 2],
            link: String::new(),
            groups: Vec::new(),
            locked: false,
            note: None,
            crop: None,
            frame: None,
            outline,
            wrap: None,
            force: Vec::new(),
        }
    }

    #[test]
    fn a_moved_point_grows_the_box() {
        let new = moved(&triangle(), &[1], Vec2::new(100.0, 0.0));
        assert_eq!(new.rect(), Rect::new(0.0, 0.0, 200.0, 100.0));
        let (points, _) = nodes(&new).unwrap();
        assert_eq!((points.len(), points[1].at), (3, Point::new(200.0, 0.0)));
    }

    #[test]
    fn points_are_added_and_removed() {
        let (more, numbers) = split(&triangle(), &BTreeSet::from([0, 1])).unwrap();
        assert_eq!((nodes(&more).unwrap().0.len(), numbers), (5, vec![1, 3]));
        let less = removed(&more, &BTreeSet::from([1, 3])).unwrap();
        assert_eq!(nodes(&less).unwrap().0.len(), 3);
        assert!(removed(&less, &BTreeSet::from([0, 1])).is_none());
    }
}
