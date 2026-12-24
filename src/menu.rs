//! The right-click menu on the canvas: what can be done with what was clicked. A right drag
//! still moves the view.

use crate::bindings::Act;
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

/// `line` for something that throws data away.
fn line_red(ui: &mut egui::Ui, name: &str) -> bool {
    let text = egui::RichText::new(name).color(ui.visuals().error_fg_color);
    let chosen = ui.add(egui::Button::new(text).min_size(egui::vec2(ui.available_width(), 0.0))).clicked();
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
        if !matches!(self.tool, Tool::Select | Tool::Crop(_)) || self.typing.is_some() {
            return;
        }
        // while cropping the picture stays selected, wherever the click lands
        if self.tool == Tool::Select && resp.secondary_clicked() && !self.busy() {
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
        if line(ui, "Paste Mermaid as shapes", "") {
            self.paste_mermaid(at);
        }
        if line(ui, "Select all", &self.keymap.label(Act::SelectAll)) {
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
        if line(ui, "Copy as picture", &self.keymap.label(Act::CopyPicture)) {
            self.copy_as_picture(ui.ctx());
        }
        if self.can_paste() && line(ui, "Paste", "Ctrl+V") {
            self.paste_copied(Some(at));
        }
        if line(ui, "Duplicate", &self.keymap.label(Act::Duplicate)) {
            self.duplicate();
        }
        if line(ui, "Add to library", "") {
            self.add_to_library();
        }
        if self.selection.elements(&self.drawing).any(|e| e.picture.is_some()) && line(ui, "Picture to 100 %", &self.keymap.label(Act::FullSize)) {
            self.original_size();
        }
        if self.selection.elements(&self.drawing).any(|e| e.picture.is_some()) && line(ui, "Picture to 30 % of window", &self.keymap.label(Act::ShareSize)) {
            self.window_share_size();
        }
        if self.can_convert() && line(ui, "Convert to shapes", "") {
            self.convert_to_shapes();
        }
        if self.can_reset_crop() && line(ui, "Show whole picture", "") {
            self.reset_crop();
        }
        // it throws pixels away, so it is red
        if self.can_apply_crop() && line_red(ui, "Apply crop (delete hidden parts)") {
            self.apply_crop();
        }
        ui.separator();
        if line(ui, "Copy style", &self.keymap.label(Act::CopyStyle)) {
            self.copy_style();
        }
        if self.copied.style.is_some() && line(ui, "Paste style", &self.keymap.label(Act::PasteStyle)) {
            self.paste_style();
        }
        ui.separator();
        if line(ui, "To front", &self.keymap.label(Act::ToFront)) {
            self.reorder(Order::Front);
        }
        if line(ui, "Up one place", &self.keymap.label(Act::Raise)) {
            self.reorder(Order::Forward);
        }
        if line(ui, "Down one place", &self.keymap.label(Act::Lower)) {
            self.reorder(Order::Backward);
        }
        if line(ui, "To back", &self.keymap.label(Act::ToBack)) {
            self.reorder(Order::Back);
        }
        ui.separator();
        if line(ui, "Mirror left to right", &self.keymap.label(Act::MirrorAcross)) {
            self.flip(true);
        }
        if line(ui, "Mirror top to bottom", &self.keymap.label(Act::MirrorDown)) {
            self.flip(false);
        }
        if self.selection.can_group(&self.drawing) && line(ui, "Group", &self.keymap.label(Act::Group)) {
            self.group();
        }
        if self.selection.can_ungroup(&self.drawing) && line(ui, "Ungroup", &self.keymap.label(Act::Ungroup)) {
            self.ungroup();
        }
        if line(ui, "Lock", &self.keymap.label(Act::Lock)) {
            self.lock();
        }
        ui.separator();
        if line(ui, "Delete", &self.keymap.label(Act::Delete)) {
            self.edit(|s, d| s.delete(d));
        }
    }
}
