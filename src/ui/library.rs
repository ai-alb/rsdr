//! The library window (Excalidraw's library): every kept item as a small picture. A press on one
//! puts a copy in the middle of the view. The pictures are drawn off the UI thread.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;

use eframe::egui::{self, pos2, vec2, Color32, Rect, Sense, Stroke, StrokeKind, Vec2};

use super::sheet;
use super::widgets::{self, colors};
use crate::app::App;
use crate::files::Ask;
use crate::library::{self, Item};
use crate::links;
use crate::png::{self, Preview};
use crate::doc::Element;

const CELL: Vec2 = vec2(132.0, 100.0);
const ACROSS: usize = 4;
const GAP: f32 = 8.0;
/// Room for the name under a picture.
const NAME: f32 = 26.0;

/// What the window holds while it is open.
pub(crate) struct LibraryWindow {
    folder: PathBuf,
    items: Vec<Item>,
    /// One for each item, once it has been drawn.
    pictures: Vec<Option<egui::TextureHandle>>,
    drawing: Option<Receiver<(usize, Preview)>>,
    /// Drawn for this theme.
    dark: Option<bool>,
    /// Why the file could not be read or written.
    problem: String,
    /// Typed into the search box: part of a name.
    find: String,
    /// The item whose new name is not in the file yet.
    unsaved: Option<usize>,
}

impl LibraryWindow {
    /// Draw every item again, for the theme `dark`.
    fn redraw(&mut self, ctx: &egui::Context, dark: bool) {
        self.dark = Some(dark);
        self.pictures = self.items.iter().map(|_| None).collect();
        let all: Vec<_> = self.items.iter().map(|i| i.elements.clone()).collect();
        let size = (CELL * ctx.pixels_per_point()).round();
        let (done, coming) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            for (at, elements) in all.into_iter().enumerate() {
                // one item that cannot be drawn stays an empty box
                let made = crate::picture::caught(|| png::preview(&elements, None, true, dark, f64::from(size.x), f64::from(size.y)));
                if let Ok(Ok(picture)) = made {
                    // the window was closed, or its items changed
                    if done.send((at, picture)).is_err() {
                        return;
                    }
                    ctx.request_repaint();
                }
            }
        });
        self.drawing = Some(coming);
    }

    fn take_pictures(&mut self, ctx: &egui::Context) {
        let Some(coming) = &self.drawing else { return };
        for (at, p) in coming.try_iter() {
            let image = egui::ColorImage::from_rgba_premultiplied([p.width.into(), p.height.into()], &p.rgba);
            if let Some(slot) = self.pictures.get_mut(at) {
                *slot = Some(ctx.load_texture("library-item", image, egui::TextureOptions::LINEAR));
            }
        }
    }
}

impl App {
    pub(crate) fn open_library(&mut self) {
        self.finish_typing();
        self.finish_gesture();
        self.chrome.menu = false;
        let folder = self.files.folder().to_path_buf();
        let (items, problem) = match library::load(&folder) {
            Ok(items) => (items, String::new()),
            Err(e) => (Vec::new(), e),
        };
        self.chrome.library = Some(LibraryWindow { folder, items, pictures: Vec::new(), drawing: None, dark: None, problem, find: String::new(), unsaved: None });
    }

    /// Keep the selected shapes, and what their frames hold, as one item.
    pub(crate) fn add_to_library(&mut self) {
        let shapes: Vec<Arc<Element>> = self.selection.with_contents(&self.drawing);
        if shapes.is_empty() {
            self.files.note = "Library: select something first".into();
            return;
        }
        let folder = self.files.folder().to_path_buf();
        let added = library::load(&folder).and_then(|mut items| {
            items.push(Item::new(crate::format::write(&shapes))?);
            library::save(&folder, &items)
        });
        self.files.note = match added {
            Ok(()) => "Added to the library".into(),
            Err(e) => format!("Not added: {e}"),
        };
    }

    /// Add the items of an Excalidraw library file that the user picks.
    pub(crate) fn import_library(&mut self, window: &eframe::Frame) {
        let dialog = rfd::FileDialog::new().add_filter("Excalidraw library", &["excalidrawlib"]).set_parent(window);
        let Some(path) = dialog.pick_file() else { return };
        self.files.note = self.add_library_file(|| library::read_file(&path));
    }

    /// Write a name typed in the library window that is not in the file yet.
    pub(crate) fn keep_item_name(&mut self) {
        let Some(window) = &mut self.chrome.library else { return };
        let Some(at) = window.unsaved.take() else { return };
        if let Err(e) = library::rename(&window.folder, at, &window.items[at]) {
            self.files.note = format!("Name not kept: {e}");
        }
    }

    /// Add the items of the Excalidraw library that `read` gives, and say what came of it.
    pub(crate) fn add_library_file(&mut self, read: impl FnOnce() -> Result<String, String> + std::panic::UnwindSafe) -> String {
        // before the file is read again, and the window with it
        self.keep_item_name();
        let folder = self.files.folder().to_path_buf();
        // an untrusted file: a panic while it is read must not take the app down
        let done = crate::picture::caught(|| -> Result<library::Brought, String> {
            let text = read()?;
            let mut items = library::load(&folder)?;
            let brought = library::add_excalidraw(&mut items, &text)?;
            if brought.added > 0 {
                library::save(&folder, &items)?;
            }
            Ok(brought)
        })
        .unwrap_or_else(|_| Err("the file could not be read".into()));
        let note = match done {
            Ok(b) => {
                let mut note = format!("Library: {} added", b.added);
                if b.known > 0 {
                    note = format!("{note}, {} already there", b.known);
                }
                if b.left_out > 0 {
                    note = format!("{note}; {} shapes left out (not supported)", b.left_out);
                }
                note
            }
            Err(e) => format!("Not imported: {e}"),
        };
        if self.chrome.library.is_some() {
            self.open_library();
        }
        note
    }

    /// Once a frame, over everything else.
    pub(crate) fn library_window(&mut self, ctx: &egui::Context) {
        let Some(mut window) = self.chrome.library.take() else { return };
        let dark = self.dark;
        if window.dark != Some(dark) {
            window.redraw(ctx, dark);
        }
        window.take_pictures(ctx);
        let screen = ctx.content_rect();
        let (mut add, mut import, mut insert, mut remove, mut close) = (false, false, None, None, false);
        // the cursor left a name box
        let mut left = false;
        let width = ACROSS as f32 * (CELL.x + GAP);
        let frame = sheet::frame(dark, egui::Margin::symmetric(16, 16));
        let modal = egui::Modal::new(egui::Id::unique("library")).frame(frame).show(ctx, |ui| {
            let p = colors(dark);
            ui.set_width(width);
            close = sheet::header(ui, "Library", "Close (Esc)");
            ui.horizontal(|ui| {
                add = widgets::chip(ui, "Add selection", 13.0, vec2(0.0, widgets::BUTTON), false, true, "Keep the selected shapes here").clicked();
                import = widgets::chip(ui, "Import file\u{2026}", 13.0, vec2(0.0, widgets::BUTTON), false, true, "Add an Excalidraw library (.excalidrawlib)").clicked();
            });
            if !window.problem.is_empty() {
                ui.label(egui::RichText::new(&window.problem).color(widgets::RED));
            } else if window.items.is_empty() {
                ui.label(egui::RichText::new("Nothing kept yet. Select shapes, then Add selection.").color(p.faint));
            }
            if !window.items.is_empty() {
                ui.add(egui::TextEdit::singleline(&mut window.find).hint_text("Search names").margin(egui::Margin::symmetric(10, 7)).desired_width(f32::INFINITY));
            }
            let find = window.find.trim().to_lowercase();
            // the one being named stays, whatever its name has become
            let shown: Vec<usize> = (0..window.items.len()).filter(|&at| window.unsaved == Some(at) || window.items[at].name.to_lowercase().contains(&find)).collect();
            if shown.is_empty() && !window.items.is_empty() {
                ui.label(egui::RichText::new("No item with that name").color(p.faint));
            }
            let high = (screen.height() - 240.0).clamp(120.0, 520.0);
            let rows = shown.len().div_ceil(ACROSS);
            egui::ScrollArea::vertical().max_height(high).min_scrolled_height(high.min(rows as f32 * (CELL.y + NAME + GAP))).show(ui, |ui| {
                ui.spacing_mut().item_spacing = vec2(GAP, GAP);
                for row in shown.chunks(ACROSS) {
                    ui.horizontal(|ui| {
                        for &at in row {
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 2.0;
                                let (cell, resp) = ui.allocate_exact_size(CELL, Sense::click());
                                let line = if resp.hovered() { p.accent } else { p.line };
                                ui.painter().rect_stroke(cell, 8.0, Stroke::new(1.0, line), StrokeKind::Inside);
                                if let Some(Some(picture)) = window.pictures.get(at) {
                                    let size = picture.resolution_vec2() / ctx.pixels_per_point();
                                    let fit = ((CELL.x - 12.0) / size.x).min((CELL.y - 12.0) / size.y).min(1.0);
                                    let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                                    ui.painter().image(picture.id(), Rect::from_center_size(cell.center(), size * fit), whole, Color32::WHITE);
                                }
                                let cross = Rect::from_min_size(pos2(cell.right() - 24.0, cell.top() + 4.0), vec2(20.0, 20.0));
                                ui.painter().rect_filled(cross, 6.0, p.button);
                                // each cross needs its own id, which `cross_at` takes from the tip
                                let gone = widgets::cross_at(ui, cross, &format!("Remove item {} from the library", at + 1)).clicked();
                                if gone {
                                    remove = Some(at);
                                } else if resp.on_hover_text("Put a copy in the drawing").clicked() {
                                    insert = Some(at);
                                }
                                let id = ui.scope_id().with(("library-name", at));
                                let name = ui.add(egui::TextEdit::singleline(&mut window.items[at].name).id(id).frame(egui::Frame::NONE).hint_text("Name").char_limit(library::NAME_LIMIT).desired_width(CELL.x - 8.0));
                                if name.changed() {
                                    window.unsaved = Some(at);
                                }
                                left |= name.lost_focus();
                            });
                        }
                    });
                }
            });
        });
        // asked once: it takes the `Esc` it answers to
        let closing = close || modal.should_close();
        // before anything that reads the file again or lets the window go
        if left || insert.is_some() || remove.is_some() || import || add || closing {
            if let Some(at) = window.unsaved.take() {
                if let Err(e) = library::rename(&window.folder, at, &window.items[at]) {
                    self.files.note = format!("Name not kept: {e}");
                }
            }
        }
        if let Some(at) = insert {
            let mut copies: Vec<Element> = window.items[at].elements.iter().map(|e| Element::clone(e)).collect();
            // what points at a shape that was not kept with it lets go: that id means another here
            let ids: HashSet<u64> = copies.iter().map(|e| e.id).collect();
            for e in &mut copies {
                e.frame = e.frame.filter(|f| ids.contains(f));
                if links::target_id(&e.link).is_some_and(|id| !ids.contains(&id)) {
                    e.link.clear();
                }
            }
            self.place_copies(copies, None);
            ctx.request_repaint();
            return;
        }
        if let Some(at) = remove {
            // read again: the file is the truth, and the item must still be the one shown
            let removed = library::remove(&window.folder, at, &window.items[at]);
            match removed {
                Ok(()) => {
                    window.items.remove(at);
                    window.redraw(ctx, dark);
                }
                Err(e) => window.problem = e,
            }
            ctx.request_repaint();
        }
        if import {
            self.files.ask = Some(Ask::Library);
            ctx.request_repaint();
        }
        if add {
            self.add_to_library();
            self.open_library();
            ctx.request_repaint();
        } else if closing {
            ctx.request_repaint();
        } else {
            self.chrome.library = Some(window);
        }
    }
}
