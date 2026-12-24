//! Numbers typed into the stats card (Excalidraw `Stats/`). No `egui` here.

use vello_common::kurbo::Vec2;

use crate::doc::{Document, Shape};

use super::{change_then, resized, Scale, Selection};

/// A side shorter than this cannot be scaled up again.
pub const LEAST_SIDE: f64 = 0.5;

impl Selection {
    /// Give the one selected element another width and height, before its turn, keeping its
    /// top left corner where it is on screen.
    pub fn set_size(&self, drawing: &mut Document, width: f64, height: f64) -> bool {
        let chosen: Vec<_> = self.elements(drawing).cloned().collect();
        let [one] = chosen.as_slice() else { return false };
        let old = one.extent();
        // a level or upright line has no second side to scale
        let factor = |new: f64, old: f64| if old < LEAST_SIDE { 1.0 } else { new.max(LEAST_SIDE) / old };
        let by = Vec2::new(factor(width, old.width()), factor(height, old.height()));
        let before = drawing.elements.clone();
        let frame = one.shape == Shape::Frame;
        change_then(drawing, &chosen, |e| resized(e, Scale { anchor: old.origin(), x: by.x, y: by.y }), |elements| {
            if frame {
                crate::frames::resized(elements, &before);
            }
        })
    }
}
