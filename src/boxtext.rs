//! Moving words between a text and a shape's label: take a label out, put a text in, or draw
//! a box round a text. As Excalidraw's `actionBoundText`. No `egui` in the first part.

use std::sync::Arc;

use vello_common::kurbo::{Point, Rect, Vec2};

use crate::doc::{Document, Element, Fill, Shape, Style, TextAlign, VAlign};
use crate::select::Selection;

/// Space between a new box and its text, sideways (each side) and above and below.
const SIDE: f64 = 9.0;
const ABOVE: f64 = 8.0;

/// A box or a line that can carry a label; not a note or a frame.
fn holder(e: &Element) -> bool {
    (e.shape.is_box() && e.shape != Shape::Frame && e.note.is_none()) || e.shape.is_line()
}

fn labelled(e: &Element) -> bool {
    holder(e) && !e.text.is_empty()
}

fn chosen<'a>(selection: &'a Selection, drawing: &'a Document) -> Vec<&'a Arc<Element>> {
    selection.elements(drawing).collect()
}

pub fn can_unbind(selection: &Selection, drawing: &Document) -> bool {
    selection.elements(drawing).any(|e| labelled(e))
}

/// The text and the shape without a label, when those two are what is selected.
fn pair(selection: &Selection, drawing: &Document) -> Option<(u64, u64)> {
    let two = chosen(selection, drawing);
    let [a, b] = two.as_slice() else { return None };
    let (text, shape) = if a.shape == Shape::Text { (a, b) } else { (b, a) };
    (text.shape == Shape::Text && holder(shape) && shape.text.is_empty()).then_some((text.id, shape.id))
}

pub fn can_bind(selection: &Selection, drawing: &Document) -> bool {
    pair(selection, drawing).is_some()
}

pub fn can_box(selection: &Selection, drawing: &Document) -> bool {
    selection.elements(drawing).any(|e| e.shape == Shape::Text)
}

/// The label of `e` as a text of its own, where it stood and broken into the same lines.
fn taken_out(e: &Element, id: u64) -> Element {
    let size = crate::label::size(e);
    let room = crate::label::room(e);
    let words = crate::text::wrap(&e.text, e.style.face, size, room);
    let extent = crate::text::measure(&words, e.style.face, size);
    let high = crate::text::wrapped_height(&e.text, e.style.face, size, room);
    let corner = crate::label::corner(e, high);
    let centre = e.turn() * Point::new(corner.x + room / 2.0, corner.y + high / 2.0);
    let from = centre - Vec2::new(extent.x / 2.0, extent.y / 2.0);
    let align = if e.style.align == TextAlign::Auto { TextAlign::Centre } else { e.style.align };
    let style = Style { stroke: e.ink(), ink: None, fill: Fill::None, size, align, ..e.style };
    let mut text = crate::mermaid::blank(Shape::Text, from, from + extent, style);
    (text.id, text.seed) = (id, id);
    text.text = words;
    text.angle = e.angle;
    text.groups = e.groups.clone();
    text.frame = e.frame;
    text
}

/// Every selected label becomes a text just above its shape; the texts are then selected.
pub fn unbind(selection: &mut Selection, drawing: &mut Document, next: &mut u64) -> bool {
    let ids: Vec<u64> = selection.elements(drawing).filter(|e| labelled(e)).map(|e| e.id).collect();
    if ids.is_empty() {
        return false;
    }
    let elements = Arc::make_mut(&mut drawing.elements);
    let mut made = Vec::new();
    for id in ids {
        let Some(at) = elements.iter().position(|e| e.id == id) else { continue };
        let text = taken_out(&elements[at], *next);
        made.push(*next);
        *next += 1;
        Arc::make_mut(&mut elements[at]).text.clear();
        elements.insert(at + 1, Arc::new(text));
    }
    selection.choose(made);
    true
}

/// The selected text becomes the label of the selected shape, which grows taller to hold it.
/// Arrows attached to the text go to the shape.
pub fn bind(selection: &mut Selection, drawing: &mut Document) -> bool {
    let Some((from, to)) = pair(selection, drawing) else { return false };
    let elements = Arc::make_mut(&mut drawing.elements);
    let Some(at) = elements.iter().position(|e| e.id == from) else { return false };
    let text = elements.remove(at);
    for slot in elements.iter_mut() {
        if slot.id == to {
            let e = Arc::make_mut(slot);
            e.text = text.text.clone();
            (e.style.face, e.style.size) = (text.style.face, text.style.size);
            e.style.ink = (text.style.stroke != e.style.stroke).then_some(text.style.stroke);
            (e.style.align, e.style.valign) = (TextAlign::Auto, VAlign::Middle);
            if e.link.is_empty() {
                e.link = text.link.clone();
            }
            if e.shape.is_box() {
                let need = crate::text::wrapped_height(&e.text, e.style.face, e.style.size, crate::label::room(e)) + 2.0 * ABOVE;
                let rect = e.rect();
                if need > rect.height() {
                    let grown = Rect::from_center_size(rect.center(), (rect.width(), need));
                    (e.from, e.to) = (grown.origin(), Point::new(grown.x1, grown.y1));
                }
            }
        }
        if slot.bind.iter().flatten().any(|b| b.id == from) {
            let e = Arc::make_mut(slot);
            let own = e.id;
            for end in &mut e.bind {
                if let Some(b) = end.as_mut().filter(|b| b.id == from) {
                    b.id = to;
                    // a line cannot be attached to itself
                    if own == to {
                        *end = None;
                    }
                }
            }
        }
    }
    crate::links::update(elements.as_mut_slice());
    selection.choose([to]);
    true
}

/// Each selected text becomes the label of a new rectangle round it. The rectangle takes the
/// text's number, so arrows stay attached.
pub fn put_in_box(selection: &Selection, drawing: &mut Document, style: Style) -> bool {
    if !can_box(selection, drawing) {
        return false;
    }
    let ids: Vec<u64> = selection.elements(drawing).filter(|e| e.shape == Shape::Text).map(|e| e.id).collect();
    let elements = Arc::make_mut(&mut drawing.elements);
    for slot in elements.iter_mut().filter(|e| ids.contains(&e.id)) {
        let e = Arc::make_mut(slot);
        let around = e.rect().inflate(SIDE, ABOVE);
        e.style = Style {
            stroke: e.style.stroke,
            ink: None,
            fill: Fill::None,
            face: e.style.face,
            size: e.style.size,
            align: e.style.align,
            valign: VAlign::Middle,
            ..style
        };
        e.shape = Shape::Rectangle;
        e.wrap = None;
        (e.from, e.to) = (around.origin(), Point::new(around.x1, around.y1));
    }
    crate::links::update(elements.as_mut_slice());
    true
}

impl crate::app::App {
    pub(crate) fn unbind_text(&mut self) {
        let mut next = self.next_seed;
        self.edit(|s, d| unbind(s, d, &mut next));
        self.next_seed = next;
    }

    pub(crate) fn bind_text(&mut self) {
        self.edit(bind);
    }

    /// Texts of a fixed width become as wide as their longest line again.
    pub(crate) fn auto_width(&mut self) {
        self.edit(|s, d| {
            let ids: Vec<u64> = s.elements(d).filter(|e| e.wrap.is_some()).map(|e| e.id).collect();
            if ids.is_empty() {
                return false;
            }
            let elements = Arc::make_mut(&mut d.elements);
            for slot in elements.iter_mut().filter(|e| ids.contains(&e.id)) {
                let e = Arc::make_mut(slot);
                e.wrap = None;
                e.fit();
            }
            crate::links::update(elements.as_mut_slice());
            true
        });
    }

    pub(crate) fn box_text(&mut self) {
        let style = self.style;
        self.edit(|s, d| put_in_box(s, d, style));
    }
}
