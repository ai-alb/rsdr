//! The floating cards: where each sits, what it holds and when it shows.

use crate::bindings::Act;
use std::time::Duration;

use eframe::egui::{self, vec2, Align2};

use super::export::Window;
use super::font_list::FontList;
use super::reencode::Reencode;
use super::to_jxl::ToJxl;
use super::icons::Icon;
use super::minimap_card::MiniMap;
use super::reveal::{self, Area, BOTTOM, LEFT, RIGHT, TOP};
use super::widgets::{self, BAR, PANEL_WIDTH};
use super::{menu_card, sheet};
use crate::app::{App, Command};
use crate::doc::Shape;
use crate::mode::Mode;
use crate::tools::Tool;

/// Space between a card and the side of the window.
const GAP: f32 = 16.0;
/// How far above the bottom `Back to drawing` stands, clear of the notices.
const BACK_UP: f32 = 112.0;
/// Top of the cards under the top row.
const UNDER: f32 = 68.0;
/// Between the groups of the bottom row.
const APART: f32 = 10.0;
/// How long a message stays.
const NOTE_SECONDS: f64 = 1.5;

const TOOLS: [(Tool, Icon, Act, &str); 16] = [
    (Tool::Hand, Icon::Hand, Act::Hand, "Hand: drag to move the view"),
    (Tool::Select, Icon::Select, Act::Select, "Select: click or drag around shapes, Shift to add"),
    (Tool::Lasso, Icon::Lasso, Act::Lasso, "Lasso: drag a loop round shapes to select them, Shift to add"),
    (Tool::Draw(Shape::Rectangle), Icon::Rectangle, Act::Rectangle, "Rectangle: drag to draw, Shift for a square"),
    (Tool::Draw(Shape::Diamond), Icon::Diamond, Act::Diamond, "Diamond: drag to draw, Shift for equal sides"),
    (Tool::Draw(Shape::Ellipse), Icon::Ellipse, Act::Ellipse, "Ellipse: drag to draw, Shift for a circle"),
    (Tool::Draw(Shape::Arrow), Icon::Arrow, Act::Arrow, "Arrow: drag to draw, Shift for 15 degree steps"),
    (Tool::Draw(Shape::Line), Icon::Line, Act::Line, "Line: drag to draw, Shift for 15 degree steps"),
    (Tool::Draw(Shape::Pen), Icon::Pen, Act::Pen, "Pen: drag to draw freehand"),
    (Tool::AutoShape, Icon::AutoShape, Act::AutoShape, "Draw to shape: draw a box, diamond, oval, triangle, star, line or arrow by hand"),
    (Tool::Text, Icon::Text, Act::Text, "Text: click to type; Esc or Ctrl+Enter ends"),
    (Tool::Note, Icon::Note, Act::Note, "Sticky note: click, or drag to size it, then type"),
    (Tool::Erase, Icon::Eraser, Act::Eraser, "Eraser: drag over shapes, release to remove them; hold Alt to keep"),
    (Tool::Bucket, Icon::Bucket, Act::Bucket, "Bucket fill: click a shape to give it the chosen background"),
    (Tool::Draw(Shape::Frame), Icon::Frame, Act::Frame, "Frame: drag round shapes; they are cut to it and move with it"),
    (Tool::Laser, Icon::Laser, Act::Laser, "Laser pointer: drag to point; the trail fades"),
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
    /// `Reset settings` was clicked once.
    pub reset_sure: bool,
    /// The window with the keys is open.
    pub help: bool,
    /// The command palette, while it is open.
    pub palette: Option<super::palette::Palette>,
    pub keys: super::help::KeysWindow,
    /// The window with every font, while it is open.
    pub fonts: Option<FontList>,
    /// The library window, while it is open.
    pub library: Option<super::library::LibraryWindow>,
    /// The window that re-encodes pictures, while it is open.
    pub reencode: Option<Reencode>,
    /// Pictures being converted to JPEG XL, and what was said of those kept.
    pub(crate) to_jxl: ToJxl,
    /// Pictures whose hidden parts are being deleted.
    pub(crate) cropping: Option<crate::crop::Cutting>,
    /// The export window, while it is open.
    pub export: Option<Window>,
    /// `Tab` was pressed: switch auto-hide.
    pub tab: bool,
    /// Time since the last frame, for the menu.
    pub interval: f32,
    pub(super) map: MiniMap,
}

impl Chrome {
    /// A window lies over the drawing: keys and clicks are its own.
    pub(crate) fn covered(&self) -> bool {
        self.export.is_some() || self.help || self.palette.is_some() || self.fonts.is_some() || self.reencode.is_some() || self.library.is_some()
    }

    /// Forget work on pictures that was asked for in drawings no longer here.
    pub(crate) fn drop_jobs(&mut self) {
        self.cropping = None;
        self.to_jxl.stop();
    }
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
                    self.chrome.reset_sure = false;
                }
            });
            placed.push((TOP | LEFT, at));
        }
        // half the width of the tools card, to keep the tabs clear of it
        let half_tools = (TOOLS.len() as f32 * (BAR + 4.0) + 4.0) / 2.0;
        let (edit, view) = (self.mode == Mode::Edit, self.mode == Mode::View);
        // the way out of view mode is always on screen
        if view {
            let at = card(ctx, "view-mode", Align2::CENTER_TOP, vec2(0.0, GAP), dark, 8.0, |ui| {
                ui.horizontal(|ui| {
                    ui.label("View mode");
                    if widgets::chip(ui, "Edit", 13.0, vec2(0.0, widgets::BUTTON), false, true, &self.keymap.tip("Back to editing", Act::ViewMode)).clicked() {
                        self.set_mode(Mode::Edit);
                    }
                });
            });
            placed.push((TOP, at));
        } else if shows(TOP) {
            let at = card(ctx, "tools", Align2::CENTER_TOP, vec2(0.0, GAP), dark, 4.0, |ui| {
                ui.horizontal(|ui| {
                    for (tool, icon, act, tip) in TOOLS {
                        // the corner shows the number key if there is one
                        let keys: Vec<String> = self.keymap.keys(act).iter().flatten().map(|c| c.label()).collect();
                        let corner = keys.last().map_or("", String::as_str);
                        let tip = if keys.is_empty() { tip.to_string() } else { format!("{tip} ({})", keys.join(" or ")) };
                        if widgets::bar_button(ui, icon, self.tool == tool, corner, &tip).clicked() {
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
        if self.mode != Mode::Zen && shows(TOP | RIGHT) {
            let at = card(ctx, "tabs", Align2::RIGHT_TOP, vec2(-GAP, tabs_top), dark, 4.0, |ui| {
                ui.set_max_width(tabs_width);
                // rows as high as the buttons, so tabs and buttons share one middle line
                ui.spacing_mut().interact_size.y = BAR;
                ui.horizontal(|ui| self.tab_strip(ui));
            });
            placed.push((TOP | RIGHT, at));
        }
        // the list was asked for, so it stays until its own close button
        if self.mode != Mode::Zen && self.tabs.list_shown() {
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
            let at = self.menu_area(ctx, side_height, &mut command);
            placed.push((TOP | LEFT, at));
        } else if edit && shows(LEFT) && self.has_style() {
            // leave room for the minimap under it
            let side_height = if self.minimap { (side_height - 170.0).max(120.0) } else { side_height };
            let at = card(ctx, "style", Align2::LEFT_TOP, vec2(GAP, UNDER), dark, 12.0, |ui| {
                ui.set_width(PANEL_WIDTH);
                ui.set_max_height(side_height);
                egui::ScrollArea::vertical().max_height(side_height).show(ui, |ui| self.style_panel(ui));
            });
            placed.push((LEFT, at));
        }
        if self.mode != Mode::Zen && shows(LEFT | BOTTOM) {
            placed.extend(self.bottom_row(ctx, &mut command).map(|at| (LEFT | BOTTOM, at)));
        }
        // over the zoom row, on the same side of the window
        if self.mode != Mode::Zen && self.minimap && shows(LEFT | BOTTOM) {
            let at = card(ctx, "minimap", Align2::LEFT_BOTTOM, vec2(GAP, -(GAP + BAR + 12.0)), dark, 8.0, |ui| self.minimap_card(ui));
            placed.push((LEFT | BOTTOM, at));
        }
        // the keys window, alone in the bottom right corner
        if self.mode != Mode::Zen && shows(RIGHT | BOTTOM) {
            let tip = self.keymap.tip("Keyboard shortcuts", Act::Help);
            // as Excalidraw's: a small flat square with a question mark in a ring
            let area = egui::Area::new(egui::Id::unique("keys-button")).order(egui::Order::Middle).anchor(Align2::RIGHT_BOTTOM, vec2(-GAP, -GAP)).show(ctx, |ui| {
                let p = widgets::colors(dark);
                let (rect, resp) = ui.allocate_exact_size(egui::Vec2::splat(36.0), egui::Sense::click());
                let (rest, ink) = if dark { (p.card, p.text) } else { (egui::Color32::from_rgb(236, 236, 244), p.text) };
                ui.painter().rect_filled(rect, 8.0, if resp.hovered() { p.hover } else { rest });
                let mark = egui::Rect::from_center_size(rect.center(), egui::Vec2::splat(18.0));
                super::tool_icons::paint(ui.painter(), mark, super::tool_icons::HELP, ink);
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Keyboard shortcuts"));
                if resp.on_hover_text(&tip).clicked() {
                    self.finish_gesture();
                    self.chrome.menu = false;
                    self.chrome.help = true;
                }
            });
            let r = area.response.rect;
            let at = [r.min.x, r.min.y, r.max.x, r.max.y];
            placed.push((RIGHT | BOTTOM, at));
        }
        // asked for, so it stays; the list of drawings takes its place
        if self.stats && edit && !self.tabs.list_shown() {
            let at = card(ctx, "stats", Align2::RIGHT_TOP, vec2(-GAP, tabs_top + UNDER - GAP), dark, 12.0, |ui| self.stats_card(ui));
            placed.push((RIGHT, at));
        }
        self.status_card(ctx);
        self.hint(ctx);
        // moved so far off that nothing shows
        if self.canvas.total() > 0 && self.canvas.times.shown == 0 && self.typing.is_none() && self.draft.is_none() {
            card(ctx, "back", Align2::CENTER_BOTTOM, vec2(0.0, -BACK_UP), dark, 0.0, |ui| {
                let button = egui::Button::new("Back to drawing").frame(false).min_size(vec2(140.0, BAR));
                if ui.add(button).on_hover_text(self.keymap.tip("Zoom to fit the drawing", Act::Fit)).clicked() {
                    command = Some(Command::Fit);
                }
            });
        }
        self.chrome.cards = placed;
        command
    }

    /// The menu card, scrolling in a low window.
    fn menu_area(&mut self, ctx: &egui::Context, height: f32, command: &mut Option<Command>) -> Area {
        let dark = self.dark;
        let shown = egui::Area::new(egui::Id::unique("menu")).order(egui::Order::Middle).anchor(Align2::LEFT_TOP, vec2(GAP, UNDER)).show(ctx, |ui| {
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
            sheet::frame(dark, egui::Margin::same(6)).show(ui, |ui| {
                ui.set_width(menu_card::WIDTH);
                // without this the list stays at the height `egui` gives a new area, 400 points
                ui.set_max_height(height);
                egui::ScrollArea::vertical().max_height(height).show(ui, |ui| self.menu(ui, command));
            });
        });
        let r = shown.response.rect;
        [r.min.x, r.min.y, r.max.x, r.max.y]
    }

    /// Zoom, then undo and redo, then fit and minimap: three cards side by side.
    fn bottom_row(&mut self, ctx: &egui::Context, command: &mut Option<Command>) -> [Area; 3] {
        let dark = self.dark;
        let zoom = card(ctx, "zoom", Align2::LEFT_BOTTOM, vec2(GAP, -GAP), dark, 0.0, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                if widgets::bar_button(ui, Icon::Minus, false, "", &self.keymap.tip("Zoom out", Act::ZoomOut)).clicked() {
                    *command = Some(Command::ZoomOut);
                }
                let percent = egui::Button::new(format!("{:.0} %", self.view.zoom * 100.0)).frame(false).min_size(vec2(78.0, BAR));
                if ui.add(percent).on_hover_text(self.keymap.tip("Actual size", Act::Actual)).clicked() {
                    *command = Some(Command::Actual);
                }
                if widgets::bar_button(ui, Icon::Plus, false, "", &self.keymap.tip("Zoom in", Act::ZoomIn)).clicked() {
                    *command = Some(Command::ZoomIn);
                }
            });
        });
        let left = zoom[2] - ctx.content_rect().left() + APART;
        let can_change = self.mode != Mode::View;
        let history = card(ctx, "history", Align2::LEFT_BOTTOM, vec2(left, -GAP), dark, 0.0, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.add_enabled_ui(can_change && self.history.can_undo(), |ui| {
                    if widgets::bar_button(ui, Icon::Undo, false, "", &self.keymap.tip("Undo: take back the last change", Act::Undo)).clicked() {
                        self.undo();
                    }
                });
                ui.add_enabled_ui(can_change && self.history.can_redo(), |ui| {
                    if widgets::bar_button(ui, Icon::Redo, false, "", &self.keymap.tip("Redo: do it again", Act::Redo)).clicked() {
                        self.redo();
                    }
                });
            });
        });
        let left = history[2] - ctx.content_rect().left() + APART;
        let view = card(ctx, "view", Align2::LEFT_BOTTOM, vec2(left, -GAP), dark, 0.0, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                if widgets::bar_button(ui, Icon::Fit, false, "", &self.keymap.tip("Zoom to fit the drawing", Act::Fit)).clicked() {
                    *command = Some(Command::Fit);
                }
                if widgets::bar_button(ui, Icon::Map, self.minimap, "", "Minimap").clicked() {
                    self.minimap = !self.minimap;
                }
            });
        });
        [zoom, history, view]
    }

    /// Messages that must not hide: a failed save, which stays, and the outcome of an action,
    /// which closes by itself.
    fn status_card(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        if self.files.note != self.files.seen {
            self.files.seen.clone_from(&self.files.note);
            // a long message stays long enough to be read
            self.files.until = now + NOTE_SECONDS.max(self.files.note.len() as f64 * 0.1);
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
        // a long message is wrapped within the window
        let width = (ctx.content_rect().width() - 2.0 * GAP - 32.0).max(120.0);
        if let Some(failed) = self.files.failure() {
            let area = card(ctx, "status", Align2::CENTER_BOTTOM, vec2(0.0, -lift), self.dark, 8.0, |ui| {
                let words = ui.painter().layout(failed.to_string(), egui::FontId::proportional(13.0), widgets::RED, width);
                ui.label(words);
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
                    let words = ui.painter().layout(self.files.note.to_string(), egui::FontId::proportional(13.0), ink, width);
                    ui.label(words);
                });
            });
        }
    }
}
