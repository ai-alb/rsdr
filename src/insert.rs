//! What comes in from files and the clipboard: pictures, drawings and text. Pictures and files
//! are read on another thread and put on the drawing they were meant for.

use std::io::{Cursor, Read as _};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::Arc;

use eframe::egui;
use vello_common::kurbo::{Point, Rect, Size, Vec2};

use crate::mode::Mode;
use crate::app::App;
use crate::dnd::{Dropped, Landed};
use crate::doc::{Element, Shape, Style};
use crate::excalidraw;
use crate::format;
use crate::library;
use crate::links;
use crate::picture::encode::Jxl;
use crate::picture::{self, origin, Picture};
use crate::text;

/// File name endings offered in the picture dialog.
pub const PICTURES: [&str; 8] = ["png", "jpg", "jpeg", "webp", "gif", "avif", "jxl", "svg"];
/// A larger drawing file is not one of ours.
const LARGEST_DRAWING: u64 = 1024 * 1024 * 1024;
/// Room a picture leaves around it when it is made to fit the window.
const ROOM: f64 = 0.8;
/// Each further picture of one drop lands this far down and right, in screen points.
const STEP: f64 = 24.0;

/// Most characters taken from pasted text; a text element holds no more than `format::MOST_TEXT` bytes.
const MOST_PASTED: usize = format::MOST_TEXT / 8;
/// The narrowest and widest that pasted text is wrapped to, in drawing units.
const PASTE_WIDTH: (f64, f64) = (200.0, 600.0);

/// The shapes read from the files, what to say about it, and the pictures that came in as they
/// are, for the drawing's JXL mode to convert once they are on it.
type Read = (Vec<Element>, String, Vec<Arc<Picture>>);

pub(crate) struct Arriving {
    /// The drawing that was shown when they were asked for.
    into: u64,
    from: Receiver<Read>,
}

/// The view a picture is placed in: its middle, what it shows, and the zoom.
#[derive(Clone, Copy)]
struct Place {
    middle: Point,
    area: Size,
    zoom: f64,
}

/// A picture element at its actual size: a pixel of it to a screen point at the zoom in use, as
/// `Shift+O` sets it.
fn framed(picture: Picture, place: Place, nth: usize) -> Element {
    let size = Size::new(picture.width.into(), picture.height.into()) / place.zoom;
    let shift = Vec2::new(STEP, STEP) * (nth as f64 / place.zoom);
    let from = place.middle - size.to_vec2() / 2.0 + shift;
    Element {
        id: 0,
        shape: Shape::Image,
        from,
        to: from + size.to_vec2(),
        mid: Vec::new(),
        angle: 0.0,
        style: Style::default(),
        seed: 0,
        text: String::new(),
        bind: [None; 2],
        pins: Vec::new(),
        picture: Some(Arc::new(picture)),
        mirror: [false; 2],
        link: String::new(),
        groups: Vec::new(),
        locked: false,
        note: None,
        crop: None,
        frame: None,
        outline: None,
        wrap: None,
        force: Vec::new(),
    }
}

fn read_picture(path: &Path) -> Result<Picture, String> {
    let mut file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    // the start tells whether it is a picture, before a large file is read for nothing
    let mut bytes = Vec::new();
    (&mut file).take(64).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    if !picture::known(&bytes) && !picture::svg::may_be(&bytes) {
        return Err("not a PNG, JPG, WebP, GIF, AVIF, JXL or SVG picture".into());
    }
    let most = picture::MOST_BYTES as u64;
    // before the file is consumed; a date that cannot be read is left out
    let dates = file.metadata().ok();
    file.take(most).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    let from = origin::Origin {
        name: path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned()),
        modified: dates.as_ref().map_or(0, |d| origin::millis(d.modified())),
        created: dates.as_ref().map_or(0, |d| origin::millis(d.created())),
    };
    Picture::new(bytes).map(|picture| picture.from_file(from))
}

fn read_drawing(path: &Path) -> Result<String, String> {
    let size = std::fs::metadata(path).map_err(|e| e.to_string())?.len();
    if size > LARGEST_DRAWING {
        return Err("the file is too large".into());
    }
    std::fs::read_to_string(path).map_err(|e| e.to_string())
}

/// Our drawing files, and Excalidraw's.
fn is_drawing(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("rsdraw") || e.eq_ignore_ascii_case("excalidraw"))
}

/// An Excalidraw library: its items go to our library, not onto the drawing.
fn is_library(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("excalidrawlib"))
}

/// The shapes of a drawing of either kind. An Excalidraw one lands with its middle in the
/// middle of the view, as its own places mean nothing here; `more` gets what it lost.
fn shapes_of(text: &str, place: Place, more: &mut Vec<String>) -> Result<Vec<Element>, String> {
    if !excalidraw::is_scene(text) {
        let (shapes, lost) = format::read_lossy(text)?;
        if lost > 0 {
            if shapes.is_empty() {
                return Err("its pictures are damaged".into());
            }
            more.push(format!("{lost} left out (picture damaged)"));
        }
        return Ok(shapes);
    }
    let mut scene = excalidraw::read(text)?;
    let all: Option<Rect> = scene.elements.iter().map(Element::extent).reduce(|a, b| a.union(b));
    let Some(all) = all else { return Err("nothing in it can be added".into()) };
    let shift = place.middle - all.center();
    scene.elements.iter_mut().for_each(|e| e.map_points(|p| p + shift));
    if scene.left_out > 0 {
        more.push(format!("{} left out (not supported)", scene.left_out));
    }
    Ok(scene.elements)
}

/// The shapes moved so that their middle is at the middle of `place`.
fn centred(mut shapes: Vec<Element>, place: Place) -> Vec<Element> {
    if let Some(all) = shapes.iter().map(Element::extent).reduce(|a, b| a.union(b)) {
        let shift = place.middle - all.center();
        shapes.iter_mut().for_each(|e| e.map_points(|p| p + shift));
    }
    shapes
}

/// One thing to read: a file, the bytes and name of one that exists only in a drag, or the
/// bytes of a picture that is no file.
enum Source {
    Path(PathBuf),
    Bytes(String, Vec<u8>),
    Raw(Vec<u8>),
}

fn read(sources: Vec<Source>, place: Place) -> Read {
    let mut elements = Vec::new();
    let mut failed = Vec::new();
    let mut more = Vec::new();
    let mut pictures = Vec::new();
    let mut next = 1;
    for source in sources {
        let (name, drawing, picture) = match source {
            Source::Path(path) => {
                let name = path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned();
                if is_drawing(&path) {
                    (name, Some(read_drawing(&path).and_then(|text| shapes_of(&text, place, &mut more))), None)
                } else {
                    (name, None, Some(read_picture(&path)))
                }
            }
            Source::Bytes(name, bytes) if bytes.is_empty() => (name, None, Some(Err("not read (unreadable, or past the limit)".to_string()))),
            Source::Bytes(name, bytes) => {
                if is_drawing(Path::new(&name)) {
                    let text = std::str::from_utf8(&bytes).map_err(|e| e.to_string());
                    (name, Some(text.and_then(|text| shapes_of(text, place, &mut more))), None)
                } else {
                    let from = origin::Origin { name: name.clone(), modified: 0, created: 0 };
                    (name, None, Some(Picture::new(bytes).map(|picture| picture.from_file(from))))
                }
            }
            Source::Raw(bytes) => ("picture".into(), None, Some(Picture::new(bytes))),
        };
        // an exported picture that carries its shapes comes in as them, where it was put
        let scene = match &picture {
            Some(Ok(picture)) => crate::embed::find(&picture.bytes),
            _ => None,
        };
        let shapes = scene.and_then(|scene| {
            let mut lost = Vec::new();
            // an Excalidraw scene is placed by `shapes_of`; ours is moved here
            let read = if excalidraw::is_scene(&scene) { shapes_of(&scene, place, &mut lost) } else { format::read(&scene).map(|shapes| centred(shapes, place)) };
            match read {
                Ok(shapes) if !shapes.is_empty() => {
                    more.append(&mut lost);
                    Some(shapes)
                }
                // the picture itself is fine: it comes in as one, and why is said
                Ok(_) => {
                    more.push(format!("{name}: added as a picture, its drawing is empty"));
                    None
                }
                Err(e) => {
                    more.push(format!("{name}: added as a picture, its drawing was not read: {e}"));
                    None
                }
            }
        });
        let (drawing, picture) = match shapes {
            Some(shapes) => (Some(Ok(shapes)), None),
            None => (drawing, picture),
        };
        let read = match (drawing, picture) {
            (Some(shapes), _) => shapes.map(|mut shapes| {
                links::drop_dangling(&mut shapes);
                // ids of different files may clash
                links::renumber(&mut shapes, &mut next);
                elements.extend(shapes);
            }),
            (None, Some(picture)) => picture.map(|picture| {
                let mut element = framed(picture, place, pictures.len());
                (element.id, element.seed) = (next, next);
                next += 1;
                pictures.extend(element.picture.clone());
                elements.push(element);
            }),
            (None, None) => Ok(()),
        };
        if let Err(e) = read {
            failed.push(format!("{name}: {e}"));
        }
    }
    let mut note = match failed.as_slice() {
        [] => match elements.len() {
            1 => "Added 1 item".into(),
            n => format!("Added {n} items"),
        },
        [one] => format!("Not added: {one}"),
        [first, rest @ ..] => format!("Not added: {first} (and {} more)", rest.len()),
    };
    for lost in more {
        note = format!("{note}; {lost}");
    }
    (elements, note, pictures)
}

/// The picture on the clipboard as the program that copied it wrote it (browsers put a `PNG`
/// there), so that it is kept without encoding it again.
fn clipboard_png() -> Option<Vec<u8>> {
    let format = clipboard_win::register_format("PNG")?;
    let bytes: Vec<u8> = clipboard_win::get_clipboard(clipboard_win::formats::RawData(format.get())).ok()?;
    picture::known(&bytes).then_some(bytes)
}

/// The clipboard's pixels with their colours not multiplied by the alpha, which `egui` does and
/// which loses precision where the picture is see-through. `None` if they are not those of `image`.
fn clipboard_pixels(image: &egui::ColorImage) -> Option<Vec<u8>> {
    let read = arboard::Clipboard::new().ok()?.get_image().ok()?;
    ([read.width, read.height] == image.resolution()).then(|| read.bytes.into_owned())
}

/// Pixels from the clipboard as a PNG file.
fn encode(image: &egui::ColorImage, straight: Option<Vec<u8>>) -> Result<Vec<u8>, String> {
    let [width, height] = image.resolution().map(|side| u32::try_from(side).unwrap_or(0));
    let rgba = straight.unwrap_or_else(|| image.pixels().iter().flat_map(|p| p.to_srgba_unmultiplied()).collect());
    let rgba = image::RgbaImage::from_raw(width, height, rgba).ok_or("the pasted picture is damaged")?;
    let mut bytes = Cursor::new(Vec::new());
    rgba.write_to(&mut bytes, image::ImageFormat::Png).map_err(|e| e.to_string())?;
    Ok(bytes.into_inner())
}

fn pasted(copied: Option<Vec<u8>>, straight: Option<Vec<u8>>, image: &egui::ColorImage, place: Place) -> Read {
    let bytes = copied.map_or_else(|| encode(image, straight), Ok);
    match bytes.and_then(Picture::new) {
        Ok(picture) => {
            let mut element = framed(picture, place, 0);
            (element.id, element.seed) = (1, 1);
            let pictures = element.picture.iter().cloned().collect();
            (vec![element], "Pasted a picture".into(), pictures)
        }
        Err(e) => (Vec::new(), format!("Not pasted: {e}"), Vec::new()),
    }
}

impl App {
    /// Read dropped or chosen files and add what they hold.
    pub(crate) fn bring_in(&mut self, ctx: &egui::Context, paths: Vec<PathBuf>) {
        let sources = paths.into_iter().map(Source::Path).collect();
        self.take_in(ctx, self.place(), sources);
    }

    /// As `bring_in`, around `at` in drawing units.
    pub(crate) fn bring_in_at(&mut self, ctx: &egui::Context, paths: Vec<PathBuf>, at: Point) {
        let sources = paths.into_iter().map(Source::Path).collect();
        let place = Place { middle: at, ..self.place() };
        self.take_in(ctx, place, sources);
    }

    /// Once a frame: put in what was dropped on the window, where it was dropped.
    pub(crate) fn take_drops(&mut self, ctx: &egui::Context, canvas: egui::Pos2) {
        while !self.busy() {
            let Some(Landed { what, at }) = self.drops.as_ref().and_then(|drops| drops.try_recv().ok()) else { return };
            if self.mode == Mode::View {
                self.files.note = "View mode: nothing was added".into();
                continue;
            }
            // window pixels to canvas points to drawing units
            let ppp = f64::from(ctx.pixels_per_point());
            let at = Point::new(f64::from(at[0]) / ppp - f64::from(canvas.x), f64::from(at[1]) / ppp - f64::from(canvas.y));
            let place = Place { middle: self.view.affine().inverse() * at, ..self.place() };
            let sources = match what {
                Dropped::Files(paths) => paths.into_iter().map(Source::Path).collect(),
                Dropped::Virtual(files) if files.is_empty() => {
                    self.files.note = "The dragged file could not be read".into();
                    continue;
                }
                Dropped::Virtual(files) => files.into_iter().map(|(name, bytes)| Source::Bytes(name, bytes)).collect(),
                Dropped::Picture(bytes) => vec![Source::Raw(bytes)],
                // a web address stays text: the app never downloads
                Dropped::Text(text) => {
                    self.text_at(ctx, &text, place);
                    continue;
                }
            };
            self.take_in(ctx, place, sources);
        }
    }

    /// Libraries are added to the library here and now; the rest is read on its own thread.
    fn take_in(&mut self, ctx: &egui::Context, place: Place, sources: Vec<Source>) {
        let mut said = Vec::new();
        let mut rest = Vec::new();
        for source in sources {
            match source {
                Source::Path(path) if is_library(&path) => said.push(self.add_library_file(|| library::read_file(&path))),
                Source::Bytes(name, bytes) if is_library(Path::new(&name)) => said.push(self.add_library_file(|| library::text_of(&bytes))),
                other => rest.push(other),
            }
        }
        let said = said.join("; ");
        if rest.is_empty() {
            if !said.is_empty() {
                self.files.note = said;
            }
            return;
        }
        // what the libraries gave is said again with the rest, so that it is not lost
        self.arrive(ctx, place, move |place| {
            let (elements, note, pictures) = read(rest, place);
            (elements, if said.is_empty() { note } else { format!("{said}; {note}") }, pictures)
        });
    }

    /// Add the picture that Ctrl+V found on the clipboard.
    pub(crate) fn paste_picture(&mut self, ctx: &egui::Context, image: Arc<egui::ColorImage>) {
        // read now: the clipboard may change while the thread starts
        let copied = clipboard_png();
        let straight = copied.is_none().then(|| clipboard_pixels(&image)).flatten();
        self.arrive(ctx, self.place(), move |place| pasted(copied, straight, &image, place));
    }

    /// Add pasted plain text as a text element in the middle of the view, wrapped to fit it.
    /// SVG code comes in as the picture it draws, Excalidraw's copied shapes as shapes.
    pub(crate) fn paste_text(&mut self, ctx: &egui::Context, pasted: &str) {
        self.text_at(ctx, pasted, self.place());
    }

    fn text_at(&mut self, ctx: &egui::Context, pasted: &str, place: Place) {
        if self.busy() {
            return;
        }
        // code that stands for something: a picture, or shapes copied in Excalidraw
        let code = if excalidraw::is_scene(pasted) {
            Some("pasted.excalidraw")
        } else {
            picture::svg::is_svg(pasted.as_bytes()).then_some("pasted.svg")
        };
        if let Some(name) = code {
            let source = Source::Bytes(name.into(), pasted.as_bytes().to_vec());
            self.arrive(ctx, place, move |place| read(vec![source], place));
            return;
        }
        let clean: String = pasted.replace('\t', "    ").chars().filter(|&c| c == '\n' || !c.is_control()).collect();
        let clean = clean.trim_end();
        if clean.trim().is_empty() {
            return;
        }
        let taken: String = clean.chars().take(MOST_PASTED).collect();
        let cut = taken.len() < clean.len();
        let width = (place.area.width * ROOM).clamp(PASTE_WIDTH.0, PASTE_WIDTH.1);
        let mut element = Element {
            id: 0,
            shape: Shape::Text,
            from: place.middle,
            to: place.middle,
            mid: Vec::new(),
            angle: 0.0,
            style: self.style,
            seed: self.next_seed,
            text: text::wrap(&taken, self.style.face, self.style.size, width),
            bind: [None; 2],
            pins: Vec::new(),
            picture: None,
            mirror: [false; 2],
            link: String::new(),
            groups: Vec::new(),
            locked: false,
            note: None,
            crop: None,
            frame: None,
            outline: None,
            wrap: None,
            force: Vec::new(),
        };
        element.fit();
        let half = (element.to - element.from) / 2.0;
        (element.from, element.to) = (element.from - half, element.to - half);
        self.add(vec![element]);
        if cut {
            self.files.note = format!("Pasted the first {MOST_PASTED} characters");
        }
    }

    fn place(&self) -> Place {
        let centre = Point::new(self.canvas_size.width / 2.0, self.canvas_size.height / 2.0);
        Place { middle: self.view.affine().inverse() * centre, area: self.canvas_size / self.view.zoom, zoom: self.view.zoom }
    }

    /// Run `work` on its own thread and add what it gives to the drawing shown now.
    fn arrive(&mut self, ctx: &egui::Context, place: Place, work: impl FnOnce(Place) -> Read + Send + 'static) {
        let (sent, from) = mpsc::channel();
        let ctx = ctx.clone();
        let work = move || {
            // nobody is listening if the app has closed
            let _ = sent.send(work(place));
            ctx.request_repaint();
        };
        match std::thread::Builder::new().name(picture::THREAD.into()).spawn(work) {
            Ok(_) => {
                self.files.arriving.push(Arriving { into: self.book.current, from });
                self.files.note = "Reading\u{2026}".into();
            }
            Err(e) => self.files.note = format!("Cannot read the files: {e}"),
        }
    }

    /// Once a frame: add what has been read, between gestures and only to the drawing it was
    /// meant for. It waits while text is typed, another drawing is shown or in View mode, and
    /// goes if that one was deleted.
    pub(crate) fn take_arrivals(&mut self) {
        if self.files.arriving.is_empty() || self.busy() || self.typing.is_some() || self.mode == Mode::View {
            return;
        }
        let mut n = 0;
        while n < self.files.arriving.len() {
            let into = self.files.arriving[n].into;
            if self.book.sheet(into).is_none() {
                self.files.arriving.remove(n);
            } else if into != self.book.current {
                n += 1;
            } else {
                match self.files.arriving[n].from.try_recv() {
                    Ok((elements, note, pictures)) => {
                        self.files.arriving.remove(n);
                        self.files.note = note;
                        if !elements.is_empty() {
                            self.add(elements);
                            let mode = self.book.sheet(into).map_or(Jxl::Original, |s| s.jxl);
                            self.chrome.to_jxl.later(into, mode, pictures);
                        }
                    }
                    Err(TryRecvError::Empty) => n += 1,
                    // the reading thread panicked
                    Err(TryRecvError::Disconnected) => {
                        self.files.arriving.remove(n);
                        self.files.note = "A file could not be read".into();
                    }
                }
            }
        }
    }
}
