//! Duplicate, layer order, flip and restyle, for the selected elements.
//! No `egui` here, so it can be tested on its own.

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use vello_common::kurbo::{Point, Rect, Vec2};

use crate::doc::{Document, Element, LineShape, Prop, Shape, TEXT_SIZES};
use crate::geom;
use crate::links;
use crate::select::Selection;

/// How far a copy lands from its original, right and down, in drawing units.
const OFFSET: Vec2 = Vec2::new(16.0, 16.0);

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Order {
    Back,
    Backward,
    Forward,
    Front,
}

fn chosen(selection: &Selection, drawing: &Document) -> BTreeSet<u64> {
    selection.elements(drawing).map(|e| e.id).collect()
}

/// Copies go on top and become the selection. A copy keeps the wobble of its original.
/// `next`: the first unused number.
pub fn duplicate(selection: &mut Selection, drawing: &mut Document, next: &mut u64) -> bool {
    let picked = chosen(selection, drawing);
    let originals = selection.with_contents(drawing);
    // A copied frame goes clear of its original: laid over it, it would hold the originals too.
    let wide = originals.iter().filter(|e| e.shape == Shape::Frame && picked.contains(&e.id)).map(|e| e.extent().width()).reduce(f64::max);
    let by = wide.map_or(OFFSET, |w| Vec2::new(w + OFFSET.x, 0.0));
    // what a frame brought along is copied but not selected
    let selected: Vec<bool> = originals.iter().map(|e| picked.contains(&e.id)).collect();
    let mut copies: Vec<Element> = originals
        .iter()
        .map(|e| {
            let mut copy = Element::clone(e);
            copy.map_points(|p| p + by);
            copy
        })
        .collect();
    links::renumber(&mut copies, next);
    if copies.is_empty() {
        return false;
    }
    selection.choose(copies.iter().zip(&selected).filter(|(_, mine)| **mine).map(|(e, _)| e.id));
    copies.into_iter().for_each(|copy| drawing.add(copy));
    true
}

/// Move the selection through the drawing order; its own order stays. Returns whether anything moved.
pub fn reorder(selection: &Selection, drawing: &mut Document, order: Order) -> bool {
    let ids = chosen(selection, drawing);
    let mine = |e: &Arc<Element>| ids.contains(&e.id);
    let mut list: Vec<Arc<Element>> = drawing.elements.to_vec();
    match order {
        Order::Back => list.sort_by_key(|e| !mine(e)),
        Order::Front => list.sort_by_key(mine),
        // one place up, from the top down so that a run of selected ones moves together
        Order::Forward => {
            for i in (0..list.len().saturating_sub(1)).rev() {
                if mine(&list[i]) && !mine(&list[i + 1]) {
                    list.swap(i, i + 1);
                }
            }
        }
        Order::Backward => {
            for i in 1..list.len() {
                if mine(&list[i]) && !mine(&list[i - 1]) {
                    list.swap(i, i - 1);
                }
            }
        }
    }
    if list.iter().map(|e| e.id).eq(drawing.elements.iter().map(|e| e.id)) {
        return false;
    }
    drawing.elements = Arc::new(list);
    true
}

/// How much one press changes the letter height, as Excalidraw does.
const TEXT_STEP: f64 = 1.1;

/// The next letter height up or down from `size`.
pub fn stepped(size: f64, larger: bool) -> f64 {
    let size = if larger { size * TEXT_STEP } else { size / TEXT_STEP };
    size.round().clamp(TEXT_SIZES.0, TEXT_SIZES.1)
}

/// Make the letters of each selected text and label a step larger or smaller, each from its
/// own height.
pub fn step_text(selection: &Selection, drawing: &mut Document, larger: bool) -> bool {
    let ids = chosen(selection, drawing);
    let lettered = |e: &Element| ids.contains(&e.id) && e.shape != Shape::Frame && (e.shape == Shape::Text || !e.text.is_empty());
    if !drawing.elements.iter().any(|e| lettered(e) && stepped(e.style.size, larger) != e.style.size) {
        return false;
    }
    for slot in Arc::make_mut(&mut drawing.elements) {
        if lettered(slot) {
            let e = Arc::make_mut(slot);
            e.style.size = stepped(e.style.size, larger);
            e.fit();
        }
    }
    true
}

/// Give the selected shapes a setting, where it means something for them.
pub fn restyle(selection: &Selection, drawing: &mut Document, prop: Prop) -> bool {
    let ids = chosen(selection, drawing);
    // `None`: unchanged. Only chosen shapes are copied
    let restyled = |e: &Element| {
        if !ids.contains(&e.id) || !prop.applies(e.shape) {
            return None;
        }
        let mut new = e.clone();
        prop.apply(&mut new.style);
        // a route's corners mean nothing to a line that is no longer routed
        if e.style.line == LineShape::Elbow && new.style.line != LineShape::Elbow {
            new.mid.clear();
            new.pins.clear();
        }
        // another font or size gives text another box
        new.fit();
        (new != *e).then_some(new)
    };
    if !drawing.elements.iter().any(|e| restyled(e).is_some()) {
        return false;
    }
    for slot in Arc::make_mut(&mut drawing.elements) {
        if let Some(new) = restyled(slot) {
            *slot = Arc::new(new);
        }
    }
    // a wider line keeps more space to its shapes
    links::update(Arc::make_mut(&mut drawing.elements).as_mut_slice());
    true
}

/// Mirror the selection about its middle, left to right or (`across` false) top to bottom.
pub fn flip(selection: &Selection, drawing: &mut Document, across: bool) -> bool {
    // a frame takes what is in it along; the middle is that of the selection alone
    let ids: BTreeSet<u64> = selection.with_contents(drawing).iter().map(|e| e.id).collect();
    let with_width = |e: &Arc<Element>| geom::bounds(e).inflate(e.margin(), e.margin());
    let Some(middle) = selection.elements(drawing).map(with_width).reduce(|a, b| a.union(b)).map(|r| r.center()) else { return false };
    let mirror = |p: Point| if across { Point::new(2.0 * middle.x - p.x, p.y) } else { Point::new(p.x, 2.0 * middle.y - p.y) };
    let mut changed = false;
    for slot in Arc::make_mut(&mut drawing.elements).iter_mut().filter(|e| ids.contains(&e.id)) {
        let mut new = Element::clone(slot);
        new.map_points(mirror);
        // lines carry their turn in their points; a box turns the other way round
        new.angle = -new.angle;
        // a picture's pixels are not points: it has to be told
        if new.picture.is_some() || new.outline.is_some() {
            let side = usize::from(!across);
            new.mirror[side] = !new.mirror[side];
        }
        // an end stays on the mirrored spot of a shape that flips too, and lets go of others
        links::loosen(slot, &mut new, |id| ids.contains(&id));
        new.bind = new.bind.map(|b| b.map(|mut b| {
            if ids.contains(&b.id) {
                if across {
                    b.fx = -b.fx;
                } else {
                    b.fy = -b.fy;
                }
            }
            b
        }));
        if new != **slot {
            *slot = Arc::new(new);
            changed = true;
        }
    }
    if changed {
        links::update(Arc::make_mut(&mut drawing.elements).as_mut_slice());
    }
    changed
}

/// Give the selected pictures full size as seen at `zoom` (one point on screen for each pixel)
/// about their middles. The turn and the mirroring stay.
pub fn original_size(selection: &Selection, drawing: &mut Document, zoom: f64) -> bool {
    size_pictures(selection, drawing, |e, picture| {
        let [l, t, r, b] = crate::crop::window(e);
        Vec2::new(f64::from(picture.width) * (r - l), f64::from(picture.height) * (b - t)) / zoom
    })
}

/// Make each selected picture as large as fits in `room` (drawing units), turn included, about
/// its middle and with its proportions kept.
pub fn fit_size(selection: &Selection, drawing: &mut Document, room: Vec2) -> bool {
    size_pictures(selection, drawing, |e, _| {
        let size = e.rect().size().to_vec2();
        let (sin, cos) = (e.angle.sin().abs(), e.angle.cos().abs());
        let (wide, high) = (size.x * cos + size.y * sin, size.x * sin + size.y * cos);
        let scale = (room.x / wide).min(room.y / high);
        // a picture with no size is left alone
        if scale.is_finite() && scale > 0.0 { size * scale } else { size }
    })
}

/// `fit_size`, then two or more pictures are stood `gap` apart in the rows and the order they
/// had: shrunk about their own middles, they would be left far from each other.
pub fn fit_together(selection: &Selection, drawing: &mut Document, room: Vec2, gap: f64) -> bool {
    let ids = chosen(selection, drawing);
    let boxes = |d: &Document| d.elements.iter().filter(|e| e.picture.is_some() && ids.contains(&e.id)).map(|e| (e.id, geom::bounds(e))).collect::<Vec<(u64, Rect)>>();
    let mut old = boxes(drawing);
    let sized = fit_size(selection, drawing, room);
    let Some(all) = old.iter().map(|b| b.1).reduce(|a, b| a.union(b)) else { return sized };
    if old.len() < 2 {
        return sized;
    }
    let new: HashMap<u64, Rect> = boxes(drawing).into_iter().collect();
    // a row: the pictures whose middles are level with the first one of it
    old.sort_by(|a, b| a.1.center().y.total_cmp(&b.1.center().y));
    let mut rows: Vec<Vec<(u64, Rect)>> = Vec::new();
    for item in old {
        match rows.last_mut() {
            Some(row) if item.1.center().y < row[0].1.y1 => row.push(item),
            _ => rows.push(vec![item]),
        }
    }
    // where each one's box starts, from the corner of the whole block
    let mut places = HashMap::new();
    let (mut wide, mut down) = (0.0_f64, 0.0_f64);
    for row in &mut rows {
        row.sort_by(|a, b| a.1.center().x.total_cmp(&b.1.center().x));
        let high = row.iter().filter_map(|(id, _)| new.get(id)).map(|r| r.height()).fold(0.0, f64::max);
        let mut across = 0.0;
        for (id, _) in row.iter() {
            let Some(r) = new.get(id) else { continue };
            places.insert(*id, Vec2::new(across, down + (high - r.height()) / 2.0));
            across += r.width() + gap;
        }
        wide = wide.max(across - gap);
        down += high + gap;
    }
    let corner = all.center() - Vec2::new(wide, down - gap) / 2.0;
    let mut moved = false;
    for slot in Arc::make_mut(&mut drawing.elements).iter_mut() {
        let (Some(&place), Some(r)) = (places.get(&slot.id), new.get(&slot.id)) else { continue };
        let by = corner + place - r.origin();
        if by.hypot() > 1e-6 {
            let mut shifted = Element::clone(slot);
            (shifted.from, shifted.to) = (shifted.from + by, shifted.to + by);
            *slot = Arc::new(shifted);
            moved = true;
        }
    }
    if moved {
        links::update(Arc::make_mut(&mut drawing.elements).as_mut_slice());
    }
    sized || moved
}

/// Give each selected picture the size `wanted` says, about its middle.
fn size_pictures(selection: &Selection, drawing: &mut Document, wanted: impl Fn(&Element, &crate::picture::Picture) -> Vec2) -> bool {
    let ids = chosen(selection, drawing);
    let mut changed = false;
    for slot in Arc::make_mut(&mut drawing.elements).iter_mut().filter(|e| ids.contains(&e.id)) {
        let Some(picture) = &slot.picture else { continue };
        let full = wanted(slot, picture);
        // rounding of an earlier press is not a change
        if (slot.rect().size().to_vec2() - full).hypot() < 1e-6 * full.hypot() {
            continue;
        }
        let half = full / 2.0;
        let middle = slot.rect().center();
        let mut new = Element::clone(slot);
        (new.from, new.to) = (middle - half, middle + half);
        if new != **slot {
            *slot = Arc::new(new);
            changed = true;
        }
    }
    if changed {
        links::update(Arc::make_mut(&mut drawing.elements).as_mut_slice());
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::{Shape, Style};

    fn drawing(n: u64) -> Document {
        let mut d = Document::default();
        for id in 1..=n {
            let from = Point::new(id as f64 * 100.0, 0.0);
            d.add(Element { id, shape: Shape::Line, from, to: from + Vec2::new(40.0, 10.0), mid: Vec::new(), angle: 0.0, style: Style::default(), seed: id, text: String::new(), bind: [None; 2], pins: Vec::new(), picture: None, mirror: [false; 2], link: String::new(), groups: Vec::new(), locked: false, note: None, crop: None, frame: None, outline: None, wrap: None, force: Vec::new() });
        }
        d
    }

    fn ids(d: &Document) -> Vec<u64> {
        d.elements.iter().map(|e| e.id).collect()
    }

    #[test]
    fn layers_move_together() {
        let mut d = drawing(5);
        let mut s = Selection::default();
        s.choose([2, 3]);
        assert!(reorder(&s, &mut d, Order::Forward) && ids(&d) == [1, 4, 2, 3, 5]);
        assert!(reorder(&s, &mut d, Order::Backward) && ids(&d) == [1, 2, 3, 4, 5]);
        assert!(reorder(&s, &mut d, Order::Front) && ids(&d) == [1, 4, 5, 2, 3]);
        assert!(!reorder(&s, &mut d, Order::Front) && !reorder(&s, &mut d, Order::Forward));
        assert!(reorder(&s, &mut d, Order::Back) && ids(&d) == [2, 3, 1, 4, 5]);
    }

    #[test]
    fn copies_are_new_and_selected() {
        let mut d = drawing(2);
        let mut s = Selection::default();
        let mut next = 10;
        assert!(!duplicate(&mut s, &mut d, &mut next));
        s.choose([1]);
        assert!(duplicate(&mut s, &mut d, &mut next));
        assert_eq!((ids(&d), next), (vec![1, 2, 10], 11));
        assert_eq!(d.elements[2].from, d.elements[0].from + OFFSET);
        assert_eq!(s.elements(&d).map(|e| e.id).collect::<Vec<_>>(), [10]);
    }

    #[test]
    fn restyling_touches_only_what_it_fits() {
        let mut d = drawing(2);
        let mut s = Selection::default();
        s.choose([1]);
        assert!(!restyle(&s, &mut d, Prop::Round(true)) && !restyle(&s, &mut d, Prop::Width(4.0)));
        assert!(restyle(&s, &mut d, Prop::Opacity(50)));
        assert_eq!((d.elements[0].style.opacity, d.elements[1].style.opacity), (50, 100));
        let mut style = Style::default();
        Prop::Background([1, 2, 3]).apply(&mut style);
        assert_eq!((style.fill_color, style.fill), ([1, 2, 3], crate::doc::Fill::Hatch));
    }

    #[test]
    fn flipping_twice_gives_the_same_back() {
        let mut d = drawing(2);
        let mut s = Selection::default();
        assert!(!flip(&s, &mut d, true));
        s.all(&d);
        let before = d.elements.clone();
        assert!(flip(&s, &mut d, true));
        assert!(d.elements[0].from.x > d.elements[1].from.x);
        assert!(flip(&s, &mut d, true));
        assert_eq!(*d.elements, *before);
    }
}
