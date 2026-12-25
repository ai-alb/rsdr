//! The right-click menu on the canvas: what can be done with what was clicked. A right drag
//! still moves the view.

use crate::bindings::Act;
use eframe::egui::{self, vec2, Align2, Color32, FontId, Sense, Stroke};
use vello_common::kurbo::Point;

use crate::app::App;
use crate::arrange::Order;
use crate::chart::Kind;
use crate::dnd;
use crate::geom;
use crate::select::{any_locked, locked_at};
use crate::tools::Tool;
use crate::ui::icons::Icon;
use crate::ui::symbols as sym;
use crate::picture::encode::Jxl;
use crate::mode::Mode;
use crate::ui::widgets::{self, colors, RED};

/// How near a shape a click counts as on it, in screen points.
const REACH: f64 = 6.0;
const WIDTH: f32 = 236.0;
const ROW: f32 = 28.0;

/// A line of the menu, its key faint at the right. Choosing it closes the menu.
fn row(ui: &mut egui::Ui, name: &str, key: &str, ink: Option<Color32>) -> bool {
    let p = colors(ui.visuals().dark_mode);
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(rect, 6.0, p.hover);
    }
    ui.painter().text(rect.left_center() + vec2(10.0, 0.0), Align2::LEFT_CENTER, name, FontId::proportional(13.5), ink.unwrap_or(p.text));
    ui.painter().text(rect.right_center() - vec2(10.0, 0.0), Align2::RIGHT_CENTER, key, FontId::proportional(11.0), p.faint);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    let chosen = resp.clicked();
    if chosen {
        ui.close();
    }
    chosen
}

fn line(ui: &mut egui::Ui, name: &str, key: &str) -> bool {
    row(ui, name, key, None)
}

/// `line` for something that throws data away.
fn line_red(ui: &mut egui::Ui, name: &str, key: &str) -> bool {
    row(ui, name, key, Some(RED))
}

/// The line between two groups, with the next one's name under it if it has one.
fn group(ui: &mut egui::Ui, name: &str) {
    let p = colors(ui.visuals().dark_mode);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 9.0), Sense::hover());
    ui.painter().hline(rect.x_range(), rect.center().y, Stroke::new(1.0, p.accent.gamma_multiply(0.45)));
    if !name.is_empty() {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 18.0), Sense::hover());
        ui.painter().text(rect.left_center() + vec2(10.0, 0.0), Align2::LEFT_CENTER, name, FontId::proportional(12.0), p.accent);
    }
}

/// A name with its small buttons at the right. Returns the place of the one clicked.
fn buttons(ui: &mut egui::Ui, name: &str, list: &[(Icon, String)]) -> Option<usize> {
    let p = colors(ui.visuals().dark_mode);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), widgets::BUTTON + 2.0), Sense::hover());
    ui.painter().text(rect.left_center() + vec2(10.0, 0.0), Align2::LEFT_CENTER, name, FontId::proportional(13.5), p.text);
    let mut picked = None;
    let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::right_to_left(egui::Align::Center)));
    inner.spacing_mut().item_spacing.x = 4.0;
    for (i, (icon, tip)) in list.iter().enumerate().rev() {
        if widgets::button(&mut inner, *icon, false, tip).clicked() {
            picked = Some(i);
        }
    }
    if picked.is_some() {
        ui.close();
    }
    picked
}

impl App {
    /// A right click selects what is under it, unless that is selected already.
    fn menu_opens(&mut self, at: Point) {
        self.copied.menu_at = at;
        // asked once here, not every frame the menu is open
        self.copied.menu_files = !self.can_paste() && !dnd::clipboard_files().is_empty();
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
            let high = (ui.ctx().content_rect().height() - 32.0).max(120.0);
            egui::ScrollArea::vertical().max_height(high).min_scrolled_height(high).show(ui, |ui| {
                ui.spacing_mut().item_spacing = vec2(4.0, 1.0);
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
        });
    }

    /// `Paste`: what was copied here, else files copied in Explorer.
    fn paste_line(&mut self, ui: &mut egui::Ui, at: Point) {
        if self.can_paste() {
            if line(ui, "Paste", "Ctrl+V") {
                self.paste_copied(Some(at));
            }
        } else if self.copied.menu_files && line(ui, "Paste", "Ctrl+V") {
            // read again: the clipboard may have changed since the menu opened
            let paths = dnd::clipboard_files();
            if !paths.is_empty() && !self.busy() {
                self.bring_in_at(ui.ctx(), paths, at);
            }
        }
    }

    fn empty_lines(&mut self, ui: &mut egui::Ui, at: Point) {
        self.paste_line(ui, at);
        if line(ui, "Paste Mermaid as shapes", "") {
            self.paste_mermaid(at);
        }
        if line(ui, "Paste as bar chart", "") {
            self.paste_chart(at, Kind::Bar);
        }
        if line(ui, "Paste as line chart", "") {
            self.paste_chart(at, Kind::Line);
        }
        if line(ui, "Paste as radar chart", "") {
            self.paste_chart(at, Kind::Radar);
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
        if line(ui, "Copy as SVG", "") {
            self.copy_as_svg(ui.ctx());
        }
        self.paste_line(ui, at);
        if line(ui, "Duplicate", &self.keymap.label(Act::Duplicate)) {
            self.duplicate();
        }
        if line(ui, "Add to library", "") {
            self.add_to_library();
        }
        let picture = self.selection.elements(&self.drawing).any(|e| e.picture.is_some());
        if picture || self.can_convert() {
            group(ui, if picture { "Picture" } else { "Vector" });
        }
        if picture && line(ui, "Size 100 %", &self.keymap.label(Act::FullSize)) {
            self.original_size();
        }
        if picture && line(ui, "Size 30 % of window", &self.keymap.label(Act::ShareSize)) {
            self.window_share_size();
        }
        if picture && self.mode != Mode::View {
            let ways = [
                (Icon::Drawn(sym::TO_JXL), "Convert to JXL: visually lossless; a JPEG is repacked without any loss".to_owned()),
                (Icon::Drawn(sym::TO_JXL_LOSSLESS), "Convert to JXL lossless: every pixel kept".to_owned()),
            ];
            if let Some(i) = buttons(ui, "Convert to JXL", &ways) {
                self.convert_to_jxl(ui.ctx(), [Jxl::Lossy, Jxl::Lossless][i]);
            }
        }
        if self.can_convert() && line(ui, "Convert to shapes", "") {
            self.convert_to_shapes();
        }
        if self.can_reset_crop() && line(ui, "Show whole picture", &self.keymap.label(Act::ShowWhole)) {
            self.reset_crop();
        }
        // it throws pixels away, so it is red
        if self.can_apply_crop() && line_red(ui, "Apply crop (delete hidden parts)", "") {
            self.apply_crop(ui.ctx());
        }
        group(ui, "Arrange");
        let layers = [
            (Icon::ToBack, self.keymap.tip("To back", Act::ToBack)),
            (Icon::Backward, self.keymap.tip("Down one place", Act::Lower)),
            (Icon::Forward, self.keymap.tip("Up one place", Act::Raise)),
            (Icon::ToFront, self.keymap.tip("To front", Act::ToFront)),
        ];
        if let Some(i) = buttons(ui, "Layer", &layers) {
            self.reorder([Order::Back, Order::Backward, Order::Forward, Order::Front][i]);
        }
        let mirrors = [(Icon::FlipH, self.keymap.tip("Mirror left to right", Act::MirrorAcross)), (Icon::FlipV, self.keymap.tip("Mirror top to bottom", Act::MirrorDown))];
        if let Some(i) = buttons(ui, "Mirror", &mirrors) {
            self.flip(i == 0);
        }
        let mut styles = vec![(Icon::CopyStyle, self.keymap.tip("Copy style", Act::CopyStyle))];
        if self.copied.style.is_some() {
            styles.push((Icon::PasteStyle, self.keymap.tip("Paste style", Act::PasteStyle)));
        }
        match buttons(ui, "Style", &styles) {
            Some(0) => self.copy_style(),
            Some(_) => self.paste_style(),
            None => {}
        }
        if self.selection.can_group(&self.drawing) && line(ui, "Group", &self.keymap.label(Act::Group)) {
            self.group();
        }
        if self.selection.can_ungroup(&self.drawing) && line(ui, "Ungroup", &self.keymap.label(Act::Ungroup)) {
            self.ungroup();
        }
        let ids: Vec<u64> = self.selection.elements(&self.drawing).map(|e| e.id).collect();
        if crate::frames::can_wrap(&self.drawing.elements, &ids) && line(ui, "Wrap in frame", &self.keymap.label(Act::WrapFrame)) {
            self.wrap_in_frame();
        }
        // the words of texts and labels, a blank line between (as Excalidraw); a frame's name is not one
        let words: Vec<&str> = self.selection.elements(&self.drawing).filter(|e| e.shape != crate::doc::Shape::Frame && !e.text.is_empty()).map(|e| e.text.as_str()).collect();
        let words = words.join("\n\n");
        if !words.is_empty() && line(ui, "Copy text", "") {
            ui.ctx().copy_text(words);
        }
        if self.selection.can_close(&self.drawing) && line(ui, "Close line", "") {
            self.edit(|s, d| s.close_lines(d));
        }
        if crate::boxtext::can_unbind(&self.selection, &self.drawing) && line(ui, "Unbind text", "") {
            self.unbind_text();
        }
        if crate::boxtext::can_bind(&self.selection, &self.drawing) && line(ui, "Bind text to shape", "") {
            self.bind_text();
        }
        if crate::boxtext::can_box(&self.selection, &self.drawing) && line(ui, "Wrap text in box", "") {
            self.box_text();
        }
        if self.selection.elements(&self.drawing).any(|e| e.wrap.is_some()) && line(ui, "Auto width", "") {
            self.auto_width();
        }
        if let Some((_, members)) = crate::frames::contents(&self.drawing.elements, &ids) {
            if line(ui, "Select frame contents", "") {
                self.frame_contents(members, false);
            } else if line(ui, "Release frame contents", "") {
                self.frame_contents(members, true);
            }
        }
        if line(ui, "Lock", &self.keymap.label(Act::Lock)) {
            self.lock();
        }
        group(ui, "");
        if line_red(ui, "Delete", &self.keymap.label(Act::Delete)) {
            self.edit(|s, d| s.delete(d));
        }
    }
}
