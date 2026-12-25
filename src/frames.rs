//! Which frame an element is in, as stored in `Element.frame`. An element in a frame is drawn,
//! picked and exported cut to it. No `egui` here.

use std::collections::HashMap;
use std::sync::Arc;

use vello_common::kurbo::{BezPath, Point, Rect, Shape as _};

use crate::doc::{Element, Shape, Style};
use crate::geom;

fn frame_of(elements: &[Arc<Element>], id: u64) -> Option<&Arc<Element>> {
    elements.iter().find(|e| e.id == id && e.shape == Shape::Frame)
}

fn covers(frame: &Element, p: Point) -> bool {
    let p = if frame.angle == 0.0 { p } else { frame.turn().inverse() * p };
    frame.rect().contains(p)
}

/// The topmost unlocked frame under `p` that `but` does not rule out.
pub fn under(elements: &[Arc<Element>], p: Point, but: impl Fn(u64) -> bool) -> Option<u64> {
    elements.iter().rev().find(|e| e.shape == Shape::Frame && !e.locked && !but(e.id) && covers(e, p)).map(|e| e.id)
}

/// Whether the part of `e` at `p` is to be seen.
pub fn shows(elements: &[Arc<Element>], e: &Element, p: Point) -> bool {
    e.frame.and_then(|id| frame_of(elements, id)).is_none_or(|f| covers(f, p))
}

fn outline(frame: &Element) -> BezPath {
    let mut path = frame.rect().to_path(0.1);
    path.apply_affine(frame.turn());
    path
}

/// The outline `e` is cut to, in drawing coordinates. `None`: it is not cut.
pub fn cut(elements: &[Arc<Element>], e: &Element) -> Option<BezPath> {
    frame_of(elements, e.frame?).map(|f| outline(f))
}

/// `cut` for many elements: the frames are looked up once, not once for each.
pub fn cuts(elements: &[Arc<Element>]) -> impl Fn(&Element) -> Option<BezPath> + '_ {
    let frames: HashMap<u64, &Arc<Element>> = elements.iter().filter(|e| e.shape == Shape::Frame).map(|e| (e.id, e)).collect();
    move |e| frames.get(&e.frame?).map(|f| outline(f))
}

/// Forget frames that are gone.
pub fn drop_orphans(elements: &mut [Arc<Element>]) {
    if elements.iter().all(|e| e.frame.is_none()) {
        return;
    }
    let frames: std::collections::HashSet<u64> = elements.iter().filter(|e| e.shape == Shape::Frame).map(|e| e.id).collect();
    for slot in elements.iter_mut() {
        if slot.frame.is_some_and(|f| !frames.contains(&f)) {
            Arc::make_mut(slot).frame = None;
        }
    }
}

/// Elements just put on the drawing join the frame under `at`, else under their own middle.
/// One that came along with its frame stays in that.
pub fn adopt(elements: &mut [Arc<Element>], ids: &[u64], at: Option<Point>) {
    for i in 0..elements.len() {
        let e = &elements[i];
        if !ids.contains(&e.id) || e.shape == Shape::Frame || e.frame.is_some_and(|f| ids.contains(&f)) {
            continue;
        }
        let p = at.unwrap_or_else(|| geom::bounds(e).center());
        let frame = under(elements, p, |f| ids.contains(&f));
        if elements[i].frame != frame {
            Arc::make_mut(&mut elements[i]).frame = frame;
        }
    }
}

/// Room between a new frame and what it was put round, as in Excalidraw.
const PADDING: f64 = 16.0;

/// Whether these can be put in a new frame: something is chosen, and no frame is among it.
pub fn can_wrap(elements: &[Arc<Element>], ids: &[u64]) -> bool {
    !ids.is_empty() && !elements.iter().any(|e| e.shape == Shape::Frame && ids.contains(&e.id))
}

/// Put a frame numbered `id` round the elements `ids` and make them its members. It goes just
/// under the lowest of them.
pub fn wrap(elements: &mut Vec<Arc<Element>>, ids: &[u64], id: u64, style: Style) -> bool {
    if !can_wrap(elements, ids) {
        return false;
    }
    let area = elements.iter().filter(|e| ids.contains(&e.id)).map(|e| geom::bounds(e)).reduce(|a, b| a.union(b));
    let (Some(area), Some(lowest)) = (area, elements.iter().position(|e| ids.contains(&e.id))) else { return false };
    for slot in elements.iter_mut() {
        if ids.contains(&slot.id) {
            Arc::make_mut(slot).frame = Some(id);
        }
    }
    let area = area.inflate(PADDING, PADDING);
    let mut frame = crate::mermaid::blank(Shape::Frame, area.origin(), Point::new(area.x1, area.y1), style);
    (frame.id, frame.seed) = (id, id);
    elements.insert(lowest, Arc::new(frame));
    true
}

/// The frame and its members, when `ids` is one frame alone that has any.
pub fn contents(elements: &[Arc<Element>], ids: &[u64]) -> Option<(u64, Vec<u64>)> {
    let &[id] = ids else { return None };
    frame_of(elements, id)?;
    let members: Vec<u64> = elements.iter().filter(|e| e.frame == Some(id) && !e.locked).map(|e| e.id).collect();
    (!members.is_empty()).then_some((id, members))
}

/// Let the members of the frame `id` go; they stay where they are.
pub fn release(elements: &mut [Arc<Element>], members: &[u64]) {
    for slot in elements.iter_mut().filter(|e| members.contains(&e.id)) {
        Arc::make_mut(slot).frame = None;
    }
}

/// A frame that is new or resized takes what is wholly inside it and lets go of what it no
/// longer touches.
pub fn retake(elements: &mut [Arc<Element>], id: u64) {
    let Some(area) = frame_of(elements, id).map(|f| geom::bounds(f)) else { return };
    for slot in elements.iter_mut() {
        if slot.shape == Shape::Frame || slot.locked {
            continue;
        }
        let r = geom::bounds(slot);
        if slot.frame.is_none() && holds(area, r) {
            Arc::make_mut(slot).frame = Some(id);
        } else if slot.frame == Some(id) && !area.overlaps(r) {
            Arc::make_mut(slot).frame = None;
        }
    }
}

/// `retake` for every frame whose size differs from what it was `before`.
pub fn resized(elements: &mut [Arc<Element>], before: &[Arc<Element>]) {
    let changed: Vec<u64> = elements
        .iter()
        .filter(|e| e.shape == Shape::Frame)
        .filter(|e| frame_of(before, e.id).is_some_and(|old| (old.rect().size() - e.rect().size()).to_vec2().hypot() > 1e-6))
        .map(|e| e.id)
        .collect();
    changed.into_iter().for_each(|id| retake(elements, id));
}

fn holds(area: Rect, r: Rect) -> bool {
    r.x0 >= area.x0 && r.y0 >= area.y0 && r.x1 <= area.x1 && r.y1 <= area.y1
}

/// Drawings saved before membership was stored: what lies wholly inside a frame is in it.
pub fn assume(elements: &mut [Element]) {
    let frames: Vec<(u64, Rect)> = elements.iter().filter(|e| e.shape == Shape::Frame).map(|e| (e.id, geom::bounds(e))).collect();
    for e in elements.iter_mut().filter(|e| e.shape != Shape::Frame) {
        let r = geom::bounds(e);
        e.frame = frames.iter().rev().find(|(_, area)| holds(*area, r)).map(|(id, _)| *id);
    }
}
