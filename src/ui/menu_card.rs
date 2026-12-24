//! What the menu card holds: files, then how things look, then how drawing behaves.

use eframe::egui::{self, vec2};

use super::glyphs::Glyph;
use super::sheet::{self, part, Part};
use super::widgets;
use crate::app::{App, Command};
use crate::files::Ask;
use crate::select::any_locked;

/// Width inside the menu card.
pub(super) const WIDTH: f32 = 272.0;

impl App {
    pub(super) fn menu(&mut self, ui: &mut egui::Ui, command: &mut Option<Command>) {
        ui.spacing_mut().item_spacing.y = 0.0;
        let mut first = None;
        for (ask, glyph, name, keys, tip) in [
            (Some(Ask::Picture), Glyph::Picture, "Insert picture\u{2026}", "", "Add PNG, JPG, WebP, GIF, AVIF, JXL or SVG pictures; dragging files onto the window works too"),
            (Some(Ask::Import), Glyph::Open, "Open / import\u{2026}", "Ctrl+O", "Add the shapes of a .rsdraw file"),
            (Some(Ask::Export), Glyph::Save, "Save a copy\u{2026}", "Ctrl+S", "Save the drawing as a .rsdraw file"),
            (None, Glyph::Export, "Export image\u{2026}", "Ctrl+Shift+E", "Save a PNG or SVG picture"),
            (Some(Ask::Folder), Glyph::Folder, "Drawings folder\u{2026}", "", "Choose where the drawings are kept"),
        ] {
            let line = sheet::line(ui, glyph, name, keys, tip);
            first.get_or_insert(line.rect);
            if line.clicked() {
                self.chrome.menu = false;
                match ask {
                    Some(ask) => self.files.ask = Some(ask),
                    None => self.open_export(),
                }
            }
        }
        // the first line has no shortcut: the cross sits where one would be
        if let Some(line) = first {
            let at = egui::Rect::from_center_size(line.right_center() - vec2(14.0, 0.0), vec2(20.0, 20.0));
            if widgets::cross_at(ui, at, "Close the menu").clicked() {
                self.chrome.menu = false;
            }
        }
        if any_locked(&self.drawing) && widgets::chip(ui, "Unlock all", 13.0, vec2(0.0, widgets::BUTTON), false, true, "Unlock every locked shape and select them").clicked() {
            self.unlock_all();
            self.chrome.menu = false;
        }

        widgets::divider(ui);
        sheet::section(ui, "VIEW");
        if sheet::line(ui, Glyph::Fit, "Fit the drawing", "Shift+1", "Zoom so that the whole drawing shows").clicked() {
            *command = Some(Command::Fit);
        }
        let theme = [
            Part { name: "Light", glyph: Some(Glyph::Sun), tip: "Light interface and canvas" },
            Part { name: "Dark", glyph: Some(Glyph::Moon), tip: "Dark interface and canvas" },
        ];
        if let Some(i) = sheet::switch(ui, Some(Glyph::Sun), "Theme", usize::from(self.dark), theme) {
            self.set_dark(ui.ctx(), i == 1);
        }
        let grid = [part("Show", "Show the grid (G)"), part("Hide", "Hide the grid (G)")];
        if let Some(i) = sheet::switch(ui, Some(Glyph::Grid), "Grid", usize::from(!self.grid), grid) {
            self.grid = i == 0;
        }
        let map = [part("Show", "Show the minimap"), part("Hide", "Hide the minimap")];
        if let Some(i) = sheet::switch(ui, Some(Glyph::Map), "Minimap", usize::from(!self.minimap), map) {
            self.minimap = i == 0;
        }
        let cards = [part("Auto-hide", "Show cards only near the pointer (Tab)"), part("Always", "Keep all cards on screen (Tab)")];
        if let Some(i) = sheet::switch(ui, Some(Glyph::Cards), "Cards", usize::from(!self.autohide), cards) {
            self.autohide = i == 0;
        }

        widgets::divider(ui);
        sheet::section(ui, "DRAWING");
        let then = [part("Select", "Go back to Select with the new shape selected (Q)"), part("Same", "Stay with the drawing tool (Q)")];
        if let Some(i) = sheet::switch(ui, Some(Glyph::Pointer), "Then use", usize::from(self.keep_tool), then) {
            self.keep_tool = i == 1;
        }
        let snap = [part("On", "Snap to other shapes while dragging (Ctrl flips)"), part("Off", "No snapping (Ctrl flips)")];
        if let Some(i) = sheet::switch(ui, Some(Glyph::Magnet), "Snapping", usize::from(!self.snap), snap) {
            self.snap = i == 0;
        }

        widgets::divider(ui);
        if widgets::chip(ui, "Keyboard shortcuts  ?", 13.0, vec2(WIDTH, widgets::BUTTON), false, true, "Every key and drag (? or F1)").clicked() {
            self.finish_gesture();
            self.chrome.menu = false;
            self.chrome.help = true;
        }
        widgets::divider(ui);
        ui.horizontal(|ui| {
            ui.add_space(10.0);
            self.save_line(ui);
            let times = format!("\u{b7} {} of {} \u{b7} {:.2} ms", self.canvas.times.shown, self.canvas.total(), self.canvas.times.cpu);
            ui.weak(times).on_hover_text(format!("Shapes drawn, canvas CPU time. Frame interval {:.1} ms", self.chrome.interval));
        });
        if self.canvas.fallback {
            ui.weak("Big drawing: drawn with vello_gpu");
        }
    }
}
