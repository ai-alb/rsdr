//! The mouse with the lasso and the laser pointer.

use eframe::egui;
use vello_common::kurbo::Point;

use crate::app::App;
use crate::lasso::Lasso;
use crate::tools::Tool;

/// What the pointer is doing this frame.
pub(crate) struct Press {
    pub space: bool,
    pub shift: bool,
    pub down: bool,
    /// The button went down on the canvas in this frame.
    pub pressed: bool,
    pub pressed_at: Option<egui::Pos2>,
    pub at: Option<egui::Pos2>,
    pub now: f64,
}

impl App {
    pub(crate) fn point_gesture(&mut self, press: &Press, to_drawing: impl Fn(egui::Pos2) -> Point) {
        let zoom = self.view.zoom;
        if self.tool == Tool::Lasso && !press.space && press.pressed && self.lasso.is_none() {
            if let Some(p) = press.pressed_at.or(press.at) {
                self.finish_typing();
                self.lasso = Some(Lasso::new(to_drawing(p)));
            }
        }
        if let Some(lasso) = &mut self.lasso {
            if let Some(p) = press.at {
                lasso.drag(to_drawing(p), zoom);
            }
            if !press.down {
                self.pick_lasso(press.shift);
            }
        }

        if self.tool == Tool::Laser && !press.space {
            let first = press.pressed;
            self.laser.on = press.down && (self.laser.on || first);
            if let Some(p) = press.at.filter(|_| self.laser.on || first) {
                self.laser.add(to_drawing(p), press.now, first);
            }
        } else {
            self.laser.on = false;
        }
    }

    /// The lasso was let go: select what it went round, with Shift on top of what was selected.
    fn pick_lasso(&mut self, add: bool) {
        let Some(lasso) = self.lasso.take() else { return };
        let mut ids = lasso.inside(&self.drawing.elements);
        if add {
            ids.extend(self.selection.elements(&self.drawing).map(|e| e.id));
        }
        self.selection.clear();
        self.selection.choose(ids);
        self.tool = Tool::Select;
        // one more frame without the loop
        self.revision += 1;
    }
}
