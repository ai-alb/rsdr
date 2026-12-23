//! The tab strip, the list of all drawings, and switching between them.

use std::collections::HashMap;

use eframe::egui;
use vello_common::kurbo::{Point, Vec2};

use crate::app::App;
use crate::book::Book;
use crate::files::Ask;
use crate::history::History;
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
}

impl Tabs {
    pub(crate) fn list_shown(&self) -> bool {
        self.list
    }

    /// Another folder was opened: what is known about drawing numbers no longer holds.
    pub(crate) fn forget(&mut self) {
        self.memory.clear();
        self.renaming = None;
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

    pub(crate) fn delete_drawing(&mut self, id: u64) {
        self.tabs.renaming = None;
        self.change_book(|book| book.delete(id));
    }

    fn act(&mut self, act: Option<Act>) {
        match act {
            Some(Act::Show(id)) if id != self.book.current => self.change_book(|book| book.show(id)),
            Some(Act::Close(id)) => self.change_book(|book| book.close(id)),
            Some(Act::Add) => self.change_book(Book::add),
            Some(Act::Show(_)) | None => {}
        }
    }

    /// The row of open drawings.
    pub(crate) fn tab_strip(&mut self, ui: &mut egui::Ui) {
        let mut act = None;
        if widgets::bar_button(ui, Icon::AllDrawings, self.tabs.list, "", "All drawings: open, rename or delete one").clicked() {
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
                    let current = sheet.id == self.book.current;
                    let size = egui::vec2(0.0, widgets::BAR);
                    if widgets::chip(ui, &sheet.name, 13.0, size, current, false, "Show this drawing").clicked() {
                        act = Some(Act::Show(sheet.id));
                    }
                    // the last tab stays open, so it has no cross
                    if many && widgets::close(ui, "Close the tab; the drawing is kept").clicked() {
                        act = Some(Act::Close(sheet.id));
                    }
                }
            });
        });
        self.act(act);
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
        ui.separator();
        egui::ScrollArea::vertical().max_height(height - 40.0).show(ui, |ui| {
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
                    let name = egui::RichText::new(&*sheet.name);
                    ui.label(if id == self.book.current { name.strong() } else { name });
                    ui.horizontal(|ui| {
                        if ui.button("Open").on_hover_text("Show it in a tab").clicked() {
                            act = Some(Act::Show(id));
                        }
                        if ui.button("Rename").on_hover_text("Give it another name").clicked() {
                            self.tabs.renaming = Some(Rename { id, name: sheet.name.to_string(), fresh: true });
                        }
                        let delete = egui::Button::new(egui::RichText::new("Delete").color(widgets::RED));
                        if ui.add(delete).on_hover_text("Delete this drawing for good (asks first)").clicked() {
                            self.files.ask = Some(Ask::Delete(id));
                        }
                    });
                }
                ui.separator();
            }
        });
        if let Some((id, name)) = renamed {
            self.tabs.renaming = None;
            if let Some(name) = name {
                self.change_book(|book| book.rename(id, &name));
            }
        }
        self.act(act);
    }
}
