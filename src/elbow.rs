//! Elbow arrows: a route of level and upright pieces between the two ends, going round the
//! shapes they are attached to. The router follows Excalidraw's (`elbowArrow.ts`): an L or Z
//! when one fits, otherwise a search on a grid laid out from boxes round the two shapes.
//! No `egui` here, so it can be tested on its own.

use vello_common::kurbo::{Point, Rect, Vec2};

use crate::doc::{Bind, Element, Head};
use crate::{geom, links};

/// Room kept round an attached shape.
const PAD: f64 = 40.0;
/// Points nearer than this count as one.
const SAME: f64 = 1.0;
/// A leg of an L or Z that carries an arrowhead is longer than this.
const HEAD: f64 = 16.0;
/// Space between an outline and an attached end, half the line's width not counted.
const GAP: f64 = 5.0;
/// An end dropped this near the middle of a shape (share of its half sides) has not chosen a side.
const MIDDLE: f64 = 0.5;

const UP: Vec2 = Vec2::new(0.0, -1.0);
const DOWN: Vec2 = Vec2::new(0.0, 1.0);
const LEFT: Vec2 = Vec2::new(-1.0, 0.0);
const RIGHT: Vec2 = Vec2::new(1.0, 0.0);

fn level(h: Vec2) -> bool {
    h.x != 0.0
}

/// The one of the four directions nearest to `v`.
fn heading(v: Vec2) -> Vec2 {
    if v.x.abs() > v.y.abs() {
        if v.x > 0.0 { RIGHT } else { LEFT }
    } else if v.y < 0.0 {
        UP
    } else {
        DOWN
    }
}

/// Which side of `area` the point `p` is on.
fn side_of(area: Rect, p: Point) -> Vec2 {
    let (left, right, top, bottom) = (area.x0 - p.x, p.x - area.x1, area.y0 - p.y, p.y - area.y1);
    let (ox, oy) = (left.max(right).max(0.0), top.max(bottom).max(0.0));
    if ox == 0.0 && oy == 0.0 {
        heading(p - area.center())
    } else if oy > ox {
        if top > 0.0 { UP } else { DOWN }
    } else if left > 0.0 {
        LEFT
    } else {
        RIGHT
    }
}

fn holds(b: Rect, p: Point) -> bool {
    p.x >= b.x0 && p.x <= b.x1 && p.y >= b.y0 && p.y <= b.y1
}

/// `holds` without the edge: a route may run along the edge of a box it keeps out of.
fn within(b: Rect, p: Point) -> bool {
    p.x > b.x0 && p.x < b.x1 && p.y > b.y0 && p.y < b.y1
}

fn touches(a: Point, b: Point, area: Rect) -> bool {
    a.x.min(b.x) <= area.x1 && a.x.max(b.x) >= area.x0 && a.y.min(b.y) <= area.y1 && a.y.max(b.y) >= area.y0
}

/// `b` grown by `front` on the side that `h` points to and by `rest` on the other three.
fn grown(b: Rect, h: Vec2, front: f64, rest: f64) -> Rect {
    let by = |side: Vec2| if side == h { front } else { rest };
    Rect::new(b.x0 - by(LEFT), b.y0 - by(UP), b.x1 + by(RIGHT), b.y1 + by(DOWN))
}

/// One end of a route.
#[derive(Clone, Copy)]
struct End<'a> {
    at: Point,
    /// The way the line leaves it.
    out: Vec2,
    shape: Option<&'a Element>,
    /// It carries an arrowhead.
    head: bool,
}

impl End<'_> {
    fn gap(&self) -> f64 {
        self.shape.map_or(0.0, |s| GAP + s.style.width / 2.0)
    }

    /// The box the route keeps out of at this end: the shape with a little room, more in front.
    fn close(&self) -> Rect {
        match self.shape {
            Some(s) => grown(geom::bounds(s), self.out, self.gap() * if self.head { 6.0 } else { 2.0 }, 1.0),
            None => self.tiny(),
        }
    }

    fn tiny(&self) -> Rect {
        Rect::from_center_size(self.at, (4.0, 4.0))
    }
}

/// Two boxes round the ends that grow towards each other and meet half way.
fn meeting(a: Rect, b: Rect, all: Rect, a_pad: [f64; 4], b_pad: [f64; 4], overlap: bool, ends: [&End; 2]) -> [Rect; 2] {
    let raw = |end: &End, or: Rect| end.shape.map_or(or, geom::bounds);
    let (se, ee) = (raw(ends[0], a), raw(ends[1], b));
    // pads are top, right, bottom, left
    let grow = |a: Rect, b: Rect, se: Rect, ee: Rect, [up, right, down, left]: [f64; 4]| {
        let beside_y = a.y0 > b.y1 || a.y1 < b.y0;
        let beside_x = a.x0 > b.x1 || a.x1 < b.x0;
        let x0 = if a.x0 > b.x1 {
            let half = (se.x0 + ee.x1) / 2.0;
            if beside_y { half.min(a.x0 - left) } else { half }
        } else if a.x0 > b.x0 {
            a.x0 - left
        } else {
            all.x0 - left
        };
        let y0 = if a.y0 > b.y1 {
            let half = (se.y0 + ee.y1) / 2.0;
            if beside_x { half.min(a.y0 - up) } else { half }
        } else if a.y0 > b.y0 {
            a.y0 - up
        } else {
            all.y0 - up
        };
        let x1 = if a.x1 < b.x0 {
            let half = (se.x1 + ee.x0) / 2.0;
            if beside_y { half.max(a.x1 + right) } else { half }
        } else if a.x1 < b.x1 {
            a.x1 + right
        } else {
            all.x1 + right
        };
        let y1 = if a.y1 < b.y0 {
            let half = (se.y1 + ee.y0) / 2.0;
            if beside_x { half.max(a.y1 + down) } else { half }
        } else if a.y1 < b.y1 {
            a.y1 + down
        } else {
            all.y1 + down
        };
        Rect { x0, y0, x1, y1 }
    };
    let first = grow(a, b, se, ee, a_pad);
    let second = grow(b, a, ee, se, b_pad);
    let both = first.union(second);
    let crowded = first.width() + second.width() > both.width() + 1e-9 && first.height() + second.height() > both.height() + 1e-9;
    if overlap || !crowded {
        return [first, second];
    }
    // boxes that lie diagonally: cut the shared corner so the route hugs the nearer one
    let middle = second.center();
    let (tl, tr, bl) = (Point::new(a.x0, a.y0), Point::new(a.x1, a.y0), Point::new(a.x0, a.y1));
    let turns = |p: Point, q: Point| (p - middle).cross(q - middle) > 0.0;
    let upright = |x: f64, l: Rect, r: Rect| [Rect { x1: x, ..l }, Rect { x0: x, ..r }];
    if b.x0 > a.x1 && a.y0 > b.y1 {
        let (x, y) = ((first.x1 + second.x0) / 2.0, (second.y1 + first.y0) / 2.0);
        if turns(tr, bl) { upright(x, first, second) } else { [Rect { y0: y, ..first }, Rect { y1: y, ..second }] }
    } else if a.x1 < b.x0 && a.y1 < b.y0 {
        let (x, y) = ((first.x1 + second.x0) / 2.0, (first.y1 + second.y0) / 2.0);
        if turns(tl, Point::new(a.x1, a.y1)) { [Rect { y1: y, ..first }, Rect { y0: y, ..second }] } else { upright(x, first, second) }
    } else if a.x0 > b.x1 && a.y1 < b.y0 {
        let (x, y) = ((second.x1 + first.x0) / 2.0, (first.y1 + second.y0) / 2.0);
        if turns(tr, bl) { [Rect { x0: x, ..first }, Rect { x1: x, ..second }] } else { [Rect { y1: y, ..first }, Rect { y0: y, ..second }] }
    } else if a.x0 > b.x1 && a.y0 > b.y1 {
        let (x, y) = ((second.x1 + first.x0) / 2.0, (second.y1 + first.y0) / 2.0);
        if turns(tl, Point::new(a.x1, a.y1)) { [Rect { x0: x, ..first }, Rect { x1: x, ..second }] } else { [Rect { y0: y, ..first }, Rect { y1: y, ..second }] }
    } else {
        [first, second]
    }
}

/// An L (one corner) or Z (two) between two attached shapes, if it stays clear of both.
fn simple(start: &End, end: &End) -> Option<Vec<Point>> {
    let (s, e) = (start.shape?, end.shape?);
    let one_corner = level(start.out) != level(end.out);
    if s.id == e.id || (!one_corner && start.out != -end.out) {
        return None;
    }
    let ahead = (end.at - start.at).dot(start.out);
    let (first, last) = if one_corner {
        (ahead, (start.at - end.at).dot(end.out))
    } else {
        let mut first = ahead / 2.0;
        if start.head != end.head {
            let with_head = (ahead / 2.0).max(PAD.min(ahead));
            first = if start.head { with_head } else { ahead - with_head };
        }
        (first, ahead - first)
    };
    if first <= if start.head { HEAD } else { 0.0 } || last <= if end.head { HEAD } else { 0.0 } {
        return None;
    }
    let (a, b) = (start.at + start.out * first, end.at + end.out * last);
    let room = |x: &Element, gap: f64| geom::bounds(x).inflate(gap, gap);
    let (sb, eb) = (room(s, start.gap()), room(e, end.gap()));
    let blocked = touches(start.at, a, eb) || touches(a, b, sb) || touches(a, b, eb) || touches(b, end.at, sb);
    (!blocked).then(|| vec![start.at, a, b, end.at])
}

#[derive(Clone, Copy)]
struct Node {
    at: Point,
    cost: f64,
    total: f64,
    from: Option<usize>,
    open: bool,
    done: bool,
}

/// How many corners are still needed from `a`, heading `ah`, to reach `b` leaving it by `bh`.
fn corners_left(a: Point, b: Point, ah: Vec2, bh: Vec2) -> f64 {
    // turned so that the end is left by going right
    let turn = |v: Vec2| {
        if bh == RIGHT {
            v
        } else if bh == LEFT {
            Vec2::new(-v.x, v.y)
        } else if bh == UP {
            Vec2::new(-v.y, v.x)
        } else {
            Vec2::new(v.y, v.x)
        }
    };
    let (h, d) = (turn(ah), turn(b - a));
    if h.x > 0.0 {
        if d.x <= 0.0 { 4.0 } else if d.y == 0.0 { 0.0 } else { 2.0 }
    } else if h.x < 0.0 {
        if d.y == 0.0 { 4.0 } else { 2.0 }
    } else if d.y * h.y > 0.0 && d.x > 0.0 {
        1.0
    } else {
        3.0
    }
}

/// A* over the lines of `xs` and `ys`, corners costing far more than length.
fn search(xs: &[f64], ys: &[f64], start: Point, end: Point, from: &End, to: &End, walls: &[Rect], closed: &[Point]) -> Option<Vec<Point>> {
    let (cols, rows) = (xs.len(), ys.len());
    let mut nodes: Vec<Node> = ys
        .iter()
        .flat_map(|&y| xs.iter().map(move |&x| Node { at: Point::new(x, y), cost: 0.0, total: 0.0, from: None, open: false, done: false }))
        .collect();
    let find = |nodes: &[Node], p: Point| nodes.iter().position(|n| n.at == p);
    let (first, last) = (find(&nodes, start)?, find(&nodes, end)?);
    for &p in closed {
        if let Some(i) = find(&nodes, p) {
            nodes[i].done = true;
        }
    }
    nodes[first].done = false;
    nodes[first].open = true;
    let bend = (end.x - start.x).abs() + (end.y - start.y).abs();
    let bend = bend.max(1.0);
    loop {
        let now = (0..nodes.len()).filter(|&i| nodes[i].open && !nodes[i].done).min_by(|&a, &b| nodes[a].total.total_cmp(&nodes[b].total))?;
        if now == last {
            let mut path = vec![nodes[now].at];
            let mut at = now;
            while let Some(before) = nodes[at].from {
                path.push(nodes[before].at);
                at = before;
            }
            path.reverse();
            return Some(path);
        }
        nodes[now].done = true;
        let (col, row) = (now % cols, now / cols);
        let sides = [(row > 0).then(|| (now - cols, UP)), (col + 1 < cols).then(|| (now + 1, RIGHT)), (row + 1 < rows).then(|| (now + cols, DOWN)), (col > 0).then(|| (now - 1, LEFT))];
        for (next, way) in sides.into_iter().flatten() {
            if nodes[next].done || walls.iter().any(|&w| within(w, nodes[now].at.midpoint(nodes[next].at))) {
                continue;
            }
            let before = nodes[now].from.map_or(from.out, |p| heading(nodes[now].at - nodes[p].at));
            if way == -before || (next == first && way == from.out) || (next == last && way == to.out) {
                continue;
            }
            let step = nodes[next].at - nodes[now].at;
            let cost = nodes[now].cost + step.x.abs() + step.y.abs() + if way == before { 0.0 } else { bend.powi(3) };
            if !nodes[next].open || cost < nodes[next].cost {
                let rest = nodes[last].at - nodes[next].at;
                let guess = rest.x.abs() + rest.y.abs() + corners_left(nodes[next].at, nodes[last].at, way, to.out) * bend.powi(2);
                let n = &mut nodes[next];
                (n.open, n.from, n.cost, n.total) = (true, Some(now), cost, cost + guess);
            }
        }
    }
}

/// The long way: a grid through boxes round both ends.
fn around(start: &End, end: &End) -> Option<Vec<Point>> {
    let (sc, ec) = (start.close(), end.close());
    let padded = |x: &End| x.shape.map_or(x.tiny(), |s| geom::bounds(s).inflate(PAD, PAD));
    let overlap = holds(padded(end), start.at) || holds(padded(start), end.at);
    let (a, b) = if overlap { (start.tiny(), end.tiny()) } else { (sc, ec) };
    let all = a.union(b);
    let none = start.shape.is_none() && end.shape.is_none();
    // top, right, bottom, left
    let pads = |x: &End| {
        // a free end still counts the plain gap once the other end is attached
        let gap = x.shape.map_or(GAP, |_| x.gap());
        let front = if none { 0.0 } else if overlap { PAD } else { PAD - gap * if x.head { 6.0 } else { 2.0 } };
        let rest = if overlap { 0.0 } else { PAD };
        [UP, RIGHT, DOWN, LEFT].map(|side| if side == x.out { front } else { rest })
    };
    let boxes = meeting(a, b, all, pads(start), pads(end), overlap, [start, end]);
    // where the line leaves each box
    let door = |b: Rect, x: &End| {
        if x.out == RIGHT {
            Point::new(b.x1, x.at.y)
        } else if x.out == LEFT {
            Point::new(b.x0, x.at.y)
        } else if x.out == DOWN {
            Point::new(x.at.x, b.y1)
        } else {
            Point::new(x.at.x, b.y0)
        }
    };
    let (sd, ed) = (door(boxes[0], start), door(boxes[1], end));
    let (mut xs, mut ys) = (vec![all.x0, all.x1], vec![all.y0, all.y1]);
    for x in [start, end] {
        if level(x.out) { ys.push(x.at.y) } else { xs.push(x.at.x) }
    }
    for b in boxes {
        xs.extend([b.x0, b.x1]);
        ys.extend([b.y0, b.y1]);
    }
    for list in [&mut xs, &mut ys] {
        list.sort_by(f64::total_cmp);
        list.dedup();
    }
    let on_grid = |p: Point| xs.contains(&p.x) && ys.contains(&p.y);
    let (from, to) = (if on_grid(sd) { sd } else { start.at }, if on_grid(ed) { ed } else { end.at });
    let closed: Vec<Point> = [start, end].iter().filter(|x| x.shape.is_some()).map(|x| x.at).collect();
    let squeezed = within(boxes[1], sd) || within(boxes[0], ed);
    let walls: &[Rect] = if squeezed { &[] } else { &boxes };
    let mut path = search(&xs, &ys, from, to, start, end, walls, &closed)?;
    if from != start.at {
        path.insert(0, start.at);
    }
    if to != end.at {
        path.push(end.at);
    }
    Some(path)
}

/// Whether the piece `a`-`b` runs level rather than upright.
pub(crate) fn flat(a: Point, b: Point) -> bool {
    (a.y - b.y).abs() < (a.x - b.x).abs() || (a.y - b.y).abs() < 0.01
}

/// The route through the pinned pieces in turn, joined by square corners. Shapes are not
/// avoided: a pin is taken as it is.
fn chain(start: &End, end: &End, pins: &[[Point; 2]]) -> Vec<Point> {
    let mut points = vec![start.at];
    let (mut prev, mut level_pin) = (start.at, true);
    for &[a, b] in pins {
        level_pin = flat(a, b);
        let corner = if level_pin { Point::new(prev.x, a.y) } else { Point::new(a.x, prev.y) };
        points.extend([corner, a, b]);
        prev = b;
    }
    // into an attached end the way it leaves its shape; into a free one across the last pin
    let upright = if end.shape.is_some() { !level(end.out) } else { !level_pin };
    points.push(if upright { Point::new(end.at.x, prev.y) } else { Point::new(prev.x, end.at.y) });
    points.push(end.at);
    points
}

/// Where an attached end starts from, and which way it goes, to reach a pinned piece without
/// crossing its own shape: along the piece's own line if that meets the shape, else out of the
/// side that faces it. `far`: the end of the piece further along the line from this end.
fn toward_pin(shape: &Element, spot: Point, pin: [Point; 2], far: Point, gap: f64) -> (Point, Vec2) {
    let centre = shape.rect().center();
    if flat(pin[0], pin[1]) {
        let y = pin[0].y;
        if y > links::exit(shape, centre, UP, gap).y && y < links::exit(shape, centre, DOWN, gap).y {
            (Point::new(centre.x, y), if far.x < centre.x { LEFT } else { RIGHT })
        } else {
            (spot, if y < centre.y { UP } else { DOWN })
        }
    } else {
        let x = pin[0].x;
        if x > links::exit(shape, centre, LEFT, gap).x && x < links::exit(shape, centre, RIGHT, gap).x {
            (Point::new(x, centre.y), if far.y < centre.y { UP } else { DOWN })
        } else {
            (spot, if x < centre.x { LEFT } else { RIGHT })
        }
    }
}

/// Drop repeated and straight-through points and square up anything left slanting.
fn tidy(mut points: Vec<Point>) -> Vec<Point> {
    let flat = |a: Point, b: Point| (a.y - b.y).abs() < (a.x - b.x).abs();
    if points.len() >= 4 {
        let all = points.clone();
        points = (0..all.len()).filter(|&i| i == 0 || i + 1 == all.len() || all[i - 1].distance(all[i]) > SAME).map(|i| all[i]).collect();
    }
    let mut out = vec![points[0]];
    for &p in &points[1..] {
        let last = out[out.len() - 1];
        if (p.x - last.x).abs() > 0.01 && (p.y - last.y).abs() > 0.01 {
            let was_level = out.len() < 2 || flat(out[out.len() - 2], last);
            out.push(if was_level { Point::new(p.x, last.y) } else { Point::new(last.x, p.y) });
        }
        out.push(p);
    }
    let mut i = 1;
    while i + 1 < out.len() {
        let (a, b, c) = (out[i - 1], out[i], out[i + 1]);
        let straight = ((a.x - b.x).abs() <= 0.01 && (b.x - c.x).abs() <= 0.01) || ((a.y - b.y).abs() <= 0.01 && (b.y - c.y).abs() <= 0.01);
        if straight {
            out.remove(i);
        } else {
            i += 1;
        }
    }
    out
}

/// The way an attached end leaves its shape: by the side it was dropped nearest to, or, from
/// near the middle, by the side facing `toward`.
fn leaves(shape: &Element, bind: Bind, toward: Point) -> Vec2 {
    if bind.fx.abs().max(bind.fy.abs()) < MIDDLE {
        return side_of(geom::bounds(shape), toward);
    }
    let side = if bind.fx.abs() >= bind.fy.abs() { Vec2::new(bind.fx.signum(), 0.0) } else { Vec2::new(0.0, bind.fy.signum()) };
    heading(shape.turn() * side.to_point() - shape.turn() * Point::ZERO)
}

/// Lay out `line` again: put its attached ends on their shapes and route between the ends.
pub fn lay(line: &mut Element, shapes: [Option<&Element>; 2]) {
    let heads = [line.style.tail != Head::None, line.style.head != Head::None];
    let spot = |k: usize, at: Point| match (shapes[k], line.bind[k]) {
        (Some(s), Some(b)) => links::focus(s, b),
        _ => at,
    };
    let spots = [spot(0, line.from), spot(1, line.to)];
    let end = |k: usize| {
        let other = spots[1 - k];
        match (shapes[k], line.bind[k]) {
            (Some(s), Some(b)) => {
                let gap = GAP + line.style.width / 2.0;
                let pin = if k == 0 { line.pins.first().map(|&p| (p, p[1])) } else { line.pins.last().map(|&p| (p, p[0])) };
                let (from, out) = match pin {
                    Some((pin, far)) => toward_pin(s, spots[k], pin, far, gap),
                    None => (spots[k], leaves(s, b, other)),
                };
                End { at: links::exit(s, from, out, gap), out, shape: Some(s), head: heads[k] }
            }
            _ => End { at: spots[k], out: heading(other - spots[k]), shape: None, head: heads[k] },
        }
    };
    let (a, b) = (end(0), end(1));
    let route = if line.pins.is_empty() { simple(&a, &b).or_else(|| around(&a, &b)).unwrap_or_else(|| vec![a.at, b.at]) } else { chain(&a, &b, &line.pins) };
    let points = tidy(route);
    (line.from, line.to) = (a.at, b.at);
    line.mid = points[1..points.len() - 1].to_vec();
}
