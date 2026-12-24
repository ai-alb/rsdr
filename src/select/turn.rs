//! Turning without the handle: by a held key and the pointer's movement, or by a set angle.
//! No `egui` here, so it can be tested on its own.

use vello_common::kurbo::Point;

use crate::doc::Document;
use crate::geom;

use super::{change, top_knob, turned, Action, Frame, Gesture, Selection, PAD, TURN_GAP};

/// A turn by key waits until the pointer is this far from the middle: closer, the angle jumps.
pub(super) const TURN_DEAD: f64 = 20.0;
/// Handles keep their size until the frame's longest side on screen passes this many points,
/// then grow with it, up to `GROW_MOST` times.
const GROW_FROM: f64 = 400.0;
const GROW_MOST: f64 = 2.0;

impl Frame {
    /// How many times their usual size this frame's handles are at `zoom`.
    pub fn grow(self, zoom: f64) -> f64 {
        (self.rect.width().max(self.rect.height()) * zoom / GROW_FROM).clamp(1.0, GROW_MOST)
    }
}

impl Selection {
    /// The turn key went down with the pointer at `at`: from now on moving the pointer turns
    /// the selection about its middle, until `release`.
    pub fn turn_by_key(&mut self, drawing: &Document, at: Point, zoom: f64) {
        if self.gesture.is_some() {
            return;
        }
        let frame = self.frame(drawing);
        // a single line has no frame
        let Some(centre) = frame.map(|f| f.rect.center()).or_else(|| geom::group(self.elements(drawing)).map(|r| r.center())) else { return };
        let knob = frame.map_or(centre, |f| top_knob(f, PAD / zoom, TURN_GAP * f.grow(zoom) / zoom));
        let from = ((at - centre).hypot() * zoom >= TURN_DEAD).then(|| (at - centre).atan2());
        self.begin(drawing, Action::Turn { centre, from, knob, by: 0.0, keyed: true }, at);
    }

    /// Whether the gesture under way is a turn held by its key.
    pub fn keyed(&self) -> bool {
        matches!(self.gesture, Some(Gesture { action: Action::Turn { keyed: true, .. }, .. }))
    }

    /// Turn the selection by `angle` radians about its middle.
    pub fn rotate(&self, drawing: &mut Document, angle: f64) -> bool {
        let Some(centre) = geom::group(self.elements(drawing)).map(|r| r.center()) else { return false };
        let chosen: Vec<_> = self.elements(drawing).cloned().collect();
        change(drawing, &chosen, |e| turned(e, centre, angle))
    }
}
