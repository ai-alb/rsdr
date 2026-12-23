//! The drawing on disk as the app sees it: opening, autosave, folder choice, import, export.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};

use eframe::egui;

use crate::app::App;
use crate::book::{Book, Sheet};
use crate::doc::Element;
use crate::format;
use crate::saver::{Saver, State, Status};
use crate::store::{Settings, Store};
use crate::tools::Tool;

/// A larger import file is not one of ours.
const LARGEST_FILE: u64 = 50 * 1024 * 1024;
/// Holds the chosen folder, next to the default database.
const POINTER: &str = "folder.txt";
const RED: egui::Color32 = egui::Color32::from_rgb(224, 49, 49);

/// What needs a file dialog. It opens after the frame's input has been dealt with.
#[derive(Clone, Copy)]
pub(crate) enum Ask {
    Import,
    Export,
    Folder,
    /// Delete the drawing with this number, once confirmed.
    Delete(u64),
}

#[derive(Default)]
pub(crate) struct Files {
    pub ask: Option<Ask>,
    /// `None`: nothing is being saved, and `problem` says why.
    saver: Option<Saver>,
    folder: PathBuf,
    /// The state last given to the saver.
    sent: Option<State>,
    problem: String,
    /// Outcome of the last import, export or folder change.
    note: String,
    export: Option<Receiver<String>>,
}

/// `%APPDATA%\rsdraw`, made if missing.
fn home() -> Result<PathBuf, String> {
    let base = std::env::var_os("APPDATA").ok_or("APPDATA is not set")?;
    let home = PathBuf::from(base).join("rsdraw");
    std::fs::create_dir_all(&home).map_err(|e| format!("Cannot make {}: {e}", home.display()))?;
    Ok(home)
}

/// The folder chosen earlier, else the default. A choice that cannot be read is an error: falling
/// back would show an empty drawing as if the real one were gone.
fn chosen_folder() -> Result<PathBuf, String> {
    let home = home()?;
    match std::fs::read_to_string(home.join(POINTER)) {
        Ok(text) if !text.trim().is_empty() => Ok(PathBuf::from(text.trim())),
        Ok(_) => Ok(home),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(home),
        Err(e) => Err(format!("Cannot read {POINTER}: {e}")),
    }
}

/// Write beside the file, then swap, so a failed write never leaves half a file.
fn write_file(path: &Path, text: &str) -> std::io::Result<()> {
    let mut beside = path.as_os_str().to_owned();
    beside.push(".tmp");
    let beside = PathBuf::from(beside);
    std::fs::write(&beside, text)?;
    std::fs::rename(&beside, path)
}

fn open_store(folder: &Path) -> Result<(Store, Book, Settings), String> {
    if !folder.is_dir() {
        return Err(format!("The folder {} is not there", folder.display()));
    }
    Store::open(folder)
}

fn yes(text: String) -> bool {
    rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Warning)
        .set_title("rsdraw")
        .set_description(text)
        .set_buttons(rfd::MessageButtons::YesNo)
        .show()
        == rfd::MessageDialogResult::Yes
}

fn message(text: String) {
    rfd::MessageDialog::new().set_level(rfd::MessageLevel::Error).set_title("rsdraw").set_description(text).show();
}

/// A drawing's name as a file name Windows accepts.
fn file_name(name: &str) -> String {
    let safe: String = name.chars().map(|c| if c.is_control() || r#"<>:"/\|?*"#.contains(c) { '_' } else { c }).collect();
    format!("{safe}.rsdraw")
}

fn drawing_dialog() -> rfd::FileDialog {
    rfd::FileDialog::new().add_filter("rsdraw drawing", &["rsdraw"])
}

impl App {
    pub(crate) fn open_at_start(&mut self, ctx: &egui::Context) {
        let opened = chosen_folder().and_then(|folder| {
            self.files.folder = folder;
            open_store(&self.files.folder)
        });
        match opened {
            Ok((store, book, settings)) => {
                self.load(ctx, book, settings);
                self.start_saving(ctx, store);
            }
            Err(e) => self.files.problem = e,
        }
    }

    /// Show saved drawings in place of what is there.
    fn load(&mut self, ctx: &egui::Context, book: Book, s: Settings) {
        let elements = book.sheets.iter().flat_map(|sheet| sheet.elements.iter());
        self.next_seed = elements.map(|e| e.id.max(e.seed).saturating_add(1)).fold(self.next_seed, u64::max);
        self.book = book;
        self.tabs.forget();
        self.show_current();
        self.grid = s.grid;
        self.dark = s.dark;
        ctx.set_theme(if s.dark { egui::Theme::Dark } else { egui::Theme::Light });
        self.style.look = s.look;
        self.style.fill = s.fill;
        self.keep_tool = s.keep_tool;
    }

    fn state(&self) -> State {
        let settings = Settings {
            grid: self.grid,
            dark: self.dark,
            look: self.style.look,
            fill: self.style.fill,
            keep_tool: self.keep_tool,
        };
        State { book: self.book_now(), settings }
    }

    /// Autosave into `store` from now on. What is shown counts as already saved.
    fn start_saving(&mut self, ctx: &egui::Context, store: Store) {
        let ctx = ctx.clone();
        self.files.saver = Some(Saver::new(store, move || ctx.request_repaint()));
        self.files.sent = Some(self.state());
        self.files.problem.clear();
    }

    /// Once a frame: hand a change to the saver (not in the middle of a drag) and pick up the
    /// outcome of an export.
    pub(crate) fn autosave(&mut self) {
        if let Some(done) = self.files.export.as_ref().and_then(|r| r.try_recv().ok()) {
            self.files.note = done;
            self.files.export = None;
        }
        if self.files.saver.is_none() || self.busy() {
            return;
        }
        let state = self.state();
        if self.files.sent.as_ref() == Some(&state) {
            return;
        }
        if let Some(saver) = &mut self.files.saver {
            saver.save(state.clone());
        }
        self.files.sent = Some(state);
    }

    /// Put shapes on top of the drawing, selected, as one undo step.
    fn add(&mut self, elements: Vec<Element>) {
        self.set_tool(Tool::Select);
        let mut next = self.next_seed;
        self.edit(|selection, drawing| {
            let mut ids = Vec::with_capacity(elements.len());
            for mut element in elements {
                element.id = next;
                next += 1;
                ids.push(element.id);
                drawing.add(element);
            }
            let any = !ids.is_empty();
            selection.choose(ids);
            any
        });
        self.next_seed = next;
    }

    /// Open the dialog that was asked for.
    pub(crate) fn file_dialogs(&mut self, ctx: &egui::Context, window: &eframe::Frame) {
        let Some(ask) = self.files.ask.take() else { return };
        if self.busy() {
            return;
        }
        match ask {
            Ask::Import => self.import(window),
            Ask::Export => self.export(ctx, window),
            Ask::Folder => self.change_folder(ctx, window),
            Ask::Delete(id) => self.confirm_delete(id),
        }
        ctx.request_repaint();
    }

    fn confirm_delete(&mut self, id: u64) {
        let Some(sheet) = self.book.sheet(id) else { return };
        if yes(format!("Delete \"{}\" for good? This cannot be undone.", sheet.name)) {
            self.delete_drawing(id);
        }
    }

    fn import(&mut self, window: &eframe::Frame) {
        let Some(path) = drawing_dialog().set_parent(window).pick_file() else { return };
        let read = std::fs::metadata(&path)
            .and_then(|m| if m.len() > LARGEST_FILE { Err(std::io::Error::other("the file is too large")) } else { std::fs::read_to_string(&path) })
            .map_err(|e| e.to_string())
            .and_then(|text| format::read(&text));
        match read {
            Ok(elements) => {
                self.files.note = format!("Added {} shapes", elements.len());
                self.add(elements);
            }
            Err(e) => self.files.note = format!("Import failed: {e}"),
        }
    }

    fn export(&mut self, ctx: &egui::Context, window: &eframe::Frame) {
        let name = self.book.sheet(self.book.current).map_or_else(String::new, |s| file_name(&s.name));
        let Some(path) = drawing_dialog().set_parent(window).set_file_name(name).save_file() else { return };
        let text = format::write(&self.drawing.elements);
        let (done, outcome) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let said = match write_file(&path, &text) {
                Ok(()) => format!("Exported to {}", path.display()),
                Err(e) => format!("Export failed: {e}"),
            };
            // nobody is listening if the app has closed
            let _ = done.send(said);
            ctx.request_repaint();
        });
        self.files.export = Some(outcome);
        self.files.note = "Exporting\u{2026}".into();
    }

    /// Save where we are, then show the drawings of another folder (a new one starts empty). Drawings
    /// that could not be saved where they were come along, so they are not lost.
    fn change_folder(&mut self, ctx: &egui::Context, window: &eframe::Frame) {
        let dialog = rfd::FileDialog::new().set_parent(window).set_title("Folder for the drawings");
        let Some(folder) = dialog.set_directory(&self.files.folder).pick_folder() else { return };
        if self.files.saver.is_some() && folder == self.files.folder {
            return;
        }
        let state = self.state();
        let mut old = self.files.saver.take().and_then(Saver::stop);
        let saved = old.as_mut().is_some_and(|store| store.save(&state.book, &state.settings).is_ok());
        match open_store(&folder) {
            Ok((store, book, settings)) => {
                drop(old);
                let along: Vec<Sheet> =
                    if saved { Vec::new() } else { state.book.sheets.into_iter().filter(|s| !s.elements.is_empty()).collect() };
                self.load(ctx, book, settings);
                self.start_saving(ctx, store);
                self.files.note = String::new();
                if !along.is_empty() {
                    self.files.note = "The unsaved drawings were added to this folder".into();
                    self.change_book(|book| along.into_iter().for_each(|sheet| book.take_in(sheet)));
                }
                self.files.folder = folder;
                let remembered = home().and_then(|home| {
                    write_file(&home.join(POINTER), &self.files.folder.to_string_lossy()).map_err(|e| e.to_string())
                });
                if let Err(e) = remembered {
                    self.files.note = format!("The folder choice will be forgotten on close: {e}");
                }
            }
            Err(e) => {
                self.files.note = format!("Folder not changed: {e}");
                if let Some(store) = old {
                    self.start_saving(ctx, store);
                    // try the old folder again at once
                    self.files.sent = None;
                }
            }
        }
    }

    /// The window is closing: one last save. If that cannot be done, say so and offer a file.
    pub(crate) fn close(&mut self) {
        self.finish_gesture();
        let state = self.state();
        if let Some(mut store) = self.files.saver.take().and_then(Saver::stop) {
            loop {
                match store.save(&state.book, &state.settings) {
                    Ok(()) => return,
                    Err(e) if yes(format!("The last changes could not be saved: {e}\n\nTry again?")) => {}
                    Err(_) => break,
                }
            }
        }
        for sheet in state.book.sheets.iter().filter(|s| !s.elements.is_empty()) {
            while yes(format!("\"{}\" is not saved. Save a copy to a file?", sheet.name)) {
                let Some(path) = drawing_dialog().set_file_name(file_name(&sheet.name)).save_file() else { continue };
                match write_file(&path, &format::write(&sheet.elements)) {
                    Ok(()) => break,
                    Err(e) => message(format!("The copy could not be written: {e}")),
                }
            }
        }
    }

    /// The row with the file buttons and whether the drawing is saved.
    pub(crate) fn file_bar(&mut self, ui: &mut egui::Ui) {
        ui.label("Drawing");
        for (ask, name, tip) in [
            (Ask::Import, "Import\u{2026}", "Add the shapes of a .rsdraw file (Ctrl+O)"),
            (Ask::Export, "Export\u{2026}", "Save a copy as a .rsdraw file (Ctrl+S)"),
            (Ask::Folder, "Folder\u{2026}", "Choose where the drawing is kept"),
        ] {
            if ui.button(name).on_hover_text(tip).clicked() {
                self.files.ask = Some(ask);
            }
        }
        ui.separator();
        let place = format!("Kept in {}", self.files.folder.display());
        match self.files.saver.as_ref().map(Saver::status) {
            Some(Status::Saved) => ui.label("Saved"),
            Some(Status::Saving) => ui.label("Saving\u{2026}"),
            Some(Status::Failed(e)) => ui.colored_label(RED, format!("Not saved, trying again: {e}")),
            None => ui.colored_label(RED, format!("Not saving: {}", self.files.problem)),
        }
        .on_hover_text(place);
        if !self.files.note.is_empty() {
            ui.separator();
            ui.label(&self.files.note);
        }
    }
}
