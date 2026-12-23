//! What comes in from files: pictures and drawings. They are read on another thread and put on
//! the drawing they were meant for.

use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::Arc;

use eframe::egui;
use vello_common::kurbo::{Point, Size, Vec2};

use crate::app::App;
use crate::doc::{Element, Shape, Style};
use crate::format;
use crate::links;
use crate::picture::{self, Picture};

/// File name endings offered in the picture dialog.
pub const PICTURES: [&str; 5] = ["png", "jpg", "jpeg", "webp", "gif"];
/// A larger drawing file is not one of ours.
const LARGEST_DRAWING: u64 = 1024 * 1024 * 1024;
/// Room a picture leaves around it when it is made to fit the window.
const ROOM: f64 = 0.8;
/// Each further picture of one drop lands this far down and right, in screen points.
const STEP: f64 = 24.0;

/// The shapes read from the files, and what to say about it.
type Read = (Vec<Element>, String);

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

/// A picture element of its own size, or smaller so that it fits the view.
fn framed(picture: Picture, place: Place, nth: usize) -> Element {
    let size = Size::new(picture.width.into(), picture.height.into());
    let fit = (ROOM * place.area.width / size.width).min(ROOM * place.area.height / size.height).min(1.0);
    let size = size * fit;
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
    }
}

fn read_picture(path: &Path) -> Result<Picture, String> {
    let mut file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    // the start tells whether it is a picture, before a large file is read for nothing
    let mut bytes = Vec::new();
    (&mut file).take(64).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    if !picture::known(&bytes) {
        return Err("not a PNG, JPG, WebP or GIF picture".into());
    }
    let most = picture::MOST_BYTES as u64;
    file.take(most).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    Picture::new(bytes)
}

fn read_drawing(path: &Path) -> Result<Vec<Element>, String> {
    let size = std::fs::metadata(path).map_err(|e| e.to_string())?.len();
    if size > LARGEST_DRAWING {
        return Err("the file is too large".into());
    }
    format::read(&std::fs::read_to_string(path).map_err(|e| e.to_string())?)
}

fn is_drawing(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("rsdraw"))
}

fn read(paths: &[PathBuf], place: Place) -> Read {
    let mut elements = Vec::new();
    let mut failed = Vec::new();
    let mut pictures = 0;
    let mut next = 1;
    for path in paths {
        let name = path.file_name().unwrap_or(path.as_os_str()).to_string_lossy();
        let read = if is_drawing(path) {
            read_drawing(path).map(|mut shapes| {
                // ids of different files may clash
                links::renumber(&mut shapes, &mut next);
                elements.extend(shapes);
            })
        } else {
            read_picture(path).map(|picture| {
                let mut element = framed(picture, place, pictures);
                (element.id, element.seed) = (next, next);
                next += 1;
                elements.push(element);
                pictures += 1;
            })
        };
        if let Err(e) = read {
            failed.push(format!("{name}: {e}"));
        }
    }
    let note = match failed.as_slice() {
        [] => match elements.len() {
            1 => "Added 1 item".into(),
            n => format!("Added {n} items"),
        },
        [one] => format!("Not added: {one}"),
        [first, rest @ ..] => format!("Not added: {first} (and {} more)", rest.len()),
    };
    (elements, note)
}

impl App {
    /// Read dropped or chosen files and add what they hold.
    pub(crate) fn bring_in(&mut self, ctx: &egui::Context, paths: Vec<PathBuf>) {
        let centre = Point::new(self.canvas_size.width / 2.0, self.canvas_size.height / 2.0);
        let place = Place { middle: self.view.affine().inverse() * centre, area: self.canvas_size / self.view.zoom, zoom: self.view.zoom };
        let (sent, from) = mpsc::channel();
        let ctx = ctx.clone();
        let work = move || {
            // nobody is listening if the app has closed
            let _ = sent.send(read(&paths, place));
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
    /// meant for. It waits while another drawing is shown, and goes if that one was deleted.
    pub(crate) fn take_arrivals(&mut self) {
        if self.files.arriving.is_empty() || self.busy() {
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
                    Ok((elements, note)) => {
                        self.files.arriving.remove(n);
                        self.files.note = note;
                        if !elements.is_empty() {
                            self.add(elements);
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
