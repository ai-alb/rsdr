//! The right-click menu on the canvas: what can be done with what was clicked. A right drag
//! still moves the view.

use eframe::egui;
use vello_common::kurbo::Point;

use crate::app::App;
use crate::arrange::Order;
use crate::geom;
use crate::select::{any_locked, locked_at};
use crate::tools::Tool;

/// How near a shape a click counts as on it, in screen points.
const REACH: f64 = 6.0;
const WIDTH: f32 = 210.0;

/// A line of the menu with its key. Choosing it closes the menu.
fn line(ui: &mut egui::Ui, name: &str, key: &str) -> bool {
    let chosen = ui.add(egui::Button::new(name).shortcut_text(key).min_size(egui::vec2(ui.available_width(), 0.0))).clicked();
    if chosen {
        ui.close();
    }
    chosen
}

impl App {
    /// A right click selects what is under it, unless that is selected already.
    fn menu_opens(&mut self, at: Point) {
        self.copied.menu_at = at;
        match geom::pick(&self.drawing.elements, at, REACH / self.view.zoom) {
            Some(id) => {
                if !self.selection.elements(&self.drawing).any(|e| e.id == id) {
                    self.selection.only(id);
                    self.selection.grow(&self.drawing);
                }
            }
            None => self.selection.clear(),
        }
    }

    /// Once a frame, with the canvas. `to_drawing` turns a window point into drawing units.
    pub(crate) fn context_menu(&mut self, resp: &egui::Response, to_drawing: impl Fn(egui::Pos2) -> Point) {
        if self.tool != Tool::Select || self.typing.is_some() {
            return;
        }
        if resp.secondary_clicked() && !self.busy() {
            if let Some(p) = resp.interact_pointer_pos() {
                self.menu_opens(to_drawing(p));
            }
        }
        resp.context_menu(|ui| {
            ui.set_width(WIDTH);
            let at = self.copied.menu_at;
            if let Some(id) = locked_at(&self.drawing, at, REACH / self.view.zoom) {
                if line(ui, "Unlock", "") {
                    self.edit(|s, d| s.unlock(d, id));
                }
            }
            if self.selection.is_empty() {
                self.empty_lines(ui, at);
            } else {
                self.shape_lines(ui, at);
            }
        });
    }

    fn empty_lines(&mut self, ui: &mut egui::Ui, at: Point) {
        if self.can_paste() && line(ui, "Paste", "Ctrl+V") {
            self.paste_copied(Some(at));
        }
        if line(ui, "Select all", "Ctrl+A") {
            self.select_all();
        }
        if any_locked(&self.drawing) && line(ui, "Unlock all", "") {
            self.unlock_all();
        }
    }

    fn shape_lines(&mut self, ui: &mut egui::Ui, at: Point) {
        if line(ui, "Cut", "Ctrl+X") {
            self.copy_chosen(true);
        }
        if line(ui, "Copy", "Ctrl+C") {
            self.copy_chosen(false);
        }
        if line(ui, "Copy as picture", "Shift+Alt+C") {
            self.copy_as_picture(ui.ctx());
        }
        if self.can_paste() && line(ui, "Paste", "Ctrl+V") {
            self.paste_copied(Some(at));
        }
        if line(ui, "Duplicate", "Ctrl+D") {
            self.duplicate();
        }
        if self.selection.elements(&self.drawing).any(|e| e.picture.is_some()) && line(ui, "Picture to 100 %", "Shift+O") {
            self.original_size();
        }
        ui.separator();
        if line(ui, "Copy style", "Ctrl+Alt+C") {
            self.copy_style();
        }
        if self.copied.style.is_some() && line(ui, "Paste style", "Ctrl+Alt+V") {
            self.paste_style();
        }
        ui.separator();
        if line(ui, "To front", "") {
            self.reorder(Order::Front);
        }
        if line(ui, "Up one place", "]") {
            self.reorder(Order::Forward);
        }
        if line(ui, "Down one place", "[") {
            self.reorder(Order::Backward);
        }
        if line(ui, "To back", "") {
            self.reorder(Order::Back);
        }
        ui.separator();
        if line(ui, "Mirror left to right", "Shift+H") {
            self.flip(true);
        }
        if line(ui, "Mirror top to bottom", "Shift+V") {
            self.flip(false);
        }
        if self.selection.can_group(&self.drawing) && line(ui, "Group", "Ctrl+G") {
            self.group();
        }
        if self.selection.can_ungroup(&self.drawing) && line(ui, "Ungroup", "Ctrl+Shift+G") {
            self.ungroup();
        }
        if line(ui, "Lock", "Ctrl+Shift+L") {
            self.lock();
        }
        ui.separator();
        if line(ui, "Delete", "Del") {
            self.edit(|s, d| s.delete(d));
        }
    }
}
