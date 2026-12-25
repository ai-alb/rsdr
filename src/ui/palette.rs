//! The command palette (Excalidraw `CommandPalette/`): every action by name. Type to narrow,
//! arrows to choose, `Enter` to do it.

use eframe::egui::{self, pos2, vec2, Align, Align2, FontId, Key, Modifiers, Sense};

use super::help::{caps, Section, LEFT, RIGHT};
use super::sheet;
use super::widgets::{colors, Paint};
use crate::app::App;
use crate::bindings::{Act, ACTS};

const WIDTH: f32 = 560.0;
const ROW: f32 = 34.0;
/// The line with a group's name.
const HEAD: f32 = 28.0;

/// What the window holds while it is open.
#[derive(Default)]
pub(crate) struct Palette {
    /// Typed into the search box.
    find: String,
    /// The line `Enter` does.
    at: usize,
    /// The first frame puts the cursor into the search box.
    fresh: bool,
}

/// How well `name` answers to `find`, both in lower case: lower is better. `None`: not at all.
/// The words as typed come first, then letters that appear in that order.
fn rank(name: &str, find: &str) -> Option<usize> {
    if let Some(at) = name.find(find) {
        return Some(at);
    }
    let mut letters = name.chars();
    find.chars().filter(|c| !c.is_whitespace()).all(|c| letters.any(|l| l == c)).then_some(name.len() + 1)
}

/// The name a line shows.
fn title(act: Act, name: &'static str) -> &'static str {
    match act {
        Act::Help => "Keyboard shortcuts",
        _ => name,
    }
}

/// One command: its name at the left, its key at the right.
fn row(ui: &mut egui::Ui, p: &Paint, name: &str, words: &[&str], on: bool) -> egui::Response {
    let (at, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
    if on {
        ui.painter().rect_filled(at, 8.0, p.chosen);
    } else if resp.hovered() {
        ui.painter().rect_filled(at, 8.0, p.hover);
    }
    let ink = if on { p.chosen_ink } else { p.text };
    ui.painter().text(at.left_center() + vec2(12.0, 0.0), Align2::LEFT_CENTER, name, FontId::proportional(14.0), ink);
    caps(ui.painter(), words, at.right() - 10.0, at.center().y, p.button, p.faint);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, name));
    resp
}

/// The keys at the foot of the window, each with what it does.
fn foot(ui: &mut egui::Ui, p: &Paint) {
    let (at, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
    let y = at.center().y;
    let mut x = at.right() - 4.0;
    for (words, what) in [(&["Esc"][..], "close"), (&["Enter"][..], "run"), (&["Up", "Down"][..], "choose")] {
        let text = ui.painter().text(pos2(x, y), Align2::RIGHT_CENTER, what, FontId::proportional(12.0), p.faint);
        x = caps(ui.painter(), words, text.left() - 6.0, y, p.button, p.faint) - 18.0;
    }
}

impl App {
    pub(crate) fn open_palette(&mut self) {
        self.finish_typing();
        self.finish_gesture();
        self.chrome.menu = false;
        self.chrome.palette = Some(Palette { fresh: true, ..Palette::default() });
    }

    /// Once a frame, over everything else.
    pub(crate) fn palette_window(&mut self, ctx: &egui::Context) {
        let dark = self.dark;
        let Some(mut window) = self.chrome.palette.take() else { return };
        // before the box, which would move its cursor or give up the keyboard with them
        let (up, down, enter) = ctx.input_mut(|i| (i.consume_key(Modifiers::NONE, Key::ArrowUp), i.consume_key(Modifiers::NONE, Key::ArrowDown), i.consume_key(Modifiers::NONE, Key::Enter)));
        let find = window.find.trim().to_lowercase();
        // in the groups of the shortcuts window; while searching, best answer first and no groups
        let mut shown: Vec<(usize, &str, Act, &str)> = LEFT
            .iter()
            .chain(RIGHT)
            .filter_map(|section| match section {
                Section::Acts(group, acts) => Some((*group, *acts)),
                Section::Fixed(..) => None,
            })
            .flat_map(|(group, acts)| acts.iter().map(move |&act| (group, act)))
            // the turn key is held while the mouse moves: no line can do that
            .filter(|&(_, act)| !matches!(act, Act::Rotate | Act::Resize | Act::Palette) && self.mode.allows(act))
            .filter_map(|(group, act)| {
                let name = title(act, ACTS[act as usize].2);
                rank(&name.to_lowercase(), &find).map(|r| (r, group, act, name))
            })
            .collect();
        if !find.is_empty() {
            // a stable sort: equal answers keep the order of the groups
            shown.sort_by_key(|&(r, ..)| r);
        }
        let last = shown.len().saturating_sub(1);
        window.at = window.at.min(last);
        if up {
            window.at = window.at.checked_sub(1).unwrap_or(last);
        }
        if down {
            window.at = if window.at >= last { 0 } else { window.at + 1 };
        }
        let mut picked = shown.get(window.at).filter(|_| enter).map(|&(_, _, act, _)| act);
        let screen = ctx.content_rect();
        let frame = sheet::frame(dark, egui::Margin::symmetric(14, 14));
        let modal = egui::Modal::new(egui::Id::unique("palette")).frame(frame).show(ctx, |ui| {
            let p = colors(dark);
            let width = WIDTH.min(screen.width() - 64.0);
            ui.set_width(width);
            let search = ui.add(egui::TextEdit::singleline(&mut window.find).hint_text("Search commands").font(FontId::proportional(16.0)).margin(egui::Margin::symmetric(12, 10)).desired_width(f32::INFINITY));
            if window.fresh {
                window.fresh = false;
                search.request_focus();
            }
            let typed = search.changed();
            if typed {
                window.at = 0;
            }
            ui.add_space(8.0);
            // the same height whatever is found, so the window does not jump
            let high = (screen.height() - 220.0).clamp(120.0, 420.0);
            egui::ScrollArea::vertical().max_height(high).min_scrolled_height(high).auto_shrink([false, false]).show(ui, |ui| {
                // back to the very top, group name included
                if typed || ((up || down) && window.at == 0) {
                    ui.scroll_to_cursor(Some(Align::TOP));
                }
                ui.spacing_mut().item_spacing.y = 2.0;
                if shown.is_empty() {
                    ui.label(egui::RichText::new("No command with that name").color(p.faint));
                }
                let mut last_group = "";
                for (i, &(_, group, act, name)) in shown.iter().enumerate() {
                    if find.is_empty() && group != last_group {
                        last_group = group;
                        let (head, _) = ui.allocate_exact_size(vec2(ui.available_width(), HEAD), Sense::hover());
                        ui.painter().text(head.left_bottom() + vec2(12.0, -4.0), Align2::LEFT_BOTTOM, group, FontId::proportional(12.0), p.faint);
                    }
                    let words = self.keymap.keys(act)[0].map_or_else(Vec::new, |c| c.caps());
                    let row = row(ui, &p, name, &words, i == window.at);
                    if i == window.at && i > 0 && (up || down) {
                        row.scroll_to_me(None);
                    }
                    if row.clicked() {
                        picked = Some(act);
                    }
                }
            });
            ui.add_space(8.0);
            foot(ui, &p);
        });
        if let Some(act) = picked {
            // the window is gone first: the action may open another
            if let Some(command) = self.run(act, ctx) {
                self.apply(command, self.canvas_size);
            }
            ctx.request_repaint();
        } else if modal.should_close() {
            ctx.request_repaint();
        } else {
            self.chrome.palette = Some(window);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_words_come_before_scattered_letters() {
        assert_eq!(rank("zoom in", "zoom"), Some(0));
        assert_eq!(rank("zoom in", "zi"), Some(8));
        assert_eq!(rank("zoom in", "x"), None);
        assert_eq!(rank("zoom in", ""), Some(0));
    }
}
