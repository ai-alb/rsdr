//! Turning and resizing without a handle: by a held key and the pointer's movement. Also
//! turning by a set angle.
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
/// A resize by key that starts near the middle counts as starting this far out, in screen
/// points, so that a small movement stays a small change.
const RESIZE_FROM: f64 = 60.0;

/// The factor when the pointer started `from` the middle and is `now` from it.
pub(super) fn grown(from: f64, now: f64, zoom: f64) -> f64 {
    1.0 + (now - from) / from.max(RESIZE_FROM / zoom)
}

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

    /// The resize key went down with the pointer at `at`: moving away from the middle of the
    /// selection makes it larger, towards it smaller, until `release`.
    pub fn resize_by_key(&mut self, drawing: &Document, at: Point) {
        if self.gesture.is_some() {
            return;
        }
        // for one shape this is its own middle, however it is turned
        let frame = self.frame(drawing).map(|f| f.rect.center());
        let Some(centre) = frame.or_else(|| geom::group(self.elements(drawing)).map(|r| r.center())) else { return };
        self.begin(drawing, Action::Grow { centre, from: (at - centre).hypot() }, at);
    }

    /// Whether the gesture under way is held by a key, not by the mouse button.
    pub fn keyed(&self) -> bool {
        matches!(self.gesture, Some(Gesture { action: Action::Turn { keyed: true, .. } | Action::Grow { .. }, .. }))
    }

    /// Whether that key is the resize key.
    pub fn growing(&self) -> bool {
        matches!(self.gesture, Some(Gesture { action: Action::Grow { .. }, .. }))
    }

    /// Turn the selection by `angle` radians about its middle.
    pub fn rotate(&self, drawing: &mut Document, angle: f64) -> bool {
        let Some(centre) = geom::group(self.elements(drawing)).map(|r| r.center()) else { return false };
        // a frame takes what is in it along
        let chosen = self.with_contents(drawing);
        change(drawing, &chosen, |e| turned(e, centre, angle))
    }
}
