//! Keys held while the mouse moves: turn and resize the selection, no button or handle.

use eframe::egui;
use vello_common::kurbo::Point;

use crate::app::App;
use crate::bindings::Act;
use crate::tools::Tool;

impl App {
    /// Start the gesture of a key that just went down with the pointer at `at`. Returns
    /// whether the key of the gesture under way is still down.
    pub(crate) fn key_holds(&mut self, ui: &egui::Ui, resp: &egui::Response, at: Option<Point>) -> bool {
        let state = |act: Act| {
            let keys = self.keymap.keys(act);
            ui.input(|i| {
                let ours = |key: egui::Key| keys.iter().flatten().any(|c| c.key == key);
                let first = i.events.iter().any(|e| matches!(e, egui::Event::Key { key, pressed: true, repeat: false, .. } if ours(*key)));
                // with Shift the resize key means something else (`Shift+X`)
                let other = i.modifiers.command || i.modifiers.alt || (act == Act::Resize && i.modifiers.shift);
                (first && !other, keys.iter().flatten().any(|c| i.key_down(c.key)))
            })
        };
        let (turn_pressed, turn_down) = state(Act::Rotate);
        let (size_pressed, size_down) = state(Act::Resize);
        if (turn_pressed || size_pressed) && self.tool == Tool::Select && !self.busy() && self.typing.is_none() && !ui.ctx().text_edit_focused() && resp.contains_pointer() {
            if let Some(p) = at {
                if turn_pressed {
                    self.selection.turn_by_key(&self.drawing, p, self.view.zoom);
                } else {
                    self.selection.resize_by_key(&self.drawing, p);
                }
            }
        }
        if self.selection.growing() {
            size_down
        } else {
            turn_down
        }
    }
}
