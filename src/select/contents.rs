//! What a frame holds: the unlocked elements wholly inside it. Nothing is stored; it is worked
//! out when the frame is moved, copied or deleted. No `egui` here.

use std::collections::BTreeSet;
use std::sync::Arc;

use vello_common::kurbo::Rect;

use super::Selection;
use crate::doc::{Document, Element, Shape};
use crate::geom;

/// What lies wholly inside the frames among `ids` and is not one of `ids` itself.
pub(super) fn contents(drawing: &Document, ids: &BTreeSet<u64>) -> Vec<Arc<Element>> {
    let frames: Vec<Rect> = drawing.elements.iter().filter(|e| e.shape == Shape::Frame && ids.contains(&e.id)).map(|e| e.extent()).collect();
    if frames.is_empty() {
        return Vec::new();
    }
    let within = |r: Rect| frames.iter().any(|f| r.x0 >= f.x0 && r.y0 >= f.y0 && r.x1 <= f.x1 && r.y1 <= f.y1);
    drawing.elements.iter().filter(|e| !e.locked && !ids.contains(&e.id) && within(e.extent())).cloned().collect()
}

impl Selection {
    /// The selected elements and what their frames hold, in drawing order.
    pub fn with_contents(&self, drawing: &Document) -> Vec<Arc<Element>> {
        let held: BTreeSet<u64> = contents(drawing, &self.ids).iter().map(|e| e.id).collect();
        drawing.elements.iter().filter(|e| self.ids.contains(&e.id) || held.contains(&e.id)).cloned().collect()
    }

    /// What `Export: Selected` draws, and the box it is cut to. One frame alone: everything
    /// that reaches into it, cut at its edges, without the frame itself. Otherwise the selected
    /// elements and what their frames hold, not cut.
    pub fn to_export(&self, drawing: &Document) -> (Vec<Arc<Element>>, Option<Rect>) {
        let mut chosen = self.elements(drawing);
        let alone = match (chosen.next(), chosen.next()) {
            (Some(frame), None) if frame.shape == Shape::Frame => Some(frame.extent()),
            _ => None,
        };
        let Some(area) = alone else { return (self.with_contents(drawing), None) };
        let reaching = |e: &&Arc<Element>| e.shape != Shape::Frame && geom::bounds(e).overlaps(area);
        (drawing.elements.iter().filter(reaching).cloned().collect(), Some(area))
    }

    /// Select what the selected frames hold as well.
    pub fn add_contents(&mut self, drawing: &Document) {
        let held = contents(drawing, &self.ids);
        self.ids.extend(held.iter().map(|e| e.id));
    }
}
