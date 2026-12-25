//! `Ctrl+F`: find words in the drawing (texts and labels) and go to them.

use std::sync::Arc;

use eframe::egui::{self, vec2, Align2};

use crate::app::App;
use crate::doc::Element;
use crate::geom;
use crate::tools::Tool;
use crate::ui::icons::{self, Icon};
use crate::ui::symbols;
use crate::ui::widgets;

/// Below the toolbar and its hint line.
const DOWN: f32 = 104.0;
/// Width of the box the words are typed in.
const WIDTH: f32 = 200.0;
/// Room for `12 of 34`.
const COUNT: f32 = 64.0;
/// Most characters searched for.
const MOST: usize = 200;

/// The search box while it is open.
#[derive(Default)]
pub(crate) struct Search {
    text: String,
    /// The match that is shown.
    at: usize,
    /// The box takes the keyboard on the next frame.
    grab: bool,
    /// The last search: the drawing and words it was for, and the matches.
    last: Option<(Arc<Vec<Arc<Element>>>, String, Vec<u64>)>,
}

/// One case and single spaces, so that a wrapped line is found too.
fn plain(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

/// The ids of the shapes whose text holds `wanted`, top to bottom, then left to right.
fn found(elements: &[Arc<Element>], wanted: &str) -> Vec<u64> {
    let wanted = plain(wanted);
    if wanted.is_empty() {
        return Vec::new();
    }
    let mut hits: Vec<(f64, f64, u64)> = elements
        .iter()
        .filter(|e| !e.text.is_empty() && plain(&e.text).contains(&wanted))
        .map(|e| {
            let area = geom::bounds(e);
            (area.y0, area.x0, e.id)
        })
        .collect();
    hits.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    hits.into_iter().map(|hit| hit.2).collect()
}

fn field() -> egui::Id {
    egui::Id::unique("search-field")
}

impl App {
    /// Open the box, or give it the keyboard again.
    pub(crate) fn open_search(&mut self) {
        if self.typing.is_some() {
            self.finish_typing();
        }
        self.finish_gesture();
        self.set_tool(Tool::Select);
        self.chrome.menu = false;
        self.search.get_or_insert_with(Search::default).grab = true;
    }

    /// Once a frame.
    pub(crate) fn search_box(&mut self, ctx: &egui::Context) {
        let Some(mut search) = self.search.take() else { return };
        let mut ids = match &search.last {
            Some((of, text, ids)) if Arc::ptr_eq(of, &self.drawing.elements) && *text == search.text => ids.clone(),
            _ => found(&self.drawing.elements, &search.text),
        };
        let mut go = false;
        let mut close = false;
        let dark = self.dark;
        egui::Area::new(egui::Id::unique("search-card")).order(egui::Order::Middle).anchor(Align2::CENTER_TOP, vec2(0.0, DOWN)).show(ctx, |ui| {
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
            widgets::frame(dark, 8.0).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    let p = widgets::colors(dark);
                    let field_frame = egui::Frame::NONE.fill(p.button).corner_radius(8.0).inner_margin(egui::Margin::symmetric(10, 7));
                    let (edit, count) = field_frame
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            let (glass, _) = ui.allocate_exact_size(vec2(16.0, 16.0), egui::Sense::hover());
                            icons::paint(ui.painter(), glass, Icon::Drawn(symbols::SEARCH), p.faint);
                            let edit = ui.add(egui::TextEdit::singleline(&mut search.text).id(field()).frame(egui::Frame::NONE).hint_text("Find text").desired_width(WIDTH).char_limit(MOST));
                            // room for the count, filled once the matches are known
                            let (count, _) = ui.allocate_exact_size(vec2(COUNT, 16.0), egui::Sense::hover());
                            (edit, count)
                        })
                        .inner;
                    if search.grab {
                        edit.request_focus();
                        search.grab = !edit.has_focus();
                    }
                    if edit.changed() {
                        ids = found(&self.drawing.elements, &search.text);
                        search.at = 0;
                        go = true;
                    }
                    let mut step = 0;
                    // `Enter` leaves the box: go on, and take the keyboard back
                    if edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        step = if ui.input(|i| i.modifiers.shift) { -1 } else { 1 };
                        search.grab = true;
                    }
                    search.at = search.at.min(ids.len().saturating_sub(1));
                    ui.add_enabled_ui(ids.len() > 1, |ui| {
                        if widgets::button(ui, Icon::Drawn(symbols::PREVIOUS), false, "The match before (Shift+Enter)").clicked() {
                            step = -1;
                        }
                        if widgets::button(ui, Icon::Drawn(symbols::NEXT), false, "The next match (Enter)").clicked() {
                            step = 1;
                        }
                    });
                    if step != 0 && !ids.is_empty() {
                        let back = step < 0;
                        search.at = (search.at + if back { ids.len() - 1 } else { 1 }) % ids.len();
                        go = true;
                    }
                    if !search.text.trim().is_empty() {
                        let said = if ids.is_empty() { "None".to_owned() } else { format!("{} of {}", search.at + 1, ids.len()) };
                        ui.painter().text(count.right_center(), Align2::RIGHT_CENTER, said, egui::FontId::proportional(12.0), p.faint);
                    }
                    close = widgets::button(ui, Icon::Close, false, "Close (Esc)").clicked();
                });
            });
        });
        if go {
            if let Some(&id) = ids.get(search.at) {
                self.go_to(id);
                ctx.request_repaint();
            }
        }
        if search.grab {
            ctx.request_repaint();
        }
        // kept until the words or the drawing change: a changed drawing is a new `Arc`
        search.last = Some((self.drawing.elements.clone(), search.text.clone(), ids));
        if close {
            ctx.request_repaint();
        } else {
            self.search = Some(search);
        }
    }
}
