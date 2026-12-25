//! The drawing on disk as the app sees it: opening, autosave, folder choice, import, export.
//! A little over 500 lines: opening, saving and closing share the same state.

use std::io::Write as _;
use std::sync::Arc;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};

use eframe::egui;

use crate::area::Area;
use crate::app::App;
use crate::book::{Book, Sheet};
use crate::doc::Element;
use crate::format;
use crate::insert::{self, Arriving};
use crate::links;
use crate::saver::{Saver, State, Status};
use crate::store::{Settings, Store, Export};
use crate::tools::Tool;

/// Holds the chosen folder, next to the default database.
const POINTER: &str = "folder.txt";

/// What needs a file dialog. It opens after the frame's input has been dealt with.
#[derive(Clone, Copy)]
pub(crate) enum Ask {
    Import,
    Export,
    Svg,
    Word,
    Png,
    Folder,
    Picture,
    /// An Excalidraw library to add to ours.
    Library,
}

/// The bytes of an export of `kind`, and what to add to the message about them.
pub(crate) fn file_bytes(elements: &[Arc<Element>], area: Option<vello_common::kurbo::Rect>, choice: Choice, kind: Ask) -> Result<(Vec<u8>, String), String> {
    let (bytes, more) = match kind {
        Ask::Svg | Ask::Word => (crate::svg::write(elements, area, matches!(kind, Ask::Word), choice.clear, choice.dark)?.into_bytes(), String::new()),
        // a broken picture must end as a message, not as silence
        Ask::Png => crate::picture::caught(|| crate::png::write(elements, area, choice.clear, choice.dark, f64::from(choice.scale)))
            .unwrap_or_else(|_| Err("the picture could not be drawn".into()))
            .map(|(bytes, w, h)| (bytes, format!(" ({w} x {h})")))?,
        _ => (format::write(elements).into_bytes(), String::new()),
    };
    let more = format!("{more}{}", still_inside(elements, area.is_some(), choice.embed, kind));
    if !choice.embed || !matches!(kind, Ask::Svg | Ask::Word | Ask::Png) {
        return Ok((bytes, more));
    }
    let (shapes, stills) = crate::embed::clean(elements)?;
    let more = if stills > 0 { format!("{more}; animations too large to cut, first frame only in the embedded drawing: {stills}") } else { more };
    let scene = format::write(&shapes);
    let bytes = match kind {
        Ask::Png => crate::embed::png(bytes, &scene)?,
        _ => crate::embed::svg(String::from_utf8(bytes).map_err(|e| e.to_string())?, &scene).into_bytes(),
    };
    Ok((bytes, more))
}

/// What to say when a file holds more than it shows.
pub(crate) fn still_inside(elements: &[Arc<Element>], area: bool, embed: bool, kind: Ask) -> String {
    let vectors = matches!(kind, Ask::Svg | Ask::Word);
    let mut said = String::new();
    // an SVG picture is not cut: the whole of it goes into the SVG and into the embedded drawing
    let cropped = elements.iter().filter(|e| e.crop.is_some() && e.picture.as_ref().is_some_and(|p| p.kind() == "SVG")).count();
    if cropped > 0 && (vectors || (embed && matches!(kind, Ask::Png))) {
        said += &format!("; cropped SVG pictures, hidden parts still in the file: {cropped}");
    }
    if vectors && area {
        said += "; what is outside the area is hidden in the SVG, not removed";
    }
    said
}

/// What an SVG or PNG export takes in and how. All but the area is saved as a setting.
#[derive(Clone, Copy)]
pub(crate) struct Choice {
    /// The part of the drawing taken in.
    pub area: Area,
    /// No background behind the drawing.
    pub clear: bool,
    /// Colours and background as on the dark canvas.
    pub dark: bool,
    /// PNG pixels for each drawing unit: 1, 2 or 3.
    pub scale: u8,
    /// The kind of file the export window saves: 0 PNG, 1 SVG, 2 SVG for Word.
    pub file: u8,
    /// The shapes go into the picture, to be edited again from it.
    pub embed: bool,
}

impl Default for Choice {
    fn default() -> Self {
        Self { area: Area::Drawing, clear: false, dark: false, scale: 2, file: 0, embed: false }
    }
}

#[derive(Default)]
pub(crate) struct Files {
    pub choice: Choice,
    pub ask: Option<Ask>,
    /// `None`: nothing is being saved, and `problem` says why.
    saver: Option<Saver>,
    folder: PathBuf,
    /// The state last given to the saver.
    sent: Option<State>,
    problem: String,
    /// Outcome of the last import, export or folder change.
    pub note: String,
    /// The message being timed, and the `egui` time at which it closes.
    pub(crate) seen: String,
    pub(crate) until: f64,
    export: Option<Receiver<String>>,
    /// Pictures and imported drawings being read.
    pub arriving: Vec<Arriving>,
}

impl Files {
    /// Where the drawings are kept.
    pub(crate) fn folder(&self) -> &Path {
        &self.folder
    }

    /// Why the drawing is not on disk, if it is not.
    pub(crate) fn failure(&self) -> Option<String> {
        match self.saver.as_ref().map(Saver::status) {
            Some(Status::Failed(e)) => Some(format!("Not saved, trying again: {e}")),
            Some(Status::Saved | Status::Saving) => None,
            None => Some(format!("Not saving: {}", self.problem)),
        }
    }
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

/// Write beside the file, then swap, so a failed write never leaves half a file. The data is on
/// the disk before the swap, so a power loss cannot leave an empty file either.
pub(crate) fn write_file(path: &Path, data: &[u8]) -> std::io::Result<()> {
    // a name of our own: `<name>.tmp` may be a file of the user
    let mut beside = path.as_os_str().to_owned();
    beside.push(format!(".rsdraw-{}.tmp", std::process::id()));
    let beside = PathBuf::from(beside);
    let written = std::fs::File::create(&beside)
        .and_then(|mut file| file.write_all(data).and_then(|()| file.sync_all()))
        .and_then(|()| std::fs::rename(&beside, path));
    if written.is_err() {
        // best effort: the error to report is the one of the write
        let _ = std::fs::remove_file(&beside);
    }
    written
}

fn open_store(folder: &Path) -> Result<(Store, Book, Settings), String> {
    if !folder.is_dir() {
        return Err(format!("The folder {} is not there", folder.display()));
    }
    Store::open(folder)
}

pub(crate) fn yes(text: String) -> bool {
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
                // Pictures put out by earlier runs. Only with the database ours: a second window
                // would take away what the first one put on the clipboard. Off the UI thread, the
                // temporary folder may be slow.
                std::thread::spawn(|| crate::dnd::out::sweep(None));
            }
            Err(e) => self.files.problem = e,
        }
    }

    /// Show saved drawings in place of what is there.
    fn load(&mut self, ctx: &egui::Context, book: Book, s: Settings) {
        let elements = book.sheets.iter().flat_map(|sheet| sheet.elements.iter());
        self.next_seed = elements.map(|e| e.groups.iter().copied().chain(links::target_id(&e.link)).fold(e.id.max(e.seed), u64::max).saturating_add(1)).fold(self.next_seed, u64::max);
        self.book = book;
        // drawing numbers of the folder before mean other drawings here
        self.files.arriving.clear();
        self.chrome.drop_jobs();
        self.tabs.forget();
        self.show_current();
        self.grid = s.grid;
        self.set_dark(ctx, s.dark);
        self.autohide = s.autohide;
        self.minimap = s.minimap;
        self.snap = s.snap;
        self.binding = s.binding;
        self.hints = s.hints;
        self.stats = s.stats;
        self.set_export(s.export);
        crate::theme::set_paper(s.paper);
        self.keymap = s.keys;
        self.style = s.style;
        self.keep_tool = s.keep_tool;
    }

    fn export_settings(&self) -> Export {
        let c = self.files.choice;
        Export { clear: c.clear, dark: c.dark, embed: c.embed, scale: c.scale, file: c.file }
    }

    fn set_export(&mut self, e: Export) {
        self.files.choice = Choice { area: self.files.choice.area, clear: e.clear, dark: e.dark, embed: e.embed, scale: e.scale, file: e.file };
    }

    /// Every setting of the menu, the style panel and the export window as at first. The keys,
    /// the drawings and their folder stay.
    pub(crate) fn reset_settings(&mut self, ctx: &egui::Context) {
        let d = Settings::default();
        self.grid = d.grid;
        self.set_dark(ctx, d.dark);
        self.autohide = d.autohide;
        self.minimap = d.minimap;
        self.snap = d.snap;
        self.binding = d.binding;
        self.hints = d.hints;
        self.stats = d.stats;
        self.style = d.style;
        self.keep_tool = d.keep_tool;
        self.set_export(d.export);
        crate::theme::set_paper(d.paper);
        self.files.note = "Settings reset; keys unchanged".into();
    }

    fn state(&self) -> State {
        let settings = Settings {
            grid: self.grid,
            dark: self.dark,
            style: self.style,
            keep_tool: self.keep_tool,
            autohide: self.autohide,
            minimap: self.minimap,
            snap: self.snap,
            binding: self.binding,
            hints: self.hints,
            stats: self.stats,
            export: self.export_settings(),
            paper: crate::theme::paper(),
            keys: self.keymap,
        };
        State { book: self.book_now(), settings }
    }

    /// Autosave into `store` from now on. What is shown counts as already saved.
    fn start_saving(&mut self, ctx: &egui::Context, mut store: Store) {
        self.next_seed = self.next_seed.max(store.past_aside());
        if store.damaged > 0 {
            message(format!("Shapes that could not be read and were left out: {}\n\nThey are still in the database, and are tried again each time it is opened.", store.damaged));
            // said once: the same store is started again if a change of folder fails
            store.damaged = 0;
        }
        let ctx = ctx.clone();
        self.files.saver = Some(Saver::new(store, move || ctx.request_repaint()));
        self.files.sent = Some(self.state());
        self.files.problem.clear();
    }

    /// Once a frame: hand a change to the saver (not in the middle of a drag) and pick up the
    /// outcome of an export.
    pub(crate) fn autosave(&mut self) {
        match self.files.export.as_ref().map(mpsc::Receiver::try_recv) {
            Some(Ok(done)) => {
                self.files.note = done;
                self.files.export = None;
            }
            // the writing thread panicked
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                self.files.note = "Export failed".into();
                self.files.export = None;
            }
            Some(Err(mpsc::TryRecvError::Empty)) | None => {}
        }
        if self.files.saver.is_none() || self.dragging() {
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
    pub(crate) fn add(&mut self, elements: Vec<Element>) {
        self.set_tool(Tool::Select);
        let mut next = self.next_seed;
        self.edit(|selection, drawing| {
            let before = drawing.elements.len();
            let mut ids = Vec::with_capacity(elements.len());
            let mut elements = elements;
            links::renumber(&mut elements, &mut next);
            for element in elements {
                // an imported shape may come locked: it is not selected then
                if !element.locked {
                    ids.push(element.id);
                }
                drawing.add(element);
            }
            crate::frames::adopt(std::sync::Arc::make_mut(&mut drawing.elements).as_mut_slice(), &ids, None);
            let any = !ids.is_empty() || drawing.elements.len() > before;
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
            Ask::Import => self.import(ctx, window),
            Ask::Picture => self.pick_pictures(ctx, window),
            Ask::Export => self.export(ctx, window, Ask::Export),
            Ask::Svg | Ask::Word | Ask::Png => self.export(ctx, window, ask),
            Ask::Folder => self.change_folder(ctx, window),
            Ask::Library => self.import_library(window),
        }
        ctx.request_repaint();
    }

    fn import(&mut self, ctx: &egui::Context, window: &eframe::Frame) {
        let dialog = rfd::FileDialog::new().add_filter("Drawings", &["rsdraw", "excalidraw"]).set_parent(window);
        let Some(path) = dialog.pick_file() else { return };
        self.bring_in(ctx, vec![path]);
    }

    fn pick_pictures(&mut self, ctx: &egui::Context, window: &eframe::Frame) {
        let dialog = rfd::FileDialog::new().add_filter("Pictures", &insert::PICTURES).set_parent(window);
        let Some(paths) = dialog.pick_files() else { return };
        self.bring_in(ctx, paths);
    }

    /// A copy as a `.rsdraw` file (`Ask::Export`), or as an SVG (for Word or not) or PNG picture.
    fn export(&mut self, ctx: &egui::Context, window: &eframe::Frame, kind: Ask) {
        // one at a time: closing waits for the one that runs
        if self.files.export.is_some() {
            self.files.note = "Still exporting\u{2026} try again when it is done".into();
            return;
        }
        let choice = self.files.choice;
        // the .rsdraw copy always holds the whole drawing
        let taken = if matches!(kind, Ask::Export) { Area::Drawing } else { choice.area };
        let (elements, area) = self.export_parts(taken);
        // an empty frame still makes a (blank) picture
        if taken == Area::Selected && elements.is_empty() && area.is_none() {
            self.files.note = "Nothing is selected to export".into();
            return;
        }
        let name = self.book.sheet(self.book.current).map_or_else(String::new, |s| file_name(&s.name));
        let (dialog, name) = match kind {
            Ask::Svg | Ask::Word => (rfd::FileDialog::new().add_filter("SVG picture", &["svg"]), name.replace(".rsdraw", ".svg")),
            Ask::Png => (rfd::FileDialog::new().add_filter("PNG picture", &["png"]), name.replace(".rsdraw", ".png")),
            _ => (drawing_dialog(), name),
        };
        let Some(path) = dialog.set_parent(window).set_file_name(name).save_file() else { return };
        let (done, outcome) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let made = file_bytes(&elements, area, choice, kind);
            let said = match made.and_then(|(bytes, more)| write_file(&path, &bytes).map(|()| more).map_err(|e| e.to_string())) {
                Ok(more) => format!("Exported to {}{more}", path.display()),
                Err(e) => format!("Export failed: {e}"),
            };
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
                    write_file(&home.join(POINTER), self.files.folder.to_string_lossy().as_bytes()).map_err(|e| e.to_string())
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
        // a text box left empty must not be saved as a shape nobody can see
        self.finish_typing();
        // the process ends after this, and would take a running export with it
        if let Some(export) = self.files.export.take() {
            let said = export.recv().unwrap_or_else(|_| "Export failed".into());
            if said.starts_with("Export failed") {
                message(said);
            }
        }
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
                match write_file(&path, format::write(&sheet.elements).as_bytes()) {
                    Ok(()) => break,
                    Err(e) => message(format!("The copy could not be written: {e}")),
                }
            }
        }
    }

    /// The line in the menu saying whether the drawing is saved.
    pub(crate) fn save_line(&self, ui: &mut egui::Ui) {
        let place = format!("Kept in {}", self.files.folder.display());
        let colour = match self.files.saver.as_ref().map(Saver::status) {
            Some(Status::Saved) => egui::Color32::from_rgb(64, 192, 87),
            Some(Status::Saving) => egui::Color32::from_rgb(250, 176, 5),
            Some(Status::Failed(_)) | None => crate::ui::widgets::RED,
        };
        let (dot, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
        ui.painter().circle_filled(dot.center(), 4.0, colour);
        let said = match self.files.saver.as_ref().map(Saver::status) {
            Some(Status::Saved) => ui.label("Saved"),
            Some(Status::Saving) => ui.label("Saving\u{2026}"),
            // the status card says what went wrong
            Some(Status::Failed(_)) | None => ui.colored_label(crate::ui::widgets::RED, "Not saved"),
        };
        said.on_hover_text(place);
    }
}
