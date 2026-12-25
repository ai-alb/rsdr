//! Cropping a picture, after Excalidraw's: double-click it, then drag the edges or corners. The
//! picture's pixels are never touched: an element only says which part of them it shows.

use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;

use eframe::egui;
use vello_common::kurbo::{Point, Rect};

use crate::app::App;
use crate::doc::Element;
use crate::history::Snapshot;
use crate::links;
use crate::mode::Mode;
use crate::picture::{size_text, Picture};
use crate::pointing::Press;
use crate::tools::Tool;

/// The part of a picture that shows: left, top, right, bottom, each as a share of its width or
/// height, before any mirroring.
pub type Window = [f64; 4];
const WHOLE: Window = [0.0, 0.0, 1.0, 1.0];
/// The least share of a picture's width or height that stays.
const LEAST: f64 = 0.02;
/// How near to an edge a press takes hold of it, in screen points.
const REACH: f64 = 10.0;

/// An edge or corner being dragged, or with none of them, the whole kept part.
pub(crate) struct Grab {
    /// Left, top, right, bottom.
    edges: [bool; 4],
    /// Where the drag began.
    from: Point,
    original: Element,
    before: Snapshot,
}

/// Pictures being cut on a thread of their own.
pub(crate) struct Cutting {
    drawing: u64,
    from: Receiver<Vec<Cut>>,
    /// Waits here while the mouse or the keyboard is in the middle of a change.
    done: Option<Vec<Cut>>,
}

/// One shape to cut, as it was when asked for.
struct Part {
    id: u64,
    old: Arc<Picture>,
    window: Window,
}

struct Cut {
    part: Part,
    new: Result<Arc<Picture>, String>,
    /// An animation too large to cut as one: `new` is its first frame.
    stilled: bool,
}

pub fn window(e: &Element) -> Window {
    e.crop.unwrap_or(WHOLE)
}

/// The window as it lies on the canvas. Mirroring swaps the sides; twice gives it back.
fn mirrored([l, t, r, b]: Window, [x, y]: [bool; 2]) -> Window {
    let (l, r) = if x { (1.0 - r, 1.0 - l) } else { (l, r) };
    let (t, b) = if y { (1.0 - b, 1.0 - t) } else { (t, b) };
    [l, t, r, b]
}

/// Where the whole picture lies, in the element's upright form.
fn full(e: &Element) -> Rect {
    let (r, [l, t, right, b]) = (e.rect(), mirrored(window(e), e.mirror));
    let (w, h) = (r.width() / (right - l), r.height() / (b - t));
    Rect::from_origin_size((r.x0 - l * w, r.y0 - t * h), (w, h))
}

/// `e` moved to show `upright`, a box in the upright form of `old`, where it lies on screen.
fn place(e: &mut Element, old: &Element, upright: Rect) {
    let new = Rect::from_center_size(old.turn() * upright.center(), upright.size());
    (e.from, e.to) = (new.origin(), Point::new(new.x1, new.y1));
}

/// The whole picture, faint, shown under the part that stays while it is cropped.
pub(crate) fn ghost(e: &Element) -> Element {
    let mut all = e.clone();
    all.id = u64::MAX;
    all.crop = None;
    all.style.opacity = (e.style.opacity / 3).max(1);
    place(&mut all, e, full(e));
    all
}

/// Which edges a press at `q`, in the upright form, takes hold of.
fn edges_at(r: Rect, q: Point, reach: f64) -> [bool; 4] {
    let near = |v: f64, edge: f64| (v - edge).abs() <= reach;
    let (left, top) = (near(q.x, r.x0), near(q.y, r.y0));
    [left, top, !left && near(q.x, r.x1), !top && near(q.y, r.y1)]
}

/// The element with the edges held dragged to `at`; with no edge held, the kept part moved
/// over the picture by as much as `at` is from `from`.
fn dragged(e: &Element, edges: [bool; 4], from: Point, at: Point) -> Element {
    let whole = full(e);
    let q = e.turn().inverse() * at;
    let (x, y) = ((q.x - whole.x0) / whole.width(), (q.y - whole.y0) / whole.height());
    let mut s = mirrored(window(e), e.mirror);
    if !edges.contains(&true) {
        let by = q - e.turn().inverse() * from;
        // no further than the picture goes
        let dx = (by.x / whole.width()).max(-s[0]).min(1.0 - s[2]);
        let dy = (by.y / whole.height()).max(-s[1]).min(1.0 - s[3]);
        s = [s[0] + dx, s[1] + dy, s[2] + dx, s[3] + dy];
    }
    if edges[0] {
        s[0] = x.min(s[2] - LEAST).max(0.0);
    }
    if edges[1] {
        s[1] = y.min(s[3] - LEAST).max(0.0);
    }
    if edges[2] {
        s[2] = x.max(s[0] + LEAST).min(1.0);
    }
    if edges[3] {
        s[3] = y.max(s[1] + LEAST).min(1.0);
    }
    let mut new = e.clone();
    let kept = mirrored(s, e.mirror);
    new.crop = (kept != WHOLE).then_some(kept);
    let upright = Rect::new(whole.x0 + s[0] * whole.width(), whole.y0 + s[1] * whole.height(), whole.x0 + s[2] * whole.width(), whole.y0 + s[3] * whole.height());
    place(&mut new, e, upright);
    new
}

impl App {
    /// Crop the picture `id`.
    pub(crate) fn start_crop(&mut self, id: u64) {
        self.selection.clear();
        self.selection.only(id);
        self.tool = Tool::Crop(id);
        self.revision += 1;
    }

    /// Once a frame: the left button while a picture is cropped.
    pub(crate) fn crop_gesture(&mut self, press: &Press, to_drawing: impl Fn(egui::Pos2) -> Point) {
        let Tool::Crop(id) = self.tool else { return };
        let Some(i) = self.drawing.elements.iter().position(|e| e.id == id && e.picture.is_some() && !e.locked) else {
            // deleted, undone away or another drawing
            self.end_crop();
            self.tool = Tool::Select;
            self.revision += 1;
            return;
        };
        if press.pressed && !press.space && self.crop_grab.is_none() {
            if let Some(p) = press.pressed_at.or(press.at) {
                let e = &self.drawing.elements[i];
                let q = e.turn().inverse() * to_drawing(p);
                let (r, reach) = (e.rect(), REACH / self.view.zoom);
                if !r.inflate(reach, reach).contains(q) {
                    self.tool = Tool::Select;
                    self.revision += 1;
                    return;
                }
                // away from the edges the whole kept part is taken hold of
                let edges = edges_at(r, q, reach);
                self.crop_grab = Some(Grab { edges, from: to_drawing(p), original: Element::clone(e), before: self.drawing.elements.clone() });
            }
        }
        let Some(grab) = &self.crop_grab else { return };
        if let Some(p) = press.at {
            let new = dragged(&grab.original, grab.edges, grab.from, to_drawing(p));
            if new != *self.drawing.elements[i] {
                let elements = Arc::make_mut(&mut self.drawing.elements);
                elements[i] = Arc::new(new);
                links::update(elements);
                self.revision += 1;
            }
        }
        if !press.down {
            self.end_crop();
        }
    }

    /// The pointer's look over `at` while the picture `id` is cropped.
    pub(crate) fn crop_cursor(&self, id: u64, at: Point) -> egui::CursorIcon {
        let Some(e) = self.drawing.elements.iter().find(|e| e.id == id) else { return egui::CursorIcon::Default };
        let (r, reach) = (e.rect(), REACH / self.view.zoom);
        let q = e.turn().inverse() * at;
        if !r.inflate(reach, reach).contains(q) {
            return egui::CursorIcon::Default;
        }
        match edges_at(r, q, reach) {
            [true, true, _, _] | [_, _, true, true] => egui::CursorIcon::ResizeNwSe,
            [true, _, _, true] | [_, true, true, _] => egui::CursorIcon::ResizeNeSw,
            [true, ..] | [_, _, true, _] => egui::CursorIcon::ResizeHorizontal,
            [_, true, ..] | [.., true] => egui::CursorIcon::ResizeVertical,
            _ => egui::CursorIcon::Move,
        }
    }

    /// The drag is over: one undo step.
    pub(crate) fn end_crop(&mut self) {
        if let Some(grab) = self.crop_grab.take() {
            if *grab.before != *self.drawing.elements {
                self.history.record(grab.before, &self.drawing.elements);
                self.revision += 1;
            }
        }
    }
}

impl App {
    /// Whether a selected picture has a part hidden that can be cut away. A vector picture
    /// has no pixels to cut.
    pub(crate) fn can_apply_crop(&self) -> bool {
        self.selection.elements(&self.drawing).any(|e| !e.locked && e.crop.is_some() && e.picture.as_ref().is_some_and(|p| p.kind() != "SVG"))
    }

    /// Whether a selected picture is cropped, so the whole of it can be brought back.
    pub(crate) fn can_reset_crop(&self) -> bool {
        self.selection.elements(&self.drawing).any(|e| !e.locked && e.crop.is_some())
    }

    /// Show the whole of the selected pictures again, each part where it was. One undo step.
    pub(crate) fn reset_crop(&mut self) {
        self.finish_gesture();
        if self.busy() {
            return;
        }
        let chosen: Vec<u64> = self.selection.elements(&self.drawing).filter(|e| !e.locked && e.crop.is_some()).map(|e| e.id).collect();
        self.tool = Tool::Select;
        self.revision += 1;
        let before = self.drawing.elements.clone();
        let elements = Arc::make_mut(&mut self.drawing.elements);
        for slot in elements.iter_mut().filter(|e| chosen.contains(&e.id)) {
            let mut whole = Element::clone(slot);
            whole.crop = None;
            place(&mut whole, slot, full(slot));
            *slot = Arc::new(whole);
        }
        links::update(elements);
        if *before != *self.drawing.elements {
            self.history.record(before, &self.drawing.elements);
            self.revision += 1;
        }
    }

    /// Cut the hidden parts of the selected pictures away for good. Decoding and packing take
    /// long for a large picture, so it runs beside the window; `cut_done` takes it in.
    pub(crate) fn apply_crop(&mut self, ctx: &egui::Context) {
        self.finish_gesture();
        if self.busy() {
            return;
        }
        if self.chrome.cropping.is_some() {
            self.files.note = "Still cutting the pictures before".into();
            return;
        }
        let parts: Vec<Part> = self
            .selection
            .elements(&self.drawing)
            .filter(|e| !e.locked)
            .filter_map(|e| Some(Part { id: e.id, old: e.picture.clone()?, window: e.crop? }))
            .filter(|part| part.old.kind() != "SVG")
            .collect();
        if parts.is_empty() {
            return;
        }
        // an animated PNG does not play here, and is cut to its first frame
        let moving = parts.iter().any(|part| part.old.moves() && !part.old.stays_moving());
        if moving && !crate::files::yes("An animated picture keeps only its first frame when the hidden parts are deleted. Delete them?".into()) {
            return;
        }
        self.tool = Tool::Select;
        self.revision += 1;
        let (sent, from) = mpsc::channel();
        let ctx = ctx.clone();
        let work = move || {
            let cuts: Vec<Cut> = parts
                .into_iter()
                .map(|part| {
                    // a panic in a decoder leaves that picture as it was
                    let run = std::panic::AssertUnwindSafe(|| part.old.cut_moving(part.window).and_then(|(bytes, stilled)| Ok((Picture::new(bytes)?, stilled))));
                    let made = crate::picture::caught(run).unwrap_or_else(|_| Err("the picture could not be read".into()));
                    let stilled = made.as_ref().is_ok_and(|(_, stilled)| *stilled);
                    Cut { part, new: made.map(|(new, _)| Arc::new(new)), stilled }
                })
                .collect();
            // the app may be closing
            let _ = sent.send(cuts);
            ctx.request_repaint();
        };
        match std::thread::Builder::new().name(crate::picture::THREAD.into()).spawn(work) {
            Ok(_) => {
                self.files.note = "Deleting the hidden parts\u{2026}".into();
                self.chrome.cropping = Some(Cutting { drawing: self.book.current, from, done: None });
            }
            Err(e) => self.files.note = format!("Crop not applied: {e}"),
        }
    }

    /// Once a frame: put finished cuts into the drawing, as one undo step.
    pub(crate) fn cut_done(&mut self) {
        let Some(mut running) = self.chrome.cropping.take() else { return };
        if running.done.is_none() {
            match running.from.try_recv() {
                Ok(cuts) => running.done = Some(cuts),
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.files.note = "Crop not applied: the work stopped".into();
                    return;
                }
            }
        }
        if running.done.is_none() || self.busy() || self.typing.is_some() || self.mode == Mode::View {
            self.chrome.cropping = Some(running);
            return;
        }
        let Some(cuts) = running.done else { return };
        if running.drawing != self.book.current {
            self.files.note = "Crop not applied: another drawing was opened meanwhile".into();
            return;
        }
        let stills = cuts.iter().filter(|c| c.stilled).count();
        if stills > 0 && !crate::files::yes(format!("Animations too large to stay animated: {stills}. Only the first frame of each would be kept. Delete the hidden parts?").into()) {
            self.files.note = "Crop not applied".into();
            return;
        }
        let (mut was, mut now, mut cut, mut kept, mut failed) = (0, 0, 0, 0, None);
        self.edit(|_, drawing| {
            let mut changed = false;
            let elements = Arc::make_mut(&mut drawing.elements);
            for Cut { part, new, .. } in cuts {
                // the shape may have been removed, locked or cropped again since
                let same = |e: &&mut Arc<Element>| e.id == part.id && !e.locked && e.crop == Some(part.window) && e.picture.as_ref().is_some_and(|p| p.id == part.old.id);
                let Some(slot) = elements.iter_mut().find(same) else {
                    failed = Some("the picture changed meanwhile".to_owned());
                    kept += 1;
                    continue;
                };
                match new {
                    Ok(new) => {
                        was += part.old.bytes.len();
                        now += new.bytes.len();
                        let mut element = Element::clone(slot);
                        (element.picture, element.crop) = (Some(new), None);
                        *slot = Arc::new(element);
                        changed = true;
                        cut += 1;
                    }
                    Err(e) => {
                        failed = Some(e);
                        kept += 1;
                    }
                }
            }
            changed
        });
        self.files.note = match failed {
            Some(e) if cut == 0 => format!("Crop not applied: {e}"),
            Some(e) => format!("Hidden parts cut away from {cut} of {} pictures; not the rest: {e}", cut + kept),
            None => format!("Hidden parts cut away: {} is now {}", size_text(was), size_text(now)),
        };
    }
}
