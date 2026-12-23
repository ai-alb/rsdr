//! The floating cards: where each sits, what it holds and when it shows.

use eframe::egui::{self, vec2, Align2};
use eframe::egui_wgpu::RenderState;

use super::icons::Icon;
use super::minimap_card::MiniMap;
use super::reveal::{self, Area, BOTTOM, LEFT, RIGHT, TOP};
use super::widgets::{self, heading, BUTTON};
use crate::app::{App, Command};
use crate::doc::Shape;
use crate::files::Ask;
use crate::panel::PANEL_WIDTH;
use crate::tools::Tool;

/// Space between a card and the side of the window.
const GAP: f32 = 12.0;
/// Top of the cards under the top row.
const UNDER: f32 = 58.0;

const TOOLS: [(Tool, Icon, &str, &str); 10] = [
    (Tool::Hand, Icon::Hand, "H", "Hand: drag to move the view (H)"),
    (Tool::Select, Icon::Select, "1", "Select: click or drag around shapes, Shift to add (V or 1)"),
    (Tool::Draw(Shape::Rectangle), Icon::Rectangle, "2", "Rectangle: drag to draw, Shift for a square (R or 2)"),
    (Tool::Draw(Shape::Diamond), Icon::Diamond, "3", "Diamond: drag to draw, Shift for equal sides (D or 3)"),
    (Tool::Draw(Shape::Ellipse), Icon::Ellipse, "4", "Ellipse: drag to draw, Shift for a circle (O or 4)"),
    (Tool::Draw(Shape::Arrow), Icon::Arrow, "5", "Arrow: drag to draw, Shift for 15 degree steps (A or 5)"),
    (Tool::Draw(Shape::Line), Icon::Line, "6", "Line: drag to draw, Shift for 15 degree steps (L or 6)"),
    (Tool::Draw(Shape::Pen), Icon::Pen, "7", "Pen: drag to draw freehand (P or 7)"),
    (Tool::Text, Icon::Text, "8", "Text: click to type; Esc or Ctrl+Enter ends (T or 8)"),
    (Tool::Erase, Icon::Eraser, "0", "Eraser: drag over shapes to remove them (E or 0)"),
];

/// What the interface remembers from one frame to the next.
#[derive(Default)]
pub(crate) struct Chrome {
    /// The sides of the window whose cards show now.
    sides: u8,
    /// Where the cards of the last frame were, and on which sides each belongs.
    cards: Vec<(u8, Area)>,
    /// The menu card is open.
    pub menu: bool,
    /// `Tab` was pressed: switch auto-hide.
    pub tab: bool,
    /// Time since the last frame, for the menu.
    pub interval: f32,
    pub(super) map: MiniMap,
}

/// One card at a fixed place. Returns where it ended up.
fn card(ctx: &egui::Context, id: &str, anchor: Align2, offset: egui::Vec2, dark: bool, add: impl FnOnce(&mut egui::Ui)) -> Area {
    let shown = egui::Area::new(egui::Id::unique(id)).order(egui::Order::Middle).anchor(anchor, offset).show(ctx, |ui| {
        // an area is as wide as it was last frame: text must not wrap to that
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        widgets::frame(dark).show(ui, add);
    });
    let r = shown.response.rect;
    [r.min.x, r.min.y, r.max.x, r.max.y]
}

impl App {
    /// Which sides are open this frame.
    fn reveal(&mut self, ctx: &egui::Context) {
        if self.chrome.tab {
            self.chrome.tab = false;
            self.autohide = !self.autohide;
        }
        if !self.autohide {
            self.chrome.sides = TOP | LEFT | RIGHT | BOTTOM;
            return;
        }
        // an open colour picker or a box being typed into keeps its card
        if egui::Popup::is_any_open(ctx) || (self.typing.is_none() && ctx.text_edit_focused()) {
            return;
        }
        let (pointer, down, pressed, window) =
            ctx.input(|i| (i.pointer.hover_pos(), i.pointer.any_down(), i.pointer.any_pressed(), i.content_rect()));
        let window = [window.min.x, window.min.y, window.max.x, window.max.y];
        let held = (down && !pressed) || self.busy();
        self.chrome.sides = reveal::open(self.chrome.sides, pointer.map(|p| (p.x, p.y)), window, &self.chrome.cards, held);
    }

    /// All cards. `running`: a benchmark is on, so only its own card shows.
    /// Returns the zoom or fit a button asked for.
    pub(crate) fn cards(&mut self, ctx: &egui::Context, rs: Option<&RenderState>, running: bool) -> Option<Command> {
        self.reveal(ctx);
        let mut command = None;
        let mut placed = Vec::new();
        let dark = self.dark;
        let window = ctx.content_rect();
        let sides = self.chrome.sides;
        let shows = |side: u8| !running && sides & side != 0;

        if shows(TOP | LEFT) {
            let at = card(ctx, "menu-button", Align2::LEFT_TOP, vec2(GAP, GAP), dark, |ui| {
                if widgets::button(ui, Icon::Menu, self.chrome.menu, "", "Menu: files, view and benchmark").clicked() {
                    self.chrome.menu = true;
                }
            });
            placed.push((TOP | LEFT, at));
        }
        // half the width of the tools card, to keep the tabs clear of it
        let half_tools = (TOOLS.len() as f32 * (BUTTON + 4.0) + 8.0) / 2.0;
        if shows(TOP) {
            let at = card(ctx, "tools", Align2::CENTER_TOP, vec2(0.0, GAP), dark, |ui| {
                ui.horizontal(|ui| {
                    for (tool, icon, key, tip) in TOOLS {
                        if widgets::button(ui, icon, self.tool == tool, key, tip).clicked() {
                            self.set_tool(tool);
                        }
                    }
                });
            });
            placed.push((TOP, at));
        }
        // tabs go beside the tools, or under them in a narrow window
        let beside = window.width() / 2.0 - half_tools - GAP * 2.0;
        let (tabs_top, tabs_width) = if beside >= 220.0 { (GAP, beside) } else { (UNDER, window.width() * 0.6) };
        if shows(TOP | RIGHT) {
            let at = card(ctx, "tabs", Align2::RIGHT_TOP, vec2(-GAP, tabs_top), dark, |ui| {
                ui.set_max_width(tabs_width);
                ui.horizontal(|ui| self.tab_strip(ui));
            });
            placed.push((TOP | RIGHT, at));
        }
        // the list was asked for, so it stays until its own close button
        if !running && self.tabs.list_shown() {
            let height = (window.height() - UNDER * 2.0 - 80.0).max(120.0);
            let at = card(ctx, "drawings", Align2::RIGHT_TOP, vec2(-GAP, tabs_top + UNDER - GAP), dark, |ui| {
                ui.set_width(220.0);
                ui.set_max_height(height);
                self.drawings_list(ui, height);
            });
            placed.push((RIGHT, at));
        }
        let side_height = (window.height() - UNDER - GAP - 70.0).max(120.0);
        if !running && self.chrome.menu {
            let at = card(ctx, "menu", Align2::LEFT_TOP, vec2(GAP, UNDER), dark, |ui| {
                ui.set_width(PANEL_WIDTH);
                ui.set_max_height(side_height);
                egui::ScrollArea::vertical().max_height(side_height).show(ui, |ui| self.menu(ui, rs, &mut command));
            });
            placed.push((TOP | LEFT, at));
        } else if shows(LEFT) {
            let at = card(ctx, "style", Align2::LEFT_TOP, vec2(GAP, UNDER), dark, |ui| {
                ui.set_width(PANEL_WIDTH);
                ui.set_max_height(side_height);
                egui::ScrollArea::vertical().max_height(side_height).show(ui, |ui| self.style_panel(ui));
            });
            placed.push((LEFT, at));
        }
        if shows(LEFT | BOTTOM) {
            let at = card(ctx, "zoom", Align2::LEFT_BOTTOM, vec2(GAP, -GAP), dark, |ui| {
                ui.horizontal(|ui| self.zoom_row(ui, &mut command));
            });
            placed.push((LEFT | BOTTOM, at));
        }
        if self.minimap && shows(RIGHT | BOTTOM) {
            let at = card(ctx, "minimap", Align2::RIGHT_BOTTOM, vec2(-GAP, -GAP), dark, |ui| self.minimap_card(ui));
            placed.push((RIGHT | BOTTOM, at));
        }
        self.status_card(ctx, running);
        self.chrome.cards = placed;
        command
    }

    fn zoom_row(&mut self, ui: &mut egui::Ui, command: &mut Option<Command>) {
        if widgets::button(ui, Icon::Minus, false, "", "Zoom out (-)").clicked() {
            *command = Some(Command::ZoomOut);
        }
        let percent = egui::Button::new(format!("{:.0} %", self.view.zoom * 100.0)).frame(false).min_size(vec2(56.0, BUTTON));
        if ui.add(percent).on_hover_text("Actual size (Z or Ctrl+0)").clicked() {
            *command = Some(Command::Actual);
        }
        if widgets::button(ui, Icon::Plus, false, "", "Zoom in (+)").clicked() {
            *command = Some(Command::ZoomIn);
        }
        let fit = egui::Button::new("Fit").frame(false).min_size(vec2(BUTTON, BUTTON));
        if ui.add(fit).on_hover_text("Zoom to fit the drawing (Shift+1)").clicked() {
            *command = Some(Command::Fit);
        }
        if widgets::button(ui, Icon::Map, self.minimap, "", "Show minimap").clicked() {
            self.minimap = true;
        }
        ui.separator();
        ui.add_enabled_ui(self.history.can_undo(), |ui| {
            if widgets::button(ui, Icon::Undo, false, "", "Undo: take back the last change (Ctrl+Z)").clicked() {
                self.undo();
            }
        });
        ui.add_enabled_ui(self.history.can_redo(), |ui| {
            if widgets::button(ui, Icon::Redo, false, "", "Redo: do it again (Ctrl+Y or Ctrl+Shift+Z)").clicked() {
                self.redo();
            }
        });
    }

    fn menu(&mut self, ui: &mut egui::Ui, rs: Option<&RenderState>, command: &mut Option<Command>) {
        ui.horizontal(|ui| {
            ui.strong("Menu");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if widgets::close(ui, "Close the menu").clicked() {
                    self.chrome.menu = false;
                }
            });
        });
        heading(ui, "Drawing");
        for (ask, name, tip) in [
            (Ask::Import, "Import\u{2026}", "Add the shapes of a .rsdraw file (Ctrl+O)"),
            (Ask::Export, "Export\u{2026}", "Save a copy as a .rsdraw file (Ctrl+S)"),
            (Ask::Folder, "Folder\u{2026}", "Choose where the drawings are kept"),
        ] {
            if ui.button(name).on_hover_text(tip).clicked() {
                self.files.ask = Some(ask);
                self.chrome.menu = false;
            }
        }
        self.save_line(ui);
        heading(ui, "View");
        if ui.button("Fit the drawing").on_hover_text("Zoom to fit the drawing (Shift+1)").clicked() {
            *command = Some(Command::Fit);
        }
        if let Some(v) = pair(ui, "Grid", self.grid, ["Show", "Hide"], "(G)") {
            self.grid = v;
        }
        if let Some(v) = pair(ui, "Theme", self.dark, ["Dark", "Light"], "") {
            self.set_dark(ui.ctx(), v);
        }
        if let Some(v) = pair(ui, "Cards", self.autohide, ["Auto-hide", "Always show"], "(Tab)") {
            self.autohide = v;
        }
        if let Some(v) = pair(ui, "Minimap", self.minimap, ["Show", "Hide"], "") {
            self.minimap = v;
        }
        if let Some(v) = pair(ui, "Snap to shapes", self.snap, ["On", "Off"], "(Ctrl flips)") {
            self.snap = v;
        }
        heading(ui, "After drawing");
        ui.horizontal(|ui| {
            if ui.selectable_label(!self.keep_tool, "Select").on_hover_text("Go back to Select with the new shape selected (Q)").clicked() {
                self.keep_tool = false;
            }
            if ui.selectable_label(self.keep_tool, "Keep tool").on_hover_text("Stay with the drawing tool (Q)").clicked() {
                self.keep_tool = true;
            }
        });
        heading(ui, "Performance");
        ui.label(format!("Drawn {} of {}", self.canvas.times.shown, self.canvas.total()));
        ui.label(format!("Canvas CPU {:.2} ms", self.canvas.times.cpu()));
        ui.label(format!("Frame interval {:.1} ms", self.chrome.interval));
        if self.canvas.fallback {
            ui.label("Big drawing: drawn with vello_gpu");
        }
        if ui.button("Run benchmark").on_hover_text("Redraw on a 4K canvas the cases compute vello used to leave blank, copy the report").clicked() {
            self.chrome.menu = false;
            self.start_benchmark(rs);
        }
    }

    /// Messages that must not hide: a failed save, the outcome of an action, a running benchmark.
    fn status_card(&mut self, ctx: &egui::Context, running: bool) {
        let failed = self.files.failure();
        if !running && failed.is_none() && self.files.note.is_empty() && self.note.is_empty() {
            return;
        }
        // above the zoom card in a narrow window
        let lift = if ctx.content_rect().width() < 900.0 { UNDER } else { GAP };
        card(ctx, "status", Align2::CENTER_BOTTOM, vec2(0.0, -lift), self.dark, |ui| {
            if let Some(bench) = &self.bench {
                let (current, total) = bench.progress();
                ui.label(format!("Benchmark {current} of {total}: keep this window in front, do not touch it"));
                if ui.button("Stop").on_hover_text("Cancel the benchmark").clicked() {
                    self.stop_benchmark();
                }
                return;
            }
            if let Some(failed) = failed {
                ui.colored_label(widgets::RED, failed);
            }
            for (note, id) in [(&mut self.files.note, "file-note"), (&mut self.note, "app-note")] {
                if note.is_empty() {
                    continue;
                }
                ui.push_id(id, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(note.as_str());
                        if widgets::close(ui, "Close this message").clicked() {
                            note.clear();
                        }
                    });
                });
            }
        });
    }
}

/// Two buttons for a setting that is on or off; the chosen one is highlighted.
fn pair(ui: &mut egui::Ui, title: &str, now: bool, names: [&str; 2], key: &str) -> Option<bool> {
    let mut picked = None;
    heading(ui, &format!("{title} {key}"));
    ui.horizontal(|ui| {
        for (value, name) in [(true, names[0]), (false, names[1])] {
            if ui.selectable_label(now == value, name).clicked() {
                picked = Some(value);
            }
        }
    });
    picked
}
