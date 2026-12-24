//! The floating cards: where each sits, what it holds and when it shows.

use std::time::Duration;

use eframe::egui::{self, vec2, Align2};

use super::icons::Icon;
use super::minimap_card::MiniMap;
use super::reveal::{self, Area, BOTTOM, LEFT, RIGHT, TOP};
use super::widgets::{self, BAR, MENU_WIDTH, PANEL_WIDTH};
use crate::select::any_locked;
use crate::app::{App, Command};
use crate::doc::Shape;
use crate::files::Ask;
use crate::tools::Tool;

/// Space between a card and the side of the window.
const GAP: f32 = 16.0;
/// Top of the cards under the top row.
const UNDER: f32 = 68.0;
/// Between the groups of the bottom row.
const APART: f32 = 10.0;
/// How long a message stays.
const NOTE_SECONDS: f64 = 1.5;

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
    (Tool::Erase, Icon::Eraser, "0", "Eraser: drag over shapes, release to remove them; hold Alt to keep (E or 0)"),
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
fn card(ctx: &egui::Context, id: &str, anchor: Align2, offset: egui::Vec2, dark: bool, margin: f32, add: impl FnOnce(&mut egui::Ui)) -> Area {
    let shown = egui::Area::new(egui::Id::unique(id)).order(egui::Order::Middle).anchor(anchor, offset).show(ctx, |ui| {
        // an area is as wide as it was last frame: text must not wrap to that
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        widgets::frame(dark, margin).show(ui, add);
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
        // Ctrl+K asks for the panel with the link box
        if self.link_box.focus {
            self.chrome.sides |= LEFT;
            return;
        }
        // an open colour picker or a box being typed into keeps its card
        if egui::Popup::is_any_open(ctx) || (self.typing.is_none() && ctx.text_edit_focused()) {
            return;
        }
        let (pointer, down, pressed, window) =
            ctx.input(|i| (i.pointer.hover_pos(), i.pointer.any_down(), i.pointer.any_pressed(), i.content_rect()));
        let window = [window.min.x, window.min.y, window.max.x, window.max.y];
        let held = (down && !pressed) || self.dragging();
        self.chrome.sides = reveal::open(self.chrome.sides, pointer.map(|p| (p.x, p.y)), window, &self.chrome.cards, held);
    }

    /// All cards. Returns the zoom or fit a button asked for.
    pub(crate) fn cards(&mut self, ctx: &egui::Context) -> Option<Command> {
        self.reveal(ctx);
        let mut command = None;
        let mut placed = Vec::new();
        let dark = self.dark;
        let window = ctx.content_rect();
        let sides = self.chrome.sides;
        let shows = |side: u8| sides & side != 0;

        if shows(TOP | LEFT) {
            let at = card(ctx, "menu-button", Align2::LEFT_TOP, vec2(GAP, GAP), dark, 0.0, |ui| {
                if widgets::bar_button(ui, Icon::Menu, self.chrome.menu, "", "Menu: files and view").clicked() {
                    self.chrome.menu = true;
                }
            });
            placed.push((TOP | LEFT, at));
        }
        // half the width of the tools card, to keep the tabs clear of it
        let half_tools = (TOOLS.len() as f32 * (BAR + 4.0) + 4.0) / 2.0;
        if shows(TOP) {
            let at = card(ctx, "tools", Align2::CENTER_TOP, vec2(0.0, GAP), dark, 4.0, |ui| {
                ui.horizontal(|ui| {
                    for (tool, icon, key, tip) in TOOLS {
                        if widgets::bar_button(ui, icon, self.tool == tool, key, tip).clicked() {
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
            let at = card(ctx, "tabs", Align2::RIGHT_TOP, vec2(-GAP, tabs_top), dark, 4.0, |ui| {
                ui.set_max_width(tabs_width);
                // rows as high as the buttons, so tabs and buttons share one middle line
                ui.spacing_mut().interact_size.y = BAR;
                ui.horizontal(|ui| self.tab_strip(ui));
            });
            placed.push((TOP | RIGHT, at));
        }
        // the list was asked for, so it stays until its own close button
        if self.tabs.list_shown() {
            let height = (window.height() - UNDER * 2.0 - 80.0).max(120.0);
            let at = card(ctx, "drawings", Align2::RIGHT_TOP, vec2(-GAP, tabs_top + UNDER - GAP), dark, 8.0, |ui| {
                ui.set_width(220.0);
                ui.set_max_height(height);
                self.drawings_list(ui, height);
            });
            placed.push((RIGHT, at));
        }
        let side_height = (window.height() - UNDER - GAP - 70.0).max(120.0);
        if self.chrome.menu {
            let at = card(ctx, "menu", Align2::LEFT_TOP, vec2(GAP, UNDER), dark, 8.0, |ui| {
                ui.set_width(MENU_WIDTH);
                ui.set_max_height(side_height);
                egui::ScrollArea::vertical().max_height(side_height).show(ui, |ui| self.menu(ui, &mut command));
            });
            placed.push((TOP | LEFT, at));
        } else if shows(LEFT) && self.has_style() {
            // leave room for the minimap under it
            let side_height = if self.minimap { (side_height - 170.0).max(120.0) } else { side_height };
            let at = card(ctx, "style", Align2::LEFT_TOP, vec2(GAP, UNDER), dark, 12.0, |ui| {
                ui.set_width(PANEL_WIDTH);
                ui.set_max_height(side_height);
                egui::ScrollArea::vertical().max_height(side_height).show(ui, |ui| self.style_panel(ui));
            });
            placed.push((LEFT, at));
        }
        if shows(LEFT | BOTTOM) {
            placed.extend(self.bottom_row(ctx, &mut command).map(|at| (LEFT | BOTTOM, at)));
        }
        // over the zoom row, on the same side of the window
        if self.minimap && shows(LEFT | BOTTOM) {
            let at = card(ctx, "minimap", Align2::LEFT_BOTTOM, vec2(GAP, -(GAP + BAR + 12.0)), dark, 8.0, |ui| self.minimap_card(ui));
            placed.push((LEFT | BOTTOM, at));
        }
        self.status_card(ctx);
        self.hint(ctx);
        self.chrome.cards = placed;
        command
    }

    /// Zoom, then undo and redo, then fit and minimap: three cards side by side.
    fn bottom_row(&mut self, ctx: &egui::Context, command: &mut Option<Command>) -> [Area; 3] {
        let dark = self.dark;
        let zoom = card(ctx, "zoom", Align2::LEFT_BOTTOM, vec2(GAP, -GAP), dark, 0.0, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                if widgets::bar_button(ui, Icon::Minus, false, "", "Zoom out (-)").clicked() {
                    *command = Some(Command::ZoomOut);
                }
                let percent = egui::Button::new(format!("{:.0} %", self.view.zoom * 100.0)).frame(false).min_size(vec2(78.0, BAR));
                if ui.add(percent).on_hover_text("Actual size (Z or Ctrl+0)").clicked() {
                    *command = Some(Command::Actual);
                }
                if widgets::bar_button(ui, Icon::Plus, false, "", "Zoom in (+)").clicked() {
                    *command = Some(Command::ZoomIn);
                }
            });
        });
        let left = zoom[2] - ctx.content_rect().left() + APART;
        let history = card(ctx, "history", Align2::LEFT_BOTTOM, vec2(left, -GAP), dark, 0.0, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.add_enabled_ui(self.history.can_undo(), |ui| {
                    if widgets::bar_button(ui, Icon::Undo, false, "", "Undo: take back the last change (Ctrl+Z)").clicked() {
                        self.undo();
                    }
                });
                ui.add_enabled_ui(self.history.can_redo(), |ui| {
                    if widgets::bar_button(ui, Icon::Redo, false, "", "Redo: do it again (Ctrl+Y or Ctrl+Shift+Z)").clicked() {
                        self.redo();
                    }
                });
            });
        });
        let left = history[2] - ctx.content_rect().left() + APART;
        let view = card(ctx, "view", Align2::LEFT_BOTTOM, vec2(left, -GAP), dark, 0.0, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                if widgets::bar_button(ui, Icon::Fit, false, "", "Zoom to fit the drawing (Shift+1)").clicked() {
                    *command = Some(Command::Fit);
                }
                if widgets::bar_button(ui, Icon::Map, self.minimap, "", "Minimap").clicked() {
                    self.minimap = !self.minimap;
                }
            });
        });
        [zoom, history, view]
    }

    fn menu(&mut self, ui: &mut egui::Ui, command: &mut Option<Command>) {
        ui.spacing_mut().item_spacing.y = 2.0;
        let mut top = None;
        for (ask, icon, name, tip) in [
            (Ask::Picture, Icon::Import, "Insert picture\u{2026}", "Add PNG, JPG, WebP, GIF, AVIF or SVG pictures; dragging files onto the window works too"),
            (Ask::Import, Icon::Import, "Import\u{2026}", "Add the shapes of a .rsdraw file (Ctrl+O)"),
            (Ask::Export, Icon::Export, "Export\u{2026}", "Save a copy as a .rsdraw file (Ctrl+S)"),
            (Ask::Svg, Icon::Export, "Export SVG\u{2026}", "Save an SVG picture that looks the same everywhere"),
            (Ask::Word, Icon::Export, "SVG for Word\u{2026}", "Save a small SVG with real text, to insert into Word"),
            (Ask::Png, Icon::Export, "Export PNG\u{2026}", "Save a PNG picture"),
            (Ask::Folder, Icon::Folder, "Drawings folder\u{2026}", "Choose where the drawings are kept"),
        ] {
            let line = widgets::item(ui, icon, name, tip);
            top.get_or_insert(line.rect);
            if line.clicked() {
                self.files.ask = Some(ask);
                self.chrome.menu = false;
            }
        }
        if widgets::item(ui, Icon::Fit, "Fit the drawing", "Zoom to fit the drawing (Shift+1)").clicked() {
            *command = Some(Command::Fit);
        }
        if let Some(line) = top {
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
        let out = &mut self.files.choice;
        if let Some(all) = widgets::pair(ui, "Export", !out.selected, ["All", "Selected"], ["SVG and PNG take the whole drawing", "SVG and PNG take only the selected shapes"]) {
            out.selected = !all;
        }
        if let Some(white) = widgets::pair(ui, "Behind", !out.clear, ["White", "None"], ["SVG and PNG on white", "SVG and PNG with a see-through background"]) {
            out.clear = !white;
        }
        let scales = ["PNG at the drawing's size", "PNG at twice the drawing's size", "PNG at three times the drawing's size"];
        if let Some(i) = widgets::choice(ui, "PNG size", usize::from(out.scale) - 1, ["1x", "2x", "3x"], scales) {
            out.scale = i as u8 + 1;
        }
        widgets::divider(ui);
        if let Some(light) = widgets::pair(ui, "Theme", !self.dark, ["Light", "Dark"], ["Light interface and canvas", "Dark interface and canvas"]) {
            self.set_dark(ui.ctx(), !light);
        }
        if let Some(v) = widgets::pair(ui, "Grid", self.grid, ["Show", "Hide"], ["Show the grid (G)", "Hide the grid (G)"]) {
            self.grid = v;
        }
        if let Some(v) = widgets::pair(ui, "Cards", self.autohide, ["Auto-hide", "Always"], ["Show cards only near the pointer (Tab)", "Keep all cards on screen (Tab)"]) {
            self.autohide = v;
        }
        if let Some(v) = widgets::pair(ui, "Minimap", self.minimap, ["Show", "Hide"], ["Show the minimap", "Hide the minimap"]) {
            self.minimap = v;
        }
        let then = ["Go back to Select with the new shape selected (Q)", "Stay with the drawing tool (Q)"];
        if let Some(v) = widgets::pair(ui, "Then use", !self.keep_tool, ["Select", "Same"], then) {
            self.keep_tool = !v;
        }
        let snap = ["Snap to other shapes while dragging (Ctrl flips)", "No snapping (Ctrl flips)"];
        if let Some(v) = widgets::pair(ui, "Snapping", self.snap, ["On", "Off"], snap) {
            self.snap = v;
        }
        widgets::divider(ui);
        ui.horizontal(|ui| {
            self.save_line(ui);
            let times = format!("\u{b7} {} of {} \u{b7} {:.2} ms", self.canvas.times.shown, self.canvas.total(), self.canvas.times.cpu);
            ui.weak(times).on_hover_text(format!("Shapes drawn, canvas CPU time. Frame interval {:.1} ms", self.chrome.interval));
        });
        if self.canvas.fallback {
            ui.weak("Big drawing: drawn with vello_gpu");
        }
    }

    /// Messages that must not hide: a failed save, which stays, and the outcome of an action,
    /// which closes by itself.
    fn status_card(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        if self.files.note != self.files.seen {
            self.files.seen.clone_from(&self.files.note);
            self.files.until = now + NOTE_SECONDS;
        }
        if !self.files.note.is_empty() {
            let left = self.files.until - now;
            if left > 0.0 {
                ctx.request_repaint_after(Duration::from_secs_f64(left));
            } else {
                self.files.note.clear();
                self.files.seen.clear();
            }
        }
        // above the zoom card in a narrow window
        let mut lift = if ctx.content_rect().width() < 900.0 { UNDER } else { GAP };
        if let Some(failed) = self.files.failure() {
            let area = card(ctx, "status", Align2::CENTER_BOTTOM, vec2(0.0, -lift), self.dark, 8.0, |ui| {
                ui.colored_label(widgets::RED, failed);
            });
            lift += area[3] - area[1] + APART;
        }
        if !self.files.note.is_empty() {
            egui::Area::new(egui::Id::unique("notice")).order(egui::Order::Middle).anchor(Align2::CENTER_BOTTOM, vec2(0.0, -lift)).show(ctx, |ui| {
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                // stands out from everything else without a loud colour
                let (fill, ink) = widgets::notice(self.dark);
                let frame = widgets::frame(self.dark, 0.0).fill(fill).inner_margin(egui::Margin::symmetric(16, 10));
                frame.show(ui, |ui| {
                    ui.label(egui::RichText::new(self.files.note.as_str()).size(13.0).color(ink));
                });
            });
        }
    }
}
