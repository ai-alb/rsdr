//! Copy, cut and paste of shapes and of their style, and pictures leaving the app as files.

use std::sync::Arc;

use eframe::egui;
use vello_common::kurbo::{Point, Rect};

use crate::area::Area;
use crate::bindings::Act;
use crate::app::App;
use crate::arrange;
use crate::dnd::{self, out};
use crate::doc::{Element, Prop, Style};
use crate::geom;
use crate::links;
use crate::picture::encode::Jxl;
use crate::picture::Picture;

#[derive(Default)]
pub(crate) struct Copied {
    shapes: Vec<Element>,
    /// The clipboard's number after the copy: another means something else was copied since.
    number: u32,
    /// V went down as an ordinary key. `egui` keeps back the press of Ctrl+V, so a release
    /// without a press is a paste.
    v_down: bool,
    /// This press of Ctrl+V already came as text or as a picture.
    pasted: bool,
    /// The style taken with `Copy style`.
    pub(crate) style: Option<Style>,
    /// Where the right-click menu was opened, in drawing units.
    pub(crate) menu_at: Point,
    /// The clipboard held files, and nothing copied here, when that menu opened.
    pub(crate) menu_files: bool,
    /// Pictures about to be dragged out as files.
    leaving: Option<Leaving>,
    /// A picture of shapes being drawn for the clipboard.
    drawing_picture: Option<std::sync::mpsc::Receiver<Result<egui::ColorImage, String>>>,
}

/// The shapes as pixels, as the PNG export with these settings would hold them.
fn pixels(elements: &[std::sync::Arc<Element>], area: Option<vello_common::kurbo::Rect>, clear: bool, dark: bool, scale: f64) -> Result<egui::ColorImage, String> {
    let (bytes, _, _) = crate::png::write(elements, area, clear, dark, scale)?;
    let image = image::load_from_memory(&bytes).map_err(|e| e.to_string())?.into_rgba8();
    let size = [image.width() as usize, image.height() as usize];
    Ok(egui::ColorImage::from_rgba_unmultiplied(size, image.as_raw()))
}

/// How far the pointer goes, in points, before a press with Ctrl is a drag of the file.
const FILE_DRAG: f32 = 4.0;
/// Frames painted before a file drag starts: the drag holds up the app, so what is on screen
/// stays there until it ends.
const FRAMES: u8 = 2;

enum Leaving {
    /// The button went down here on a picture, with Ctrl.
    Pressed(egui::Pos2),
    /// Frames still to paint, and the pictures that then leave.
    Painting(u8, Vec<Arc<Picture>>),
}

/// Every setting of `s`. The background comes before the fill, which it would otherwise set.
fn settings(s: Style) -> [Prop; 19] {
    [
        Prop::Stroke(s.stroke),
        Prop::Ink(s.ink),
        Prop::Background(s.fill_color),
        Prop::Fill(s.fill),
        Prop::Round(s.round),
        Prop::Pressure(s.pressure),
        Prop::Width(s.width),
        Prop::Dash(s.dash),
        Prop::Look(s.look),
        Prop::Opacity(s.opacity),
        Prop::Heads(s.tail, s.head),
        Prop::Line(s.line),
        Prop::Face(s.face),
        Prop::Align(s.align),
        Prop::VAlign(s.valign),
        Prop::Size(s.size),
        Prop::DateFace(s.date_face),
        Prop::DateSize(s.date_size),
        Prop::DateForm(s.date_form),
    ]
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

    /// Ctrl+Alt+C: keep the style of the lowest selected shape.
    pub(crate) fn copy_style(&mut self) {
        let style = self.selection.elements(&self.drawing).next().map(|e| e.style);
        self.files.note = match style {
            Some(style) => {
                self.copied.style = Some(style);
                "Style copied".into()
            }
            None => "Copy style: select a shape first".into(),
        };
    }

    /// Ctrl+Alt+V: give the kept style to the selected shapes, as far as each has the setting.
    pub(crate) fn paste_style(&mut self) {
        let Some(style) = self.copied.style else {
            self.files.note = self.keymap.tip("Paste style: copy a style first", Act::CopyStyle);
            return;
        };
        self.edit(|s, d| {
            let before = d.elements.clone();
            for prop in settings(style) {
                arrange::restyle(s, d, prop);
            }
            *before != *d.elements
        });
    }

    /// Shift+Alt+C: the selected shapes, or all, on the clipboard as a picture, with the
    /// export window's background, colours and size. Drawn off the UI thread.
    pub(crate) fn copy_as_picture(&mut self, ctx: &egui::Context) {
        let whole = self.selection.is_empty();
        self.copy_picture(ctx, whole);
    }

    /// `whole`: all of the drawing, whatever is selected.
    fn copy_picture(&mut self, ctx: &egui::Context, whole: bool) {
        let (elements, area) = self.export_parts(if whole { Area::Drawing } else { Area::Selected });
        self.copy_parts(ctx, elements, area);
    }

    /// `elements` cut to `area`, on the clipboard as a picture.
    pub(crate) fn copy_parts(&mut self, ctx: &egui::Context, elements: Arc<Vec<Arc<Element>>>, area: Option<Rect>) {
        if self.busy() {
            return;
        }
        if elements.is_empty() && area.is_none() {
            self.files.note = "Copy as picture: the drawing is empty".into();
            return;
        }
        let choice = self.files.choice;
        let (done, coming) = std::sync::mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            // a broken picture must end as a message, not as silence
            let made = crate::picture::caught(|| pixels(&elements, area, choice.clear, choice.dark, f64::from(choice.scale)))
                .unwrap_or_else(|_| Err("the picture could not be drawn".into()));
            let _ = done.send(made);
            ctx.request_repaint();
        });
        self.copied.drawing_picture = Some(coming);
    }

    /// Once a frame: put a picture that is ready on the clipboard.
    pub(crate) fn take_copied_picture(&mut self, ctx: &egui::Context) {
        let Some(made) = self.copied.drawing_picture.as_ref().and_then(|r| r.try_recv().ok()) else { return };
        self.copied.drawing_picture = None;
        self.files.note = match made {
            Ok(image) => {
                let [w, h] = image.resolution();
                ctx.copy_image(image);
                format!("Copied as a picture ({w} x {h})")
            }
            Err(e) => format!("Not copied: {e}"),
        };
        ctx.request_repaint();
    }

    /// Ctrl+C, Ctrl+X and Ctrl+V.
    pub(crate) fn clipboard_keys(&mut self, ctx: &egui::Context) {
        let events: Vec<egui::Event> = ctx.input(|i| {
            let wanted = |e: &&egui::Event| matches!(e, egui::Event::Paste(_) | egui::Event::PasteImage(_) | egui::Event::Copy | egui::Event::Cut | egui::Event::Key { key: egui::Key::V, .. });
            i.events.iter().filter(wanted).cloned().collect()
        });
        for event in events {
            match event {
                egui::Event::Paste(text) => {
                    self.copied.pasted = true;
                    self.paste_text(ctx, &text);
                }
                egui::Event::PasteImage(image) => {
                    self.copied.pasted = true;
                    self.paste_picture(ctx, image);
                }
                egui::Event::Copy => self.copy_chosen(false),
                egui::Event::Cut => self.copy_chosen(true),
                egui::Event::Key { pressed: true, .. } => self.copied.v_down = true,
                egui::Event::Key { pressed: false, .. } => {
                    let pasted = std::mem::take(&mut self.copied.pasted);
                    if !std::mem::take(&mut self.copied.v_down) {
                        if self.can_paste() {
                            self.paste_copied(None);
                        } else if !pasted && !self.busy() && !ctx.input(|i| i.modifiers.alt) {
                            self.paste_files(ctx);
                        }
                    }
                }
                _ => {}
            }
        }
    }

    /// Files copied elsewhere (Explorer) come in as if opened here, in the middle of the view.
    fn paste_files(&mut self, ctx: &egui::Context) {
        let paths = dnd::clipboard_files();
        if !paths.is_empty() {
            self.bring_in(ctx, paths);
        }
    }

    /// The selected pictures go to the clipboard as files; all selected shapes are kept to be
    /// pasted back here.
    pub(crate) fn copy_chosen(&mut self, cut: bool) {
        let shapes: Vec<Element> = self.selection.with_contents(&self.drawing).iter().map(|e| Element::clone(e)).collect();
        if self.busy() || shapes.is_empty() {
            return;
        }
        match out::copy(&pictures(&shapes)) {
            Ok(number) => {
                (self.copied.shapes, self.copied.number) = (shapes, number);
                if cut {
                    self.edit(|s, d| {
                        s.add_contents(d);
                        s.delete(d)
                    });
                }
            }
            Err(e) => self.files.note = format!("Not copied: {e}"),
        }
    }

    /// Whether what was copied here is still what the clipboard holds.
    pub(crate) fn can_paste(&self) -> bool {
        !self.copied.shapes.is_empty() && self.copied.number == out::number()
    }

    /// Put what was copied here around `at`, else in the middle of the view, unless the
    /// clipboard has moved on.
    pub(crate) fn paste_copied(&mut self, at: Option<Point>) {
        if self.busy() || !self.can_paste() {
            return;
        }
        self.place_copies(self.copied.shapes.clone(), at);
    }

    /// Put copies of `copies`, with new ids, around `at`, else in the middle of the view.
    pub(crate) fn place_copies(&mut self, mut copies: Vec<Element>, at: Option<Point>) {
        let Some(all) = copies.iter().map(geom::bounds).reduce(|a: Rect, b| a.union(b)) else { return };
        let centre = Point::new(self.canvas_size.width / 2.0, self.canvas_size.height / 2.0);
        let by = at.unwrap_or_else(|| self.view.affine().inverse() * centre) - all.center();
        for e in &mut copies {
            e.map_points(|p| p + by);
        }
        let mut next = self.next_seed;
        links::renumber(&mut copies, &mut next);
        self.next_seed = next;
        let mode = self.book.sheet(self.book.current).map_or(Jxl::Original, |s| s.jxl);
        self.chrome.to_jxl.current(mode, &mut copies);
        self.edit(|s, d| {
            s.choose(copies.iter().map(|e| e.id).collect::<Vec<_>>());
            let ids: Vec<u64> = copies.iter().map(|e| e.id).collect();
            for e in copies {
                d.add(e);
            }
            crate::frames::adopt(std::sync::Arc::make_mut(&mut d.elements).as_mut_slice(), &ids, at);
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
        // not at once: the picture has to be seen back in its place first
        self.copied.leaving = Some(Leaving::Painting(FRAMES, pictures));
    }

    /// A press with Ctrl on a picture: it gets selected, and dragging then takes its file
    /// while the picture stays. `false`: an ordinary press.
    pub(crate) fn press_for_file(&mut self, p: egui::Pos2, at: Point, ctrl: bool) -> bool {
        let zoom = self.view.zoom;
        if !ctrl || self.selection.handle_at(&self.drawing, at, zoom).is_some() {
            return false;
        }
        let hit = geom::pick(&self.drawing.elements, at, 6.0 / zoom);
        let Some(id) = hit.filter(|&id| self.drawing.elements.iter().any(|e| e.id == id && e.picture.is_some())) else { return false };
        // one of several selected: they all go
        if !self.selection.elements(&self.drawing).any(|e| e.id == id) {
            self.selection.only(id);
            self.selection.grow(&self.drawing);
        }
        self.copied.leaving = Some(Leaving::Pressed(p));
        true
    }

    /// The `Drag file` button is being dragged.
    pub(crate) fn drag_file(&mut self) {
        let pictures = pictures(&self.chosen());
        if !pictures.is_empty() {
            self.copied.leaving = Some(Leaving::Painting(0, pictures));
        }
    }

    /// Once a frame: start the file drag that is due.
    pub(crate) fn file_drag(&mut self, ctx: &egui::Context, down: bool, at: Option<egui::Pos2>) {
        let Some(leaving) = self.copied.leaving.take() else { return };
        // let go before the drag began: nothing leaves
        if !down {
            return;
        }
        let pictures = match leaving {
            Leaving::Pressed(from) if at.is_some_and(|p| p.distance(from) >= FILE_DRAG) => pictures(&self.chosen()),
            Leaving::Pressed(from) => {
                self.copied.leaving = Some(Leaving::Pressed(from));
                return;
            }
            Leaving::Painting(0, pictures) => pictures,
            Leaving::Painting(frames, pictures) => {
                self.copied.leaving = Some(Leaving::Painting(frames - 1, pictures));
                ctx.request_repaint();
                return;
            }
        };
        if let Err(e) = out::drag(&pictures) {
            self.files.note = format!("Not dragged out: {e}");
        }
    }
}
