//! Copy, cut and paste of shapes, and pictures leaving the app as files.

use std::sync::Arc;

use eframe::egui;
use vello_common::kurbo::{Point, Rect};

use crate::app::App;
use crate::dnd::out;
use crate::doc::Element;
use crate::geom;
use crate::links;
use crate::picture::Picture;

#[derive(Default)]
pub(crate) struct Copied {
    shapes: Vec<Element>,
    /// The clipboard's number after the copy: another means something else was copied since.
    number: u32,
    /// V went down as an ordinary key. `egui` keeps back the press of Ctrl+V, so a release
    /// without a press is a paste.
    v_down: bool,
}

/// The pictures among the shapes, each once.
fn pictures(shapes: &[Element]) -> Vec<Arc<Picture>> {
    let mut all: Vec<Arc<Picture>> = Vec::new();
    for p in shapes.iter().filter_map(|e| e.picture.as_ref()) {
        if all.iter().all(|seen| seen.id != p.id) {
            all.push(p.clone());
        }
    }
    all
}

impl App {
    fn chosen(&self) -> Vec<Element> {
        self.selection.elements(&self.drawing).map(|e| Element::clone(e)).collect()
    }

    /// Ctrl+C, Ctrl+X and Ctrl+V.
    pub(crate) fn clipboard_keys(&mut self, ctx: &egui::Context) {
        let events: Vec<egui::Event> = ctx.input(|i| {
            let wanted = |e: &&egui::Event| matches!(e, egui::Event::Paste(_) | egui::Event::PasteImage(_) | egui::Event::Copy | egui::Event::Cut | egui::Event::Key { key: egui::Key::V, .. });
            i.events.iter().filter(wanted).cloned().collect()
        });
        for event in events {
            match event {
                egui::Event::Paste(text) => self.paste_text(&text),
                egui::Event::PasteImage(image) => self.paste_picture(ctx, image),
                egui::Event::Copy => self.copy_chosen(false),
                egui::Event::Cut => self.copy_chosen(true),
                egui::Event::Key { pressed: true, .. } => self.copied.v_down = true,
                egui::Event::Key { pressed: false, .. } => {
                    if !std::mem::take(&mut self.copied.v_down) {
                        self.paste_copied();
                    }
                }
                _ => {}
            }
        }
    }

    /// The selected pictures go to the clipboard as files; all selected shapes are kept to be
    /// pasted back here.
    fn copy_chosen(&mut self, cut: bool) {
        let shapes = self.chosen();
        if self.busy() || shapes.is_empty() {
            return;
        }
        match out::copy(&pictures(&shapes)) {
            Ok(number) => {
                (self.copied.shapes, self.copied.number) = (shapes, number);
                if cut {
                    self.edit(|s, d| s.delete(d));
                }
            }
            Err(e) => self.files.note = format!("Not copied: {e}"),
        }
    }

    /// Put what was copied here in the middle of the view, unless the clipboard has moved on.
    fn paste_copied(&mut self) {
        if self.busy() || self.copied.shapes.is_empty() || self.copied.number != out::number() {
            return;
        }
        let mut copies = self.copied.shapes.clone();
        let Some(all) = copies.iter().map(geom::bounds).reduce(|a: Rect, b| a.union(b)) else { return };
        let centre = Point::new(self.canvas_size.width / 2.0, self.canvas_size.height / 2.0);
        let by = self.view.affine().inverse() * centre - all.center();
        for e in &mut copies {
            e.map_points(|p| p + by);
        }
        let mut next = self.next_seed;
        links::renumber(&mut copies, &mut next);
        self.next_seed = next;
        self.edit(|s, d| {
            s.choose(copies.iter().map(|e| e.id).collect::<Vec<_>>());
            for e in copies {
                d.add(e);
            }
            links::update(Arc::make_mut(&mut d.elements).as_mut_slice());
            true
        });
    }

    /// Pictures being moved have left the window: they go back where they were, and their
    /// files are dragged on instead.
    pub(crate) fn drag_out(&mut self) {
        if !self.selection.moving() || !out::outside() {
            return;
        }
        let pictures = pictures(&self.chosen());
        if pictures.is_empty() {
            return;
        }
        if self.selection.cancel(&mut self.drawing) {
            self.revision += 1;
        }
        if let Err(e) = out::drag(&pictures) {
            self.files.note = format!("Not dragged out: {e}");
        }
    }
}
