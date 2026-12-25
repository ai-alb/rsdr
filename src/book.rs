//! All the drawings: which there are, which are open in a tab and which one is shown.
//! No `egui` here, so it can be tested on its own.

use std::sync::Arc;

use crate::history::Snapshot;
use crate::picture::encode::Jxl;

/// A longer name would push the other tabs off the strip.
const LONGEST_NAME: usize = 60;

/// One drawing and where its view was left.
#[derive(Clone)]
pub struct Sheet {
    pub id: u64,
    pub name: Arc<str>,
    /// Has a tab.
    pub open: bool,
    pub zoom: f64,
    pub x: f64,
    pub y: f64,
    pub elements: Snapshot,
    /// What becomes of pictures added from now on; not part of undo.
    pub jxl: Jxl,
}

impl Sheet {
    fn new(id: u64, name: &str) -> Self {
        Self { id, name: name.into(), open: true, zoom: 1.0, x: 0.0, y: 0.0, elements: Snapshot::default(), jxl: Jxl::Original }
    }
}

impl PartialEq for Sheet {
    /// Cheap: a drawing that changed is a new list.
    fn eq(&self, o: &Self) -> bool {
        self.id == o.id
            && self.name == o.name
            && self.open == o.open
            && self.jxl == o.jxl
            && (self.zoom, self.x, self.y) == (o.zoom, o.x, o.y)
            && Arc::ptr_eq(&self.elements, &o.elements)
    }
}

/// There is always a drawing, and the current one is open.
#[derive(Clone, PartialEq)]
pub struct Book {
    /// In the order they were made, which is also the order of the tabs.
    pub sheets: Vec<Sheet>,
    pub current: u64,
    /// The highest number a deleted drawing had since the book was read. Numbers are not used
    /// again: the database may still hold rows under them.
    gone: u64,
}

impl Default for Book {
    fn default() -> Self {
        Self::new(Vec::new(), 0)
    }
}

impl Book {
    pub fn new(sheets: Vec<Sheet>, current: u64) -> Self {
        let mut book = Self { sheets, current, gone: 0 };
        book.settle(0);
        book
    }

    /// Make sure there is a drawing and that the current one is open. `near`: the place in the
    /// list to look from for another tab.
    fn settle(&mut self, near: usize) {
        if self.sheets.is_empty() {
            self.sheets.push(Sheet::new(1, "Drawing 1"));
        }
        if self.sheets.iter().any(|s| s.id == self.current && s.open) {
            return;
        }
        if let Some(sheet) = self.sheets.iter_mut().find(|s| s.id == self.current) {
            sheet.open = true;
            return;
        }
        let near = near.min(self.sheets.len() - 1);
        let after = self.sheets[near..].iter().position(|s| s.open).map(|i| near + i);
        let found = after.or_else(|| self.sheets[..near].iter().rposition(|s| s.open)).unwrap_or(near);
        self.sheets[found].open = true;
        self.current = self.sheets[found].id;
    }

    fn place(&self, id: u64) -> Option<usize> {
        self.sheets.iter().position(|s| s.id == id)
    }

    pub fn sheet(&self, id: u64) -> Option<&Sheet> {
        self.sheets.iter().find(|s| s.id == id)
    }

    pub fn current_mut(&mut self) -> Option<&mut Sheet> {
        let current = self.current;
        self.sheets.iter_mut().find(|s| s.id == current)
    }

    pub fn open_tabs(&self) -> usize {
        self.sheets.iter().filter(|s| s.open).count()
    }

    fn next_id(&self) -> u64 {
        self.sheets.iter().map(|s| s.id).max().unwrap_or(0).max(self.gone) + 1
    }

    /// Show a drawing, giving it a tab if it has none.
    pub fn show(&mut self, id: u64) {
        if let Some(i) = self.place(id) {
            self.sheets[i].open = true;
            self.current = id;
        }
    }

    /// Start an empty drawing and show it.
    pub fn add(&mut self) {
        let id = self.next_id();
        let name = (self.sheets.len() + 1..)
            .map(|n| format!("Drawing {n}"))
            .find(|name| !self.sheets.iter().any(|s| *s.name == **name))
            .unwrap_or_default();
        self.sheets.push(Sheet::new(id, &name));
        self.current = id;
    }

    /// Take over a drawing from another book, under a new number.
    pub fn take_in(&mut self, mut sheet: Sheet) {
        sheet.id = self.next_id();
        self.sheets.push(sheet);
    }

    /// Put a drawing's tab away; the drawing stays. The last tab cannot be closed.
    pub fn close(&mut self, id: u64) {
        let Some(i) = self.place(id) else { return };
        if !self.sheets[i].open || self.open_tabs() < 2 {
            return;
        }
        self.sheets[i].open = false;
        if self.current == id {
            // no drawing has number 0, so another tab is looked for
            self.current = 0;
            self.settle(i);
        }
    }

    /// Remove a drawing for good.
    pub fn delete(&mut self, id: u64) {
        let Some(i) = self.place(id) else { return };
        // the empty drawing that replaces the last one gets a number of its own
        let fresh = self.next_id();
        self.gone = self.gone.max(id);
        self.sheets.remove(i);
        if self.sheets.is_empty() {
            self.sheets.push(Sheet::new(fresh, "Drawing 1"));
        }
        self.settle(i);
    }

    /// An empty name is ignored.
    pub fn rename(&mut self, id: u64, name: &str) {
        let name: String = name.trim().chars().take(LONGEST_NAME).collect();
        if let (Some(i), false) = (self.place(id), name.is_empty()) {
            self.sheets[i].name = name.into();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(book: &Book) -> Vec<String> {
        book.sheets.iter().map(|s| format!("{}{}{}", s.name, if s.open { "" } else { " (shut)" }, if s.id == book.current { " *" } else { "" })).collect()
    }

    #[test]
    fn tabs_open_close_and_delete() {
        let mut book = Book::default();
        book.add();
        book.add();
        assert_eq!(names(&book), ["Drawing 1", "Drawing 2", "Drawing 3 *"]);
        book.show(2);
        book.close(2);
        assert_eq!(names(&book), ["Drawing 1", "Drawing 2 (shut)", "Drawing 3 *"]);
        book.close(3);
        assert_eq!(names(&book), ["Drawing 1 *", "Drawing 2 (shut)", "Drawing 3 (shut)"]);
        book.close(1);
        assert_eq!(book.open_tabs(), 1);
        book.delete(1);
        assert_eq!(names(&book), ["Drawing 2 *", "Drawing 3 (shut)"]);
        book.rename(2, "  Plan ");
        book.rename(2, "   ");
        book.delete(3);
        assert_eq!(names(&book), ["Plan *"]);
        book.delete(2);
        assert_eq!(names(&book), ["Drawing 1 *"]);
        assert_eq!(book.current, 4);
    }

    #[test]
    fn a_bad_current_number_is_put_right() {
        let shut = Sheet { open: false, ..Sheet::new(5, "a") };
        let book = Book::new(vec![shut], 9);
        assert_eq!(names(&book), ["a *"]);
    }
}
