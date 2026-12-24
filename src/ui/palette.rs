//! The command palette (Excalidraw `CommandPalette/`): every action by name. Type to narrow,
//! arrows to choose, `Enter` to do it.

use eframe::egui::{self, vec2, Key, Modifiers};

use super::sheet;
use super::widgets::{self, colors};
use crate::app::App;
use crate::bindings::{Act, ACTS};

const WIDTH: f32 = 420.0;
const ROW: f32 = 30.0;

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
        let mut shown: Vec<(usize, Act, &str)> = ACTS
            .iter()
            // the turn key is held while the mouse moves: no line can do that
            .filter(|&&(act, ..)| !matches!(act, Act::Rotate | Act::Resize | Act::Palette) && self.mode.allows(act))
            .filter_map(|&(act, _, name, _)| {
                let name = title(act, name);
                rank(&name.to_lowercase(), &find).map(|r| (r, act, name))
            })
            .collect();
        // a stable sort: equal answers keep the order of the shortcuts window
        shown.sort_by_key(|&(r, ..)| r);
        let last = shown.len().saturating_sub(1);
        window.at = window.at.min(last);
        if up {
            window.at = window.at.checked_sub(1).unwrap_or(last);
        }
        if down {
            window.at = if window.at >= last { 0 } else { window.at + 1 };
        }
        let mut picked = shown.get(window.at).filter(|_| enter).map(|&(_, act, _)| act);
        let screen = ctx.content_rect();
        let frame = sheet::frame(dark, egui::Margin::symmetric(16, 16));
        let modal = egui::Modal::new(egui::Id::unique("palette")).frame(frame).show(ctx, |ui| {
            ui.set_width(WIDTH);
            let search = ui.add(egui::TextEdit::singleline(&mut window.find).hint_text("Type a command").desired_width(WIDTH));
            if window.fresh {
                window.fresh = false;
                search.request_focus();
            }
            if search.changed() {
                window.at = 0;
            }
            if shown.is_empty() {
                ui.label("No command with that name");
            }
            let high = (screen.height() - 200.0).clamp(120.0, 440.0);
            egui::ScrollArea::vertical().max_height(high).min_scrolled_height(high).show(ui, |ui| {
                for (i, &(_, act, name)) in shown.iter().enumerate() {
                    let key = self.keymap.label(act);
                    let line = if key.is_empty() { name.to_string() } else { format!("{name}    {key}") };
                    let row = widgets::chip(ui, &line, 13.0, vec2(WIDTH - 16.0, ROW), i == window.at, false, name);
                    if i == window.at && (up || down) {
                        row.scroll_to_me(None);
                    }
                    if row.clicked() {
                        picked = Some(act);
                    }
                }
            });
            ui.label(egui::RichText::new("Up, Down to choose; Enter to do; Esc to close").color(colors(dark).faint));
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
