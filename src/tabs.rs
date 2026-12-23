//! The tab strip, the list of all drawings, and switching between them.

use std::collections::HashMap;

use eframe::egui;
use vello_common::kurbo::{Point, Vec2};

use crate::app::App;
use crate::book::{Book, Sheet};
use crate::history::{self, History};
use crate::select::Selection;
use crate::tools::Tool;
use crate::ui::icons::Icon;
use crate::ui::widgets;
use crate::view::View;


#[derive(Default)]
pub(crate) struct Tabs {
    /// Undo steps and selection of the drawings not shown, kept while the app runs.
    memory: HashMap<u64, (History, Selection)>,
    /// The list of all drawings is shown.
    list: bool,
    renaming: Option<Rename>,
    /// Deleted drawings, newest last. Kept until the app closes or they are removed for good.
    deleted: Vec<Gone>,
    /// Drawings brought back by undo, for redo: when, and the number.
    restored: Vec<(u64, u64)>,
    /// The status card says what was deleted last.
    notice: bool,
    /// A tab just closed, on its way to the All drawings button: name, place, time.
    flying: Option<(std::sync::Arc<str>, egui::Rect, f64)>,
}

/// A deleted drawing, with what is needed to put it back.
struct Gone {
    at: u64,
    /// Where it was in the list.
    place: usize,
    sheet: Sheet,
    /// The empty drawing that took its place, if it was the only one.
    stand_in: Option<u64>,
    history: History,
}

struct Rename {
    id: u64,
    name: String,
    /// The text box has not been given the keyboard yet.
    fresh: bool,
}

/// What a button in the strip or the list asked for.
enum Act {
    Show(u64),
    Close(u64),
    Add,
    Delete(u64),
}

impl Tabs {
    pub(crate) fn list_shown(&self) -> bool {
        self.list
    }

    /// Another folder was opened: what is known about drawing numbers no longer holds.
    pub(crate) fn forget(&mut self) {
        self.memory.clear();
        self.renaming = None;
        self.purge();
        self.restored.clear();
    }

    /// Remove the deleted drawings for good.
    fn purge(&mut self) {
        self.deleted = Vec::new();
        self.notice = false;
    }

    /// The name to show in the status card.
    pub(crate) fn notice(&self) -> Option<std::sync::Arc<str>> {
        self.deleted.last().filter(|_| self.notice).map(|gone| gone.sheet.name.clone())
    }

    pub(crate) fn dismiss_notice(&mut self) {
        self.notice = false;
    }

    /// When the newest deletion that can be undone was made.
    pub(crate) fn delete_stamp(&self) -> Option<u64> {
        self.deleted.last().map(|gone| gone.at)
    }

    /// When the newest restored drawing that redo may delete again was restored. A change to a
    /// drawing made since then rules it out, as with any redo.
    pub(crate) fn redo_delete_stamp(&self) -> Option<u64> {
        self.restored.last().map(|&(at, _)| at).filter(|&at| at > history::last_record())
    }
}

impl App {
    /// The book with the shown drawing as it is now.
    pub(crate) fn book_now(&self) -> Book {
        let mut book = self.book.clone();
        if let Some(sheet) = book.current_mut() {
            sheet.elements = self.drawing.elements.clone();
            sheet.zoom = self.view.zoom;
            sheet.x = self.view.offset.x;
            sheet.y = self.view.offset.y;
        }
        book
    }

    /// Put the current drawing of the book on the canvas.
    pub(crate) fn show_current(&mut self) {
        let Some(sheet) = self.book.current_mut() else { return };
        let (id, zoom, offset) = (sheet.id, sheet.zoom, Vec2::new(sheet.x, sheet.y));
        self.drawing.elements = sheet.elements.clone();
        self.view = View::default();
        self.view.zoom_to(Point::ZERO, zoom);
        self.view.offset = offset;
        (self.history, self.selection) = self.tabs.memory.remove(&id).unwrap_or_default();
        if self.tool != Tool::Select {
            self.selection.clear();
        }
        self.draft = None;
        self.shown_draft = None;
        self.revision += 1;
    }

    /// Change which drawings there are or which one is shown.
    pub(crate) fn change_book(&mut self, change: impl FnOnce(&mut Book)) {
        self.finish_gesture();
        self.draft = None;
        self.book = self.book_now();
        let kept = (std::mem::take(&mut self.history), std::mem::take(&mut self.selection));
        self.tabs.memory.insert(self.book.current, kept);
        change(&mut self.book);
        let book = &self.book;
        self.tabs.memory.retain(|id, _| book.sheet(*id).is_some());
        self.show_current();
    }

    /// Delete at once; undo brings it back.
    fn delete_drawing(&mut self, id: u64) {
        self.tabs.restored.clear();
        self.remove_drawing(id);
    }

    fn remove_drawing(&mut self, id: u64) {
        self.tabs.renaming = None;
        // a drag under way belongs to the undo steps kept with the drawing
        self.finish_gesture();
        let book = self.book_now();
        let Some(place) = book.sheets.iter().position(|s| s.id == id) else { return };
        let sheet = book.sheets[place].clone();
        let history = if id == self.book.current {
            std::mem::take(&mut self.history)
        } else {
            self.tabs.memory.remove(&id).map(|(history, _)| history).unwrap_or_default()
        };
        let mut stand_in = None;
        self.change_book(|book| stand_in = book.delete(id));
        self.tabs.deleted.push(Gone { at: history::stamp(), place, sheet, stand_in, history });
        self.tabs.notice = true;
    }

    /// Bring back the drawing deleted last.
    pub(crate) fn undo_delete(&mut self) {
        let Some(Gone { place, sheet, stand_in, history, .. }) = self.tabs.deleted.pop() else { return };
        let mut id = 0;
        self.change_book(|book| id = book.restore(place, sheet, stand_in));
        self.history = history;
        self.tabs.restored.push((history::stamp(), id));
        self.tabs.notice = false;
    }

    /// Delete again the drawing that undo brought back last.
    pub(crate) fn redo_delete(&mut self) {
        if let Some((_, id)) = self.tabs.restored.pop() {
            self.remove_drawing(id);
        }
    }

    fn act(&mut self, act: Option<Act>) {
        match act {
            Some(Act::Show(id)) if id != self.book.current => self.change_book(|book| book.show(id)),
            Some(Act::Close(id)) => self.change_book(|book| book.close(id)),
            Some(Act::Add) => self.change_book(Book::add),
            Some(Act::Delete(id)) => self.delete_drawing(id),
            Some(Act::Show(_)) | None => {}
        }
    }

    /// The row of open drawings.
    pub(crate) fn tab_strip(&mut self, ui: &mut egui::Ui) {
        let mut act = None;
        let mut closed = None;
        let now = ui.input(|i| i.time);
        let all = widgets::bar_button(ui, Icon::AllDrawings, self.tabs.list, "", "All drawings: open, rename or delete one");
        if all.clicked() {
            self.tabs.list = true;
        }
        if widgets::bar_button(ui, Icon::Plus, false, "", "Start a new drawing").clicked() {
            act = Some(Act::Add);
        }
        widgets::upright(ui, 24.0);
        let many = self.book.open_tabs() > 1;
        egui::ScrollArea::horizontal().show(ui, |ui| {
            ui.horizontal(|ui| {
                for sheet in self.book.sheets.iter().filter(|s| s.open) {
                    // the last tab stays open, so it has no cross
                    let (show, close, rect) = widgets::tab(ui, &sheet.name, sheet.id == self.book.current, many);
                    if close {
                        act = Some(Act::Close(sheet.id));
                        closed = Some((sheet.name.clone(), rect, now));
                    } else if show {
                        act = Some(Act::Show(sheet.id));
                    }
                }
            });
        });
        if closed.is_some() {
            self.tabs.flying = closed;
        }
        self.fly(ui, all.rect, now);
        self.act(act);
    }

    /// The closed tab shrinks into the All drawings button, which then lights up.
    fn fly(&mut self, ui: &egui::Ui, home: egui::Rect, now: f64) {
        const FLIGHT: f32 = 0.4;
        const GLOW: f32 = 0.35;
        let Some((name, from, start)) = &self.tabs.flying else { return };
        let age = (now - start) as f32;
        if age >= FLIGHT + GLOW {
            self.tabs.flying = None;
            return;
        }
        let p = widgets::colors(ui.visuals().dark_mode);
        let layer = egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("closed-tab"));
        let painter = ui.ctx().layer_painter(layer);
        if age < FLIGHT {
            let t = age / FLIGHT;
            let t = t * t * (3.0 - 2.0 * t);
            let centre = from.center() + (home.center() - from.center()) * t;
            let size = from.size() + (egui::vec2(18.0, 14.0) - from.size()) * t;
            let rect = egui::Rect::from_center_size(centre, size);
            painter.rect_filled(rect, 6.0, p.chosen);
            if t < 0.5 {
                painter.text(centre, egui::Align2::CENTER_CENTER, name, egui::FontId::proportional(13.0 * (1.0 - t)), p.chosen_ink);
            }
        } else {
            let fade = 1.0 - (age - FLIGHT) / GLOW;
            let stroke = egui::Stroke::new(2.5, p.accent.gamma_multiply(fade));
            painter.rect_stroke(home, 8.0, stroke, egui::StrokeKind::Outside);
        }
        ui.ctx().request_repaint();
    }

    /// The list of all drawings, at most `height` high.
    pub(crate) fn drawings_list(&mut self, ui: &mut egui::Ui, height: f32) {
        let mut act = None;
        let mut renamed = None;
        ui.horizontal(|ui| {
            ui.strong("All drawings");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if widgets::close(ui, "Hide this list").clicked() {
                    self.tabs.list = false;
                    self.tabs.renaming = None;
                }
            });
        });
        widgets::divider(ui);
        let below = if self.tabs.deleted.is_empty() { 40.0 } else { 80.0 };
        egui::ScrollArea::vertical().max_height(height - below).show(ui, |ui| {
            for sheet in &self.book.sheets {
                let id = sheet.id;
                if let Some(rename) = self.tabs.renaming.as_mut().filter(|r| r.id == id) {
                    let edit = ui.add(egui::TextEdit::singleline(&mut rename.name).char_limit(60));
                    if rename.fresh {
                        edit.request_focus();
                        rename.fresh = false;
                    }
                    let mut done = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    let mut dropped = false;
                    ui.horizontal(|ui| {
                        done |= ui.button("OK").on_hover_text("Use this name (Enter)").clicked();
                        dropped = ui.button("Cancel").on_hover_text("Keep the old name").clicked();
                    });
                    if done {
                        renamed = Some((id, Some(rename.name.clone())));
                    } else if dropped {
                        renamed = Some((id, None));
                    }
                } else {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        let width = (ui.available_width() - (widgets::BUTTON + 4.0) * 2.0).max(60.0);
                        if widgets::row(ui, &sheet.name, id == self.book.current, width, "Show it in a tab").clicked() {
                            act = Some(Act::Show(id));
                        }
                        if widgets::button(ui, Icon::Pen, false, "Rename").clicked() {
                            self.tabs.renaming = Some(Rename { id, name: sheet.name.to_string(), fresh: true });
                        }
                        if widgets::button(ui, Icon::Delete, false, "Delete this drawing (Undo brings it back)").clicked() {
                            act = Some(Act::Delete(id));
                        }
                    });
                }
            }
        });
        if !self.tabs.deleted.is_empty() {
            widgets::divider(ui);
            let label = format!("Delete permanently ({})", self.tabs.deleted.len());
            let button = egui::Button::new(egui::RichText::new(label).color(widgets::RED));
            if ui.add(button).on_hover_text("Remove the deleted drawings for good. This cannot be undone.").clicked() {
                self.tabs.purge();
            }
        }
        if let Some((id, name)) = renamed {
            self.tabs.renaming = None;
            if let Some(name) = name {
                self.change_book(|book| book.rename(id, &name));
            }
        }
        self.act(act);
    }
}
