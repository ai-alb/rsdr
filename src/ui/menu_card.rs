//! What the menu card holds: files, then how things look, then how drawing behaves.

use eframe::egui::{self, vec2};

use super::glyphs::Glyph;
use super::sheet::{self, part, Part};
use super::widgets;
use crate::app::{App, Command};
use crate::bindings::Act;
use crate::files::Ask;
use crate::mode::Mode;
use crate::picture::encode::Jxl;
use crate::select::any_locked;
use crate::theme;

/// Width inside the menu card.
pub(super) const WIDTH: f32 = 232.0;

/// `Canvas`: one square for each colour the light canvas can have.
fn paper_row(ui: &mut egui::Ui) {
    let p = widgets::colors(false);
    ui.horizontal(|ui| {
        ui.set_height(32.0);
        ui.spacing_mut().item_spacing.x = 4.0;
        ui.add_space(4.0);
        ui.label(egui::RichText::new("Canvas").size(13.0).color(p.text));
        ui.add_space(4.0);
        for (i, ([r, g, b], name)) in theme::PAPERS.into_iter().enumerate() {
            let chosen = usize::from(theme::paper()) == i;
            let resp = widgets::swatch(ui, Some(egui::Color32::from_rgb(r, g, b)), chosen, name);
            // white on a white card needs an edge
            if !chosen {
                ui.painter().rect_stroke(resp.rect, 6.0, egui::Stroke::new(1.0, p.line), egui::StrokeKind::Inside);
            }
            if resp.clicked() {
                theme::set_paper(i as u8);
                ui.ctx().request_repaint();
            }
        }
    });
}

impl App {
    pub(super) fn menu(&mut self, ui: &mut egui::Ui, command: &mut Option<Command>) {
        ui.spacing_mut().item_spacing.y = 0.0;
        // no title and no cross: `Esc` or a press on the canvas closes it
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.chrome.menu = false;
        }
        for (ask, glyph, name, act, tip) in [
            (Some(Ask::Picture), Glyph::Picture, "Insert picture\u{2026}", Some(Act::Picture), "Add PNG, JPG, WebP, GIF, AVIF, JXL or SVG pictures; dragging files onto the window works too"),
            (Some(Ask::Import), Glyph::Open, "Open / import\u{2026}", Some(Act::Open), "Add the shapes of a .rsdraw file"),
            (Some(Ask::Export), Glyph::Save, "Save a copy\u{2026}", Some(Act::Save), "Save the drawing as a .rsdraw file"),
            (None, Glyph::Export, "Export image\u{2026}", Some(Act::Export), "Save a PNG or SVG picture"),
            (None, Glyph::Library, "Library\u{2026}", Some(Act::Library), "Shapes kept to use again"),
            (Some(Ask::Folder), Glyph::Folder, "Drawings folder\u{2026}", None, "Choose where the drawings are kept"),
        ] {
            // these two add to the drawing
            if self.mode == Mode::View && (matches!(ask, Some(Ask::Picture | Ask::Import)) || act == Some(Act::Library)) {
                continue;
            }
            let keys = act.map_or_else(String::new, |a| self.keymap.label(a));
            let line = sheet::line(ui, Some(glyph), name, &keys, tip);
            if line.clicked() {
                self.chrome.menu = false;
                match ask {
                    Some(ask) => self.files.ask = Some(ask),
                    None if act == Some(Act::Library) => self.open_library(),
                    None => self.open_export(),
                }
            }
        }
        if self.mode != Mode::View && any_locked(&self.drawing) && widgets::chip(ui, "Unlock all", 13.0, vec2(0.0, widgets::BUTTON), false, true, "Unlock every locked shape and select them").clicked() {
            self.unlock_all();
            self.chrome.menu = false;
        }

        widgets::divider(ui);
        sheet::section(ui, "View");
        if sheet::line(ui, Some(Glyph::Fit), "Fit the drawing", &self.keymap.label(Act::Fit), "Zoom so that the whole drawing shows").clicked() {
            *command = Some(Command::Fit);
        }
        let tips = [self.keymap.tip("Light interface and canvas", Act::Theme), self.keymap.tip("Dark interface and canvas", Act::Theme)];
        let theme = [
            Part { name: "Light", glyph: Some(Glyph::Sun), tip: &tips[0] },
            Part { name: "Dark", glyph: Some(Glyph::Moon), tip: &tips[1] },
        ];
        if let Some(i) = sheet::setting(ui, "Theme", usize::from(self.dark), theme) {
            self.set_dark(ui.ctx(), i == 1);
        }
        // the dark canvas has one colour
        if !self.dark {
            paper_row(ui);
        }
        let tips = [self.keymap.tip("Show the grid", Act::Grid), self.keymap.tip("Hide the grid", Act::Grid)];
        let grid = [part("Show", &tips[0]), part("Hide", &tips[1])];
        if let Some(i) = sheet::setting(ui, "Grid", usize::from(!self.grid), grid) {
            self.grid = i == 0;
        }
        let map = [part("Show", "Show the minimap"), part("Hide", "Hide the minimap")];
        if let Some(i) = sheet::setting(ui, "Minimap", usize::from(!self.minimap), map) {
            self.minimap = i == 0;
        }
        let tips = [self.keymap.tip("Show toolbars only near the pointer", Act::Cards), self.keymap.tip("Keep all toolbars on screen", Act::Cards)];
        let cards = [part("Auto-hide", &tips[0]), part("Always", &tips[1])];
        if let Some(i) = sheet::setting(ui, "Toolbars", usize::from(!self.autohide), cards) {
            self.autohide = i == 0;
        }

        let tips = [
            "Draw and change".to_owned(),
            self.keymap.tip("Look only: nothing can be changed", Act::ViewMode),
            self.keymap.tip("Only the menu and the tools", Act::ZenMode),
        ];
        let modes = [part("Edit", &tips[0]), part("View", &tips[1]), part("Zen", &tips[2])];
        if let Some(i) = sheet::setting(ui, "Mode", self.mode as usize, modes) {
            self.set_mode([Mode::Edit, Mode::View, Mode::Zen][i]);
        }
        let tips = [self.keymap.tip("Show counts and sizes", Act::Stats), self.keymap.tip("Hide counts and sizes", Act::Stats)];
        let stats = [part("Show", &tips[0]), part("Hide", &tips[1])];
        if let Some(i) = sheet::setting(ui, "Stats", usize::from(!self.stats), stats) {
            self.stats = i == 0;
        }

        // the settings below change the drawing
        if self.mode != Mode::View {
            widgets::divider(ui);
            sheet::section(ui, "Drawing");
            let tips = [self.keymap.tip("Go back to Select with the new shape selected", Act::KeepTool), self.keymap.tip("Stay with the drawing tool", Act::KeepTool)];
            let then = [part("Select", &tips[0]), part("Keep tool", &tips[1])];
            if let Some(i) = sheet::setting(ui, "After drawing", usize::from(self.keep_tool), then) {
                self.keep_tool = i == 1;
            }
            let tips = [self.keymap.tip("Snap to other shapes while dragging (Ctrl flips)", Act::Snap), self.keymap.tip("No snapping (Ctrl flips)", Act::Snap)];
            let snap = [part("On", &tips[0]), part("Off", &tips[1])];
            if let Some(i) = sheet::setting(ui, "Snapping", usize::from(!self.snap), snap) {
                self.snap = i == 0;
            }
            let attach = [part("On", "Arrow and line ends attach to shapes (Ctrl skips)"), part("Off", "Ends stay where they are put")];
            if let Some(i) = sheet::setting(ui, "Arrows attach", usize::from(!self.binding), attach) {
                self.binding = i == 0;
            }
            let hints = [part("Show", "Show the line of hints under the tools"), part("Hide", "Hide the line of hints")];
            if let Some(i) = sheet::setting(ui, "Hints", usize::from(!self.hints), hints) {
                self.hints = i == 0;
            }
            sheet::section(ui, "New pictures in this drawing");
            let kept = [
                part("Original", "Keep each picture's own file"),
                part("JXL", "Store as JPEG XL, visually lossless; a JPEG is repacked without any loss; a moving GIF may become WebP"),
                part("Lossless", "Store as JPEG XL with every pixel kept; a moving GIF may become WebP"),
            ];
            let now = self.book.sheet(self.book.current).map_or(Jxl::Original, |s| s.jxl);
            if let Some(i) = sheet::setting(ui, "", usize::from(now.code()), kept) {
                if let Some(sheet) = self.book.current_mut() {
                    sheet.jxl = Jxl::from_code(i as u8);
                }
            }
            if self.drawing.elements.iter().any(|e| e.picture.is_some()) && sheet::line(ui, Some(Glyph::Picture), "Re-encode pictures\u{2026}", "", "Make the pictures already in this drawing smaller").clicked() {
                self.open_reencode();
            }
        }

        widgets::divider(ui);
        let tip = self.keymap.tip("See and change every key", Act::Help);
        if sheet::line(ui, None, "Keyboard shortcuts", &self.keymap.label(Act::Help), &tip).clicked() {
            self.finish_gesture();
            self.chrome.menu = false;
            self.chrome.help = true;
        }
        // lines have no spacing of their own, buttons need it
        ui.add_space(6.0);
        self.reset_line(ui);
        ui.add_space(8.0);
        self.clear_temp_line(ui);
        ui.add_space(6.0);
        widgets::divider(ui);
        // saved or not at the left, how much there is at the right
        ui.horizontal(|ui| {
            ui.set_height(24.0);
            ui.add_space(8.0);
            self.save_line(ui);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(8.0);
                let total = self.canvas.total();
                let count = format!("{total} {}", if total == 1 { "shape" } else { "shapes" });
                ui.weak(count).on_hover_text(format!("{} on screen. Canvas CPU time {:.2} ms, frame interval {:.1} ms", self.canvas.times.shown, self.canvas.times.cpu, self.chrome.interval));
            });
        });
        if self.canvas.fallback {
            ui.weak("Big drawing: drawn with vello_gpu");
        }
    }

    /// `Reset settings`, red, and asked once before it is done.
    fn reset_line(&mut self, ui: &mut egui::Ui) {
        let red = |text: &str| egui::Button::new(egui::RichText::new(text).size(13.0).color(widgets::RED)).min_size(vec2(0.0, widgets::BUTTON));
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            ui.spacing_mut().item_spacing.x = 8.0;
            if !self.chrome.reset_sure {
                self.chrome.reset_sure = ui.add(red("Reset settings")).on_hover_text("View, drawing, style and export settings as at first. Keys and drawings stay").clicked();
                return;
            }
            if ui.add(red("Yes, reset")).clicked() {
                self.reset_settings(ui.ctx());
                self.chrome.reset_sure = false;
            }
            if ui.add(egui::Button::new("Keep mine").min_size(vec2(0.0, widgets::BUTTON))).clicked() {
                self.chrome.reset_sure = false;
            }
        });
    }

    /// `Clear temp pictures`, red: the files written for dragging and copying pictures out.
    fn clear_temp_line(&mut self, ui: &mut egui::Ui) {
        let button = egui::Button::new(egui::RichText::new("Clear temp pictures").size(13.0).color(widgets::RED)).min_size(vec2(0.0, widgets::BUTTON));
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            if ui.add(button).on_hover_text("Delete the picture files made for dragging and copying out; a copy not yet pasted elsewhere is lost").clicked() {
                self.files.note = if crate::dnd::out::sweep(None) { "Temporary pictures deleted" } else { "Some temporary pictures are in use and stay" }.into();
            }
        });
    }
}
