//! Flowcharts by keyboard, as in Excalidraw (`flowchart.ts`): boxes linked to the selected one,
//! shown while `Ctrl` is held, and walking the chart. No `egui` here, so it can be tested on its
//! own.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use vello_common::kurbo::{Rect, Vec2};

use crate::doc::{Bind, Document, Element, Head, LineShape, Shape};
use crate::links;

/// Room between a box and the one added next to it.
const GAP: f64 = 100.0;
/// Rounding noise: a box a full gap away is not in the way.
const NEAR: f64 = 0.01;
/// How much being off to the side counts against a box when walking.
const SIDEWAYS: f64 = 1.5;
/// Walking: boxes this much farther than the nearest are as good as it.
const TIE: f64 = 0.1;

/// Boxes asked for and not yet put into the drawing.
pub struct Pending {
    pub source: u64,
    way: Vec2,
    /// Where the row of new boxes starts, across the way they go.
    start: f64,
    /// Each new box followed by its arrow.
    pub made: Vec<Arc<Element>>,
}

impl Pending {
    /// The box around the new boxes.
    pub fn area(&self) -> Option<Rect> {
        self.made.iter().filter(|e| !e.shape.is_line()).map(|e| e.rect()).reduce(|a, b| a.union(b))
    }

    /// The first new box.
    pub fn first(&self) -> Option<u64> {
        self.made.first().map(|e| e.id)
    }
}

/// The middle of the side of a box that faces `way`, as a bound end.
fn side(id: u64, way: Vec2) -> Option<Bind> {
    Some(Bind { id, fx: way.x, fy: way.y, inside: false, fixed: false })
}

/// The upright box around a shape as turned on screen.
fn around(e: &Element) -> Rect {
    e.turn().transform_rect_bbox(e.rect())
}

/// The ids of the shapes an arrow joins.
fn joined(e: &Element) -> Option<(u64, u64)> {
    match e.bind {
        [Some(a), Some(b)] if e.shape == Shape::Arrow => Some((a.id, b.id)),
        _ => None,
    }
}

/// Every box of the chart box `id` is in, itself left out.
fn chart(drawing: &Document, id: u64) -> Vec<Arc<Element>> {
    let mut next: HashMap<u64, Vec<u64>> = HashMap::new();
    for (a, b) in drawing.elements.iter().filter_map(|e| joined(e)) {
        next.entry(a).or_default().push(b);
        next.entry(b).or_default().push(a);
    }
    let mut seen = HashSet::from([id]);
    let mut queue = vec![id];
    let mut i = 0;
    while i < queue.len() {
        for &n in next.get(&queue[i]).into_iter().flatten() {
            if seen.insert(n) {
                queue.push(n);
            }
        }
        i += 1;
    }
    drawing.elements.iter().filter(|e| e.id != id && !e.shape.is_line() && seen.contains(&e.id)).cloned().collect()
}

/// The start nearest `ideal` for a row `size` long that lies on none of the `taken` stretches,
/// which are sorted and do not overlap. A tie goes to the far side.
fn free_start(ideal: f64, size: f64, taken: &[(f64, f64)]) -> f64 {
    if taken.iter().all(|&(a, b)| ideal + size <= a || ideal >= b) {
        return ideal;
    }
    let from = std::iter::once(f64::NEG_INFINITY).chain(taken.iter().map(|t| t.1));
    let to = taken.iter().map(|t| t.0).chain(std::iter::once(f64::INFINITY));
    let (mut best, mut off) = (ideal, f64::INFINITY);
    for (a, b) in from.zip(to) {
        if b - a >= size {
            let start = ideal.max(a).min(b - size);
            if (start - ideal).abs() <= off {
                (best, off) = (start, (start - ideal).abs());
            }
        }
    }
    best
}

/// Boxes like box `id` next to it in the direction `way` (one step along an axis), each with an
/// elbow arrow from the one to the other. Asking the same way again, with what was pending, adds
/// one more to the row. The drawing is not changed.
pub fn grow(drawing: &Document, id: u64, way: Vec2, point: Head, before: Option<&Pending>, next: &mut u64) -> Option<Pending> {
    let source = drawing.elements.iter().find(|e| e.id == id && e.shape.is_box() && !e.locked)?;
    let before = before.filter(|p| p.source == id && p.way == way);
    let count = before.map_or(0, |p| p.made.len() / 2) + 1;

    let across = way.x != 0.0;
    let forward = way.x + way.y > 0.0;
    // as (from, to) along the way the boxes go, then across it
    let spans = |r: Rect| if across { ((r.x0, r.x1), (r.y0, r.y1)) } else { ((r.y0, r.y1), (r.x0, r.x1)) };
    let ((head, tail), (low, high)) = spans(source.rect());
    let (long, wide) = (tail - head, high - low);
    let at = if forward { tail + GAP } else { head - GAP - long };
    let zone = if forward { (tail, at + long + GAP) } else { (at - GAP, head) };

    let mut all: Vec<(f64, f64)> = chart(drawing, id)
        .iter()
        .map(|e| spans(around(e)))
        .filter(|((a, b), _)| *a < zone.1 - NEAR && *b > zone.0 + NEAR)
        .map(|(_, (a, b))| (a - GAP, b + GAP))
        .collect();
    all.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut taken: Vec<(f64, f64)> = Vec::new();
    for (a, b) in all {
        match taken.last_mut() {
            Some(last) if a <= last.1 => last.1 = last.1.max(b),
            _ => taken.push((a, b)),
        }
    }

    let step = wide + GAP;
    let row = count as f64 * step - GAP;
    let middle = (low + high) / 2.0;
    let centred = middle - row / 2.0;
    let free = |s: f64| taken.iter().all(|&(a, b)| s + row <= a || s >= b);
    // boxes already shown stay where they are, unless the row fits centred again
    let kept = before.and_then(|p| {
        [centred, p.start, p.start - step]
            .into_iter()
            .filter(|&s| free(s))
            .min_by(|a, b| (a + row / 2.0 - middle).abs().total_cmp(&(b + row / 2.0 - middle).abs()))
    });
    let start = kept.unwrap_or_else(|| free_start(centred, row, &taken));

    let mut made = Vec::with_capacity(count * 2);
    for n in 0..count {
        // ids shown before are used again, so hand-drawn shapes do not jump
        let (new_box, new_line) = match before.and_then(|p| Some((p.made.get(2 * n)?.id, p.made.get(2 * n + 1)?.id))) {
            Some(ids) => ids,
            None => {
                *next += 2;
                (*next - 2, *next - 1)
            }
        };
        let cross = start + n as f64 * step;
        let by = if across { Vec2::new(at - head, cross - low) } else { Vec2::new(cross - low, at - head) };
        let mut added = Element::clone(source);
        (added.id, added.seed) = (new_box, new_box);
        added.text = String::new();
        added.link = String::new();
        added.groups = Vec::new();
        // in no frame until put in: the source's would cut the preview away
        added.frame = None;
        // upright, whatever the source is
        added.angle = 0.0;
        added.map_points(|p| p + by);

        let mut line = added.clone();
        (line.id, line.seed) = (new_line, new_line);
        line.shape = Shape::Arrow;
        (line.from, line.to) = (source.rect().center(), added.rect().center());
        (line.style.line, line.style.tail, line.style.head) = (LineShape::Elbow, Head::None, point);
        line.bind = [side(id, way), side(new_box, -way)];

        made.push(Arc::new(added));
        made.push(Arc::new(line));
    }
    // the arrows are routed with everything in place
    let mut whole: Vec<Arc<Element>> = drawing.elements.iter().cloned().chain(made.iter().cloned()).collect();
    links::update(&mut whole);
    let made = whole.split_off(drawing.elements.len());
    Some(Pending { source: id, way, start, made })
}

/// The box of the chart that lies the way of `way` from shape `id`: straight ahead counts as
/// its distance, off to the side as much farther. Near ties go to one an arrow points to, then
/// to one it comes from, then to the most level.
pub fn walk(drawing: &Document, id: u64, way: Vec2) -> Option<u64> {
    let here = drawing.elements.iter().find(|e| e.id == id)?;
    let across = way.x != 0.0;
    let sign = way.x + way.y;
    // middle and size, along the way then across it
    let parts = |r: Rect| {
        let (c, w, h) = (r.center(), r.width(), r.height());
        if across {
            (c.x, w, c.y, h)
        } else {
            (c.y, h, c.x, w)
        }
    };
    let (main, long, level, wide) = parts(around(here));
    let rank = |other: u64| {
        let to = |a: u64, b: u64| drawing.elements.iter().any(|e| joined(e) == Some((a, b)));
        if to(id, other) {
            0
        } else if to(other, id) {
            1
        } else {
            2
        }
    };
    // (id, distance, middle across)
    let found: Vec<(u64, f64, f64)> = chart(drawing, id)
        .iter()
        .filter(|e| !e.locked)
        .filter_map(|e| {
            let (m, l, c, w) = parts(around(e));
            // of two sizes, the larger counts as near as its closest part
            let ahead = (m - main) * sign - (l - long).abs() / 2.0;
            let aside = ((c - level).abs() - (w - wide).abs() / 2.0).max(0.0);
            (ahead > l.min(long) / 2.0).then(|| (e.id, ahead + (SIDEWAYS * aside).powi(2) / ahead, c))
        })
        .collect();
    let nearest = found.iter().map(|f| f.1).fold(f64::INFINITY, f64::min);
    let reach = nearest + (nearest * TIE).max(1.0);
    found
        .into_iter()
        .filter(|f| f.1 <= reach)
        // whole units, so that boxes set evenly to both sides go by reading order
        .map(|f| ((rank(f.0), (f.2 - level).abs().round(), f.2, f.1), f.0))
        .min_by(|(a, _), (b, _)| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)).then(a.2.total_cmp(&b.2)).then(a.3.total_cmp(&b.3)))
        .map(|(_, id)| id)
}
