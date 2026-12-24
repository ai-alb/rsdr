//! The window with every font of this computer, opened from the style card.

use eframe::egui::{self, pos2, vec2, Rect, Sense};

use super::sheet;
use super::widgets::{self, colors};
use crate::app::App;
use crate::doc::{Face, Prop};
use crate::fonts;

const WIDTH: f32 = 300.0;
const ROW: f32 = 30.0;

/// What the window holds while it is open.
pub(crate) struct FontList {
    all: Vec<String>,
    /// Typed into the search box.
    find: String,
    /// The first frame puts the cursor into the search box.
    fresh: bool,
}

impl App {
    pub(crate) fn open_font_list(&mut self) {
        self.finish_gesture();
        self.chrome.menu = false;
        self.chrome.fonts = Some(FontList { all: fonts::installed(), find: String::new(), fresh: true });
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
            let search = ui.add(egui::TextEdit::singleline(&mut list.find).hint_text("Search").desired_width(WIDTH));
            if list.fresh {
                list.fresh = false;
                search.request_focus();
            }
            let find = list.find.to_lowercase();
            let shown: Vec<&String> = list.all.iter().filter(|n| n.to_lowercase().contains(&find)).collect();
            if shown.is_empty() {
                ui.label("No font with that name");
            }
            let high = (screen.height() - 200.0).clamp(120.0, 440.0);
            egui::ScrollArea::vertical().max_height(high).min_scrolled_height(high).show_rows(ui, ROW, shown.len(), |ui, rows| {
                for name in shown.get(rows).unwrap_or_default() {
                    let chosen = matches!(now, Face::Named(key) if fonts::family_of(key) == name.as_str());
                    if widgets::chip(ui, name, 13.0, vec2(WIDTH - 16.0, ROW), chosen, false, name).clicked() {
                        picked = fonts::named(name);
                    }
                }
            });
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
