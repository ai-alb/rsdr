//! The window with every key and drag. A key is changed by clicking it.

use eframe::egui::{self, pos2, vec2, Align2, Color32, CornerRadius, CursorIcon, FontId, Rect, Sense, Stroke, StrokeKind};

use super::sheet;
use super::widgets::{self, colors, Paint, RED};
use crate::app::App;
use crate::bindings::{self, Act, Chord, Keymap};

/// What the window remembers while it is open.
#[derive(Default)]
pub(crate) struct KeysWindow {
    /// The action and place waiting for a key.
    waiting: Option<(Act, usize)>,
    /// What the last change did besides what was asked for.
    note: String,
    /// `Reset all` was clicked once.
    sure: bool,
}

/// What a click in the window asks for.
enum Ask {
    Wait(Act, usize),
    Default(Act),
    Remove(Act, usize),
    Cancel,
}

/// A section with actions, or with keys and drags that stay as they are.
pub(super) enum Section {
    Acts(&'static str, &'static [Act]),
    Fixed(&'static str, &'static [(&'static str, &'static [&'static str])]),
}

use Act::*;

pub(super) const LEFT: &[Section] = &[
    Section::Acts("Tools", &[Hand, Select, Rectangle, Diamond, Ellipse, Arrow, Line, Pen, Text, Note, Frame, Eraser, Bucket, Lasso, Laser, EyeStroke, EyeFill, AutoShape, KeepTool]),
    Section::Acts("View", &[ZoomIn, ZoomOut, Actual, Fit, ShowChosen, FillChosen, Grid, Theme, Snap, Cards, Find, ViewMode, ZenMode, Stats]),
    Section::Fixed("Always the same", &[
        ("Cancel, finish", &["Esc"]), ("Move the view", &["Space", "drag"]), ("A screen up, down", &["PgUp", "PgDn"]), ("A screen left, right", &["Shift", "PgUp / PgDn"]), ("Cut", &["Ctrl", "X"]), ("Copy", &["Ctrl", "C"]),
        ("Paste", &["Ctrl", "V"]), ("Nudge", &["Arrows"]), ("Nudge by 10", &["Shift", "Arrows"]), ("Add linked box", &["Ctrl", "Arrows"]),
        ("Follow links", &["Alt", "Arrows"]), ("15\u{b0} steps, equal sides", &["Shift", "drag"]), ("Flip snapping, unattached", &["Ctrl", "drag"]),
        ("Fix arrow end on spot", &["Alt", "drag"]), ("Drag a copy of shapes", &["Alt", "drag"]), ("Resize about the middle", &["Alt", "drag corner"]), ("Draw from the middle", &["Alt", "drag"]),
        ("With resize key: link text, picture", &["X", "drag"]),
    ]),
];
pub(super) const RIGHT: &[Section] = &[
    Section::Acts("Editor", &[Undo, Redo, Duplicate, Delete, SelectAll, CopyPicture, CopyStyle, PasteStyle, Link, Lock, Edit, Straighten, SwitchShape, TextSmaller, TextLarger, Fonts, FullSize, ShareSize, ShowWhole]),
    Section::Acts("Arrange", &[Rotate, Resize, Lower, Raise, ToBack, ToFront, MirrorAcross, MirrorDown, Group, Ungroup, WrapFrame, AlignLeft, AlignRight, AlignTop, AlignBottom]),
    Section::Acts("Files", &[Open, Picture, Save, Export, Library, Palette, Help]),
];

const COLUMN: f32 = 460.0;
/// Columns narrower than this stand one under the other.
const NARROW: f32 = 400.0;
const GAP: f32 = 24.0;
const ROW: f32 = 36.0;
const CAP: f32 = 24.0;
/// The filled bar with a section's name.
const HEAD: f32 = 34.0;
/// Between one section and the next.
const BETWEEN: f32 = 22.0;

fn cap_width(painter: &egui::Painter, word: &str) -> f32 {
    (painter.layout_no_wrap(word.to_owned(), FontId::proportional(12.0), Color32::WHITE).size().x + 12.0).max(CAP)
}

/// The caps of one key, ending at `right`. Returns their left edge.
pub(super) fn caps(painter: &egui::Painter, words: &[&str], right: f32, y: f32, fill: Color32, ink: Color32) -> f32 {
    let mut x = right;
    for word in words.iter().rev() {
        let width = cap_width(painter, word);
        let at = Rect::from_min_max(pos2(x - width, y - CAP / 2.0), pos2(x, y + CAP / 2.0));
        painter.rect_filled(at, 6.0, fill);
        painter.text(at.center(), Align2::CENTER_CENTER, *word, FontId::proportional(12.0), ink);
        x -= width + 3.0;
    }
    x + 3.0
}

/// A small button ending at `right`. Returns its left edge and whether it was clicked.
fn small(ui: &mut egui::Ui, p: &Paint, id: egui::Id, text: &str, ink: Color32, right: f32, y: f32, tip: &str) -> (f32, bool) {
    let width = cap_width(ui.painter(), text) + 4.0;
    let at = Rect::from_min_max(pos2(right - width, y - CAP / 2.0), pos2(right, y + CAP / 2.0));
    let resp = ui.interact(at, id, Sense::click());
    ui.painter().rect_filled(at, 6.0, if resp.hovered() { p.hover } else { p.button });
    ui.painter().text(at.center(), Align2::CENTER_CENTER, text, FontId::proportional(11.0), ink);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, text));
    (at.left(), resp.on_hover_text(tip).clicked())
}

/// One action and its keys, each a button.
fn act_row(ui: &mut egui::Ui, p: &Paint, map: &Keymap, waiting: Option<(Act, usize)>, act: Act, row: Rect, ask: &mut Option<Ask>) {
    let y = row.center().y;
    let id = ui.scope_id().with(("key", act as usize));
    let mut right = row.right() - 10.0;
    ui.painter().text(row.left_center() + vec2(12.0, 0.0), Align2::LEFT_CENTER, bindings::ACTS[act as usize].2, FontId::proportional(14.0), p.text);
    if let Some((_, slot)) = waiting.filter(|w| w.0 == act) {
        let (left, cancel) = small(ui, p, id.with("cancel"), "Cancel", p.text, right, y, "Leave it as it was (Esc)");
        let (left, remove) = small(ui, p, id.with("remove"), "Remove", p.text, left - 4.0, y, "No key here");
        let (left, first) = small(ui, p, id.with("default"), "Default", p.text, left - 4.0, y, "The keys it had at first");
        ui.painter().text(pos2(left - 8.0, y), Align2::RIGHT_CENTER, "Press keys\u{2026}", FontId::proportional(12.0), p.accent);
        if cancel {
            *ask = Some(Ask::Cancel);
        } else if remove {
            *ask = Some(Ask::Remove(act, slot));
        } else if first {
            *ask = Some(Ask::Default(act));
        }
        return;
    }
    let keys = map.keys(act);
    let count = keys.iter().flatten().count();
    // the place for a second key shows under the pointer; an action without any key always has it
    if count == 0 || (count == 1 && ui.rect_contains_pointer(row)) {
        let (left, add) = small(ui, p, id.with("add"), "+", p.text, right, y, if count == 0 { "Give it a key" } else { "Add a second key" });
        if add {
            *ask = Some(Ask::Wait(act, count));
        }
        right = left - 6.0;
    }
    for (slot, chord) in keys.iter().enumerate().rev() {
        let Some(chord) = chord else { continue };
        let words = chord.caps();
        let width: f32 = words.iter().map(|w| cap_width(ui.painter(), w) + 3.0).sum::<f32>() - 3.0;
        let at = Rect::from_min_max(pos2(right - width, y - CAP / 2.0), pos2(right, y + CAP / 2.0));
        let resp = ui.interact(at, id.with(slot), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        caps(ui.painter(), &words, right, y, p.chosen, p.chosen_ink);
        if resp.hovered() {
            ui.painter().rect_stroke(at.expand(2.0), 7.0, Stroke::new(1.0, p.accent), StrokeKind::Outside);
        }
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, chord.label()));
        if resp.on_hover_text("Click to change this key").clicked() {
            *ask = Some(Ask::Wait(act, slot));
        }
        right = at.left() - 6.0;
        if slot > 0 {
            let or = ui.painter().text(pos2(right, y), Align2::RIGHT_CENTER, "or", FontId::proportional(11.0), p.faint);
            right = or.left() - 6.0;
        }
    }
}

/// A box with the name in a filled bar on top and one line for each row.
fn section(ui: &mut egui::Ui, p: &Paint, map: &Keymap, waiting: Option<(Act, usize)>, part: &Section, width: f32, ask: &mut Option<Ask>) {
    let (name, rows) = match part {
        Section::Acts(name, acts) => (*name, acts.len()),
        Section::Fixed(name, fixed) => (*name, fixed.len()),
    };
    let (card, _) = ui.allocate_exact_size(vec2(width, HEAD + ROW * rows as f32), Sense::hover());
    let head = Rect::from_min_size(card.min, vec2(width, HEAD));
    ui.painter().rect_filled(head, CornerRadius { nw: 8, ne: 8, sw: 0, se: 0 }, p.chosen);
    ui.painter().text(head.left_center() + vec2(12.0, 0.0), Align2::LEFT_CENTER, name, FontId::proportional(16.0), p.chosen_ink);
    ui.painter().rect_stroke(card, 8.0, Stroke::new(1.0, p.line), StrokeKind::Outside);
    for i in 0..rows {
        let row = Rect::from_min_size(card.min + vec2(0.0, HEAD + ROW * i as f32), vec2(width, ROW));
        if !ui.is_rect_visible(row) {
            continue;
        }
        if i > 0 {
            ui.painter().hline(row.x_range(), row.top(), Stroke::new(1.0, p.line));
        }
        match part {
            Section::Acts(_, acts) => {
                if waiting.is_some_and(|w| w.0 == acts[i]) {
                    ui.painter().rect_filled(row.shrink(1.0), 6.0, p.hover);
                }
                act_row(ui, p, map, waiting, acts[i], row, ask);
            }
            Section::Fixed(_, fixed) => {
                let (what, words) = fixed[i];
                ui.painter().text(row.left_center() + vec2(12.0, 0.0), Align2::LEFT_CENTER, what, FontId::proportional(14.0), p.text);
                caps(ui.painter(), words, row.right() - 10.0, row.center().y, p.button, p.faint);
            }
        }
    }
    ui.add_space(BETWEEN);
}

impl App {
    /// The key pressed for the action that waits. Taken before anything else sees it.
    fn take_new_key(&mut self, ctx: &egui::Context) {
        let Some((act, slot)) = self.chrome.keys.waiting else { return };
        let (chord, clipboard) = ctx.input_mut(|i| {
            let chord = bindings::pressed(&i.events).first().copied();
            let clipboard = i.events.iter().any(|e| matches!(e, egui::Event::Copy | egui::Event::Cut | egui::Event::Paste(_)));
            i.events.retain(|e| !matches!(e, egui::Event::Key { .. } | egui::Event::Text(_) | egui::Event::Copy | egui::Event::Cut | egui::Event::Paste(_)));
            (chord, clipboard)
        });
        let window = &mut self.chrome.keys;
        if clipboard {
            window.note = "Ctrl+C, X and V are the clipboard\u{2019}s".into();
            return;
        }
        let Some(mut chord) = chord else { return };
        if chord == Chord::new(egui::Key::Escape, false, false, false) {
            window.waiting = None;
            return;
        }
        // held down while the mouse moves: only the key itself counts
        if matches!(act, Act::Rotate | Act::Resize) {
            chord = Chord::new(chord.key, false, false, false);
        }
        if let Some(why) = chord.fixed() {
            window.note = why.into();
            return;
        }
        let from = self.keymap.give(act, slot, chord);
        window.note = from.map_or_else(String::new, |other| format!("{} taken from \u{201c}{}\u{201d}", chord.label(), bindings::ACTS[other as usize].2));
        window.waiting = None;
    }

    /// Once a frame, over everything else.
    pub(crate) fn help_window(&mut self, ctx: &egui::Context) {
        if !self.chrome.help {
            self.chrome.keys = KeysWindow::default();
            return;
        }
        self.take_new_key(ctx);
        let dark = self.dark;
        let screen = ctx.content_rect();
        let mut close = false;
        let mut ask = None;
        let mut reset = false;
        let mut sure = self.chrome.keys.sure;
        let frame = sheet::frame(dark, egui::Margin::symmetric(24, 20));
        let modal = egui::Modal::new(egui::Id::unique("help")).frame(frame).show(ctx, |ui| {
            let p = colors(dark);
            let room = screen.width() - 96.0;
            let two = room >= 2.0 * NARROW + GAP + 16.0;
            let side = if two { COLUMN.min((room - GAP - 16.0) / 2.0) } else { COLUMN.min(room - 16.0) };
            let width = if two { 2.0 * side + GAP + 16.0 } else { side + 16.0 };
            ui.set_width(width);
            let (top, _) = ui.allocate_exact_size(vec2(width, 32.0), Sense::hover());
            ui.painter().text(top.left_center(), Align2::LEFT_CENTER, "Keyboard shortcuts", FontId::proportional(22.0), p.accent);
            let cross = Rect::from_min_size(pos2(top.right() - 32.0, top.top()), vec2(32.0, 32.0));
            ui.painter().rect_filled(cross, 8.0, p.button);
            close |= widgets::cross_at(ui, cross, "Close (Esc)").clicked();

            let (bar, _) = ui.allocate_exact_size(vec2(width, 30.0), Sense::hover());
            let y = bar.center().y;
            let note = self.chrome.keys.note.as_str();
            let (said, ink) = if note.is_empty() { ("Click a key to change it.", p.faint) } else { (note, p.accent) };
            ui.painter().text(bar.left_center(), Align2::LEFT_CENTER, said, FontId::proportional(12.0), ink);
            let right = bar.right() - 8.0;
            if sure {
                let (left, keep) = small(ui, &p, egui::Id::unique("keys keep"), "Keep mine", p.text, right, y, "Change nothing");
                let (_, yes) = small(ui, &p, egui::Id::unique("keys yes"), "Yes, reset", RED, left - 6.0, y, "Every key as it was at first");
                reset = yes;
                sure = !(keep || yes);
            } else if self.keymap != Keymap::default() {
                let at = Rect::from_min_max(pos2(right - 72.0, y - CAP / 2.0), pos2(right, y + CAP / 2.0));
                let resp = ui.interact(at, egui::Id::unique("keys reset"), Sense::click());
                ui.painter().rect_filled(at, 6.0, if resp.hovered() { p.hover } else { p.button });
                ui.painter().text(at.center(), Align2::CENTER_CENTER, "Reset all", FontId::proportional(11.0), RED);
                sure = resp.on_hover_text("Every key as it was at first").clicked();
            }
            ui.add_space(6.0);

            // a small window scrolls; without the minimum an area stays about 400 pt high
            let high = (screen.height() - 180.0).max(120.0);
            egui::ScrollArea::vertical().max_height(high).min_scrolled_height(high).show(ui, |ui| {
                ui.spacing_mut().item_spacing = vec2(GAP, 0.0);
                let waiting = self.chrome.keys.waiting;
                let map = self.keymap;
                let column = side;
                if two {
                    ui.horizontal_top(|ui| {
                        for side in [LEFT, RIGHT] {
                            ui.vertical(|ui| {
                                ui.set_width(column);
                                for part in side {
                                    section(ui, &p, &map, waiting, part, column - 2.0, &mut ask);
                                }
                            });
                        }
                    });
                } else {
                    for part in LEFT.iter().chain(RIGHT) {
                        section(ui, &p, &map, waiting, part, column - 2.0, &mut ask);
                    }
                }
            });
        });
        self.chrome.keys.sure = sure;
        if reset {
            self.keymap = Keymap::default();
            self.chrome.keys = KeysWindow::default();
        }
        if let Some(ask) = ask {
            let window = &mut self.chrome.keys;
            window.note.clear();
            window.waiting = None;
            match ask {
                Ask::Wait(act, slot) => window.waiting = Some((act, slot)),
                Ask::Default(act) => self.keymap.restore(act),
                Ask::Remove(act, slot) => self.keymap.remove(act, slot),
                Ask::Cancel => {}
            }
            ctx.request_repaint();
        }
        if close || modal.should_close() {
            self.chrome.help = false;
            ctx.request_repaint();
        }
    }
}
