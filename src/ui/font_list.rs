//! The window with every font of this computer, opened from the style card.

use eframe::egui::{self, pos2, vec2, Align2, FontId, Rect, Sense, Stroke, StrokeKind};

use super::sheet;
use super::widgets::{self, colors, Paint};
use crate::app::App;
use crate::doc::{Face, Prop};
use crate::fonts;

const WIDTH: f32 = 360.0;
const ROW: f32 = 32.0;

/// What the window holds while it is open.
pub(crate) struct FontList {
    all: Vec<String>,
    /// Typed into the search box.
    find: String,
    /// The first frame puts the cursor into the search box.
    fresh: bool,
    /// The row the arrow keys are on, among those the search leaves.
    at: usize,
    /// How far the list is scrolled, and how high it showed.
    scroll: f32,
    high: f32,
    /// Bring the row `at` into view.
    follow: bool,
}

/// One font: the whole width, its name at the left. `on`: the keys are on it.
fn row(ui: &mut egui::Ui, p: &Paint, name: &str, chosen: bool, on: bool) -> egui::Response {
    let (at, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
    let fill = if chosen { Some(p.chosen) } else if on || resp.hovered() { Some(p.hover) } else { None };
    if let Some(fill) = fill {
        ui.painter().rect_filled(at, 6.0, fill);
    }
    if on {
        ui.painter().rect_stroke(at, 6.0, Stroke::new(1.0, p.accent), StrokeKind::Inside);
    }
    let ink = if chosen { p.chosen_ink } else { p.text };
    let painter = ui.painter().with_clip_rect(at.shrink2(vec2(10.0, 0.0)).intersect(ui.clip_rect()));
    painter.text(at.left_center() + vec2(10.0, 0.0), Align2::LEFT_CENTER, name, FontId::proportional(14.0), ink);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, chosen, name));
    resp
}

impl App {
    pub(crate) fn open_font_list(&mut self) {
        self.finish_gesture();
        self.chrome.menu = false;
        let all = fonts::installed();
        // start on the font in use
        let at = match self.shown_style().0.face {
            Face::Named(key) => all.iter().position(|n| n == fonts::family_of(key)).unwrap_or(0),
            _ => 0,
        };
        self.chrome.fonts = Some(FontList { all, find: String::new(), fresh: true, at, scroll: 0.0, high: 0.0, follow: true });
    }

    /// Once a frame, over everything else. `now`: the font to highlight.
    pub(crate) fn font_window(&mut self, ctx: &egui::Context) {
        let dark = self.dark;
        let now = self.shown_style().0.face;
        let Some(list) = &mut self.chrome.fonts else { return };
        let screen = ctx.content_rect();
        let mut close = false;
        let mut picked = None;
        let frame = sheet::frame(dark, egui::Margin::symmetric(24, 20));
        let modal = egui::Modal::new(egui::Id::unique("fonts")).frame(frame).show(ctx, |ui| {
            let p = colors(dark);
            ui.set_width(WIDTH);
            let (top, _) = ui.allocate_exact_size(vec2(WIDTH, 32.0), Sense::hover());
            ui.painter().text(top.left_center(), egui::Align2::LEFT_CENTER, "Fonts", egui::FontId::proportional(20.0), p.accent);
            let cross = Rect::from_min_size(pos2(top.right() - 32.0, top.top()), vec2(32.0, 32.0));
            ui.painter().rect_filled(cross, 8.0, p.button);
            close |= widgets::cross_at(ui, cross, "Close (Esc)").clicked();
            // taken before the search box can see them
            let (up, down, back, on, enter) = ui.input_mut(|i| {
                let mut key = |k| i.consume_key(egui::Modifiers::NONE, k);
                (key(egui::Key::ArrowUp), key(egui::Key::ArrowDown), key(egui::Key::PageUp), key(egui::Key::PageDown), key(egui::Key::Enter))
            });
            let search = ui.add(egui::TextEdit::singleline(&mut list.find).hint_text("Search").margin(egui::Margin::symmetric(10, 7)).desired_width(f32::INFINITY));
            if list.fresh {
                list.fresh = false;
                search.request_focus();
            }
            if search.changed() {
                list.at = 0;
                list.follow = true;
            }
            ui.add_space(8.0);
            let find = list.find.to_lowercase();
            let shown: Vec<&String> = list.all.iter().filter(|n| n.to_lowercase().contains(&find)).collect();
            if shown.is_empty() {
                ui.label("No font with that name");
            }
            let high = (screen.height() - 220.0).clamp(120.0, 440.0);
            let last = shown.len().saturating_sub(1);
            let page = (high / ROW) as usize;
            let mut at = list.at.min(last);
            if up {
                at = at.saturating_sub(1);
            }
            if down {
                at = (at + 1).min(last);
            }
            if back {
                at = at.saturating_sub(page);
            }
            if on {
                at = (at + page).min(last);
            }
            list.follow |= at != list.at;
            list.at = at;
            if enter {
                picked = shown.get(at).and_then(|name| fonts::named(name));
            }
            // rows touch, so a row's place is its number times its height
            ui.spacing_mut().item_spacing.y = 0.0;
            let mut scroll = egui::ScrollArea::vertical().max_height(high).min_scrolled_height(high).auto_shrink([false, false]);
            // the list's height is known from the second frame on
            if list.follow && list.high > 0.0 {
                list.follow = false;
                let top = at as f32 * ROW;
                let to = if at == 0 { 0.0 } else { list.scroll.min(top).max(top + ROW - list.high) };
                scroll = scroll.vertical_scroll_offset(to);
                ui.ctx().request_repaint();
            } else if list.follow {
                ui.ctx().request_repaint();
            }
            let out = scroll.show_rows(ui, ROW, shown.len(), |ui, rows| {
                let first = rows.start;
                for (i, name) in shown.get(rows).unwrap_or_default().iter().enumerate() {
                    let chosen = matches!(now, Face::Named(key) if fonts::family_of(key) == name.as_str());
                    if row(ui, &p, name, chosen, first + i == at).clicked() {
                        picked = fonts::named(name);
                    }
                }
            });
            list.scroll = out.state.clamped_offset().y;
            list.high = out.inner_rect.height();
        });
        close |= modal.should_close();
        if let Some(face) = picked {
            self.set_prop(Prop::Face(face), None);
        }
        if close || picked.is_some() {
            self.chrome.fonts = None;
            ctx.request_repaint();
        }
    }
}
