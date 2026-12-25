//! Typing text on the canvas: an `egui` text box lies where the text is. The drawing follows
//! every keystroke, so autosave and closing the app lose nothing; one visit is one undo step.

use std::sync::Arc;

use eframe::egui;
use vello_common::kurbo::{Point, Vec2};

use crate::doc::TextAlign;
use crate::app::App;
use crate::doc::{Document, Element, Face, Shape};
use crate::format::MOST_TEXT;
use crate::geom;
use crate::history::Snapshot;
use crate::label;
use crate::links;
use crate::pointing::Press;
use crate::text;
use crate::theme;
use crate::tools::Tool;

/// The box types at the size the text has on screen, between these: tiny letters could not be
/// read, and huge ones do not fit into the interface's picture of its letters.
const SIZES: (f32, f32) = (8.0, 200.0);

/// A drag with the Text tool narrower than this many screen points was meant as a click.
const LEAST_WIDTH: f64 = 16.0;

/// The text being typed.
pub(crate) struct Typing {
    id: u64,
    /// The drawing before, for undo.
    before: Snapshot,
    /// Drawn in its place, so the letters do not show twice.
    blank: Arc<Element>,
    /// Where the box was last drawn, on screen.
    area: egui::Rect,
    started: bool,
}

const FACES: [(Face, &str); 4] = [(Face::Hand, "text-hand"), (Face::Sans, "text-sans"), (Face::Serif, "text-serif"), (Face::Code, "text-code")];

fn family(face: Face) -> egui::FontFamily {
    let name = FACES.iter().find(|(f, _)| *f == face).map_or("text-hand", |(_, name)| name);
    egui::FontFamily::Name(name.into())
}

/// The interface's font for a box typed in `face`. A font picked by name is handed over when
/// first typed in; `egui` has it from the next frame, and panics if asked for it before.
fn ready_family(ctx: &egui::Context, face: Face) -> egui::FontFamily {
    let Face::Named(key) = face else { return family(face) };
    let wanted = egui::FontFamily::Name(key.into());
    if ctx.fonts(|f| f.definitions().families.contains_key(&wanted)) {
        return wanted;
    }
    add_fonts(ctx, Some(key));
    ctx.request_repaint();
    family(Face::Sans)
}

/// Give the interface the same fonts the drawing uses, for the text box. `picked`: the key of
/// the one font picked by name that is needed too.
pub(crate) fn add_fonts(ctx: &egui::Context, picked: Option<&'static str>) {
    let mut fonts = egui::FontDefinitions::default();
    let usual = fonts.families.get(&egui::FontFamily::Proportional).cloned().unwrap_or_default();
    let picked = picked.map(|key| (Face::Named(key), egui::FontFamily::Name(key.into()), key));
    for (face, wanted, name) in FACES.map(|(face, name)| (face, family(face), name)).into_iter().chain(picked) {
        let mut list = usual.clone();
        // a font `egui` cannot read would end the app
        let found = text::font_of(face).filter(|f| skrifa::FontRef::from_index(f.data.as_ref(), f.index).is_ok());
        if let Some(found) = found {
            let mut data = egui::FontData::from_owned(found.data.as_ref().to_vec());
            data.index = found.index;
            fonts.font_data.insert(name.to_owned(), Arc::new(data));
            list.insert(0, name.to_owned());
        }
        fonts.families.insert(wanted, list);
    }
    ctx.set_fonts(fonts);
}

impl App {
    /// Start typing into the text element `id`.
    pub(crate) fn start_typing(&mut self, id: u64, before: Snapshot) {
        let Some(element) = self.drawing.elements.iter().find(|e| e.id == id) else { return };
        let mut blank = (**element).clone();
        blank.text = String::new();
        self.typing = Some(Typing { id, before, blank: Arc::new(blank), area: egui::Rect::NOTHING, started: false });
        self.selection.clear();
        self.revision += 1;
    }

    /// A click with the text tool, or a double click with Select: edit the text under `at`, or
    /// start a new one there. A double click in a box shape or on a line edits its label. `false`:
    /// a stroke or picture is there.
    pub(crate) fn type_at(&mut self, at: Point, over_shapes: bool) -> bool {
        if self.busy() || self.typing.is_some() {
            return false;
        }
        let hit = geom::pick(&self.drawing.elements, at, 8.0 / self.view.zoom);
        let under = hit.and_then(|id| self.drawing.elements.iter().find(|e| e.id == id));
        let before = self.drawing.elements.clone();
        // the text tool always makes free text; a double click also reaches inside unfilled shapes
        let boxed = match under {
            // the text tool writes on a note too, so the letters stay on it
            Some(e) if e.shape == Shape::Text || e.note.is_some() => Some(e.id),
            _ if over_shapes => None,
            Some(e) if e.picture.is_some() && !e.locked => {
                let id = e.id;
                self.start_crop(id);
                return true;
            }
            Some(e) if e.shape.is_box() || e.shape.is_line() => Some(e.id),
            Some(_) => return false,
            None => self.drawing.elements.iter().rev().find(|e| !e.locked && !matches!(e.shape, Shape::Frame | Shape::Path) && links::inside(e, at)).map(|e| e.id),
        };
        match boxed {
            Some(id) => self.start_typing(id, before),
            None => self.new_text(at, None, before),
        }
        true
    }

    /// The mouse with the Text tool: a click types at the spot, a drag sideways first sets the
    /// width the lines wrap to. Both act on release, so a press that closed the text box does
    /// not open another at once.
    pub(crate) fn text_gesture(&mut self, press: &Press, clicked: bool, to_drawing: &impl Fn(egui::Pos2) -> Point) {
        if self.tool != Tool::Text {
            return;
        }
        if !press.space && press.pressed && self.text_drag.is_none() && !self.busy() && self.typing.is_none() {
            self.text_drag = press.pressed_at.or(press.at).map(|p| {
                let p = to_drawing(p);
                (p, p)
            });
        }
        if let Some((_, to)) = &mut self.text_drag {
            if let Some(p) = press.at {
                *to = to_drawing(p);
            }
            if press.down {
                return;
            }
        }
        if let Some((from, to)) = self.text_drag.take() {
            let width = (to.x - from.x).abs();
            if width * self.view.zoom >= LEAST_WIDTH {
                if !self.busy() {
                    let before = self.drawing.elements.clone();
                    self.new_text(Point::new(from.x.min(to.x), from.y), Some(width.max(self.style.size)), before);
                }
                return;
            }
        }
        if clicked && !press.space {
            if let Some(p) = press.at {
                self.type_at(to_drawing(p), true);
            }
        }
    }

    /// Put an empty text at `at` and type into it. `wrap`: the width of its lines, if set.
    fn new_text(&mut self, at: Point, wrap: Option<f64>, before: Snapshot) {
        let id = self.next_seed;
        self.next_seed += 1;
        // the pointer is in the middle of the first line
        let from = at - Vec2::new(0.0, self.style.size * 0.625);
        let mut element = Element { id, shape: Shape::Text, from, to: from, mid: Vec::new(), angle: 0.0, style: self.style, seed: id, text: String::new(), bind: [None; 2], pins: Vec::new(), picture: None, mirror: [false; 2], link: String::new(), groups: Vec::new(), locked: false, note: None, crop: None, frame: None, outline: None, wrap, force: Vec::new() };
        element.fit();
        self.drawing.add(element);
        crate::frames::adopt(std::sync::Arc::make_mut(&mut self.drawing.elements).as_mut_slice(), &[id], Some(at));
        self.start_typing(id, before);
    }

    /// `Enter`: type into the one selected text or box shape.
    pub(crate) fn type_in_selected(&mut self) {
        if self.busy() || self.typing.is_some() {
            return;
        }
        let picture = {
            let mut chosen = self.selection.elements(&self.drawing);
            match (chosen.next(), chosen.next()) {
                (Some(e), None) if e.picture.is_some() && !e.locked => Some(e.id),
                _ => None,
            }
        };
        if let Some(id) = picture {
            self.start_crop(id);
            return;
        }
        let found = {
            let mut chosen = self.selection.elements(&self.drawing);
            match (chosen.next(), chosen.next()) {
                (Some(e), None) if e.shape == Shape::Text || e.shape.is_box() => Some(e.id),
                _ => None,
            }
        };
        if let Some(id) = found {
            let before = self.drawing.elements.clone();
            self.start_typing(id, before);
        }
    }

    /// Close the text box. An empty text element is removed; a shape keeps its place.
    pub(crate) fn finish_typing(&mut self) {
        let Some(typing) = self.typing.take() else { return };
        let Some(i) = self.drawing.elements.iter().position(|e| e.id == typing.id) else { return };
        let typed = self.drawing.elements[i].text.trim_end().to_string();
        let elements = Arc::make_mut(&mut self.drawing.elements);
        if typed.is_empty() && elements[i].shape == Shape::Text {
            elements.remove(i);
        } else {
            if typed != elements[i].text {
                let mut element = (*elements[i]).clone();
                element.text = typed;
                element.fit();
                elements[i] = Arc::new(element);
            }
            self.selection.only(typing.id);
        }
        // arrows follow a text whose size changed, and let go of one that is gone
        crate::links::update(elements);
        self.selection.grow(&self.drawing);
        if matches!(self.tool, Tool::Text | Tool::Note) && !self.keep_tool {
            self.tool = Tool::Select;
        }
        if *typing.before != *self.drawing.elements {
            self.history.record(typing.before, &self.drawing.elements);
        }
        self.revision += 1;
    }

    /// Before anything else sees this frame: a press outside the text box closes it, so the
    /// button or shape pressed works on a finished drawing.
    pub(crate) fn typing_pressed_outside(&mut self, ctx: &egui::Context) {
        let Some(typing) = &self.typing else { return };
        let outside = ctx.input(|i| i.pointer.primary_pressed() && i.pointer.interact_pos().is_some_and(|p| !typing.area.contains(p)));
        if outside {
            self.finish_typing();
        }
    }

    /// The drawing as the canvas shows it: without the letters now in the text box.
    pub(crate) fn shown_drawing(&self) -> Document {
        let mut shown = self.drawing.clone();
        if let Some(typing) = &self.typing {
            if let Some(i) = shown.elements.iter().position(|e| e.id == typing.id) {
                Arc::make_mut(&mut shown.elements)[i] = typing.blank.clone();
            }
        }
        // the whole of a picture being cropped, faint, under the part that stays
        if let Tool::Crop(id) = self.tool {
            if let Some(i) = shown.elements.iter().position(|e| e.id == id && e.picture.is_some()) {
                let ghost = Arc::new(crate::crop::ghost(&shown.elements[i]));
                Arc::make_mut(&mut shown.elements).insert(i, ghost);
            }
        }
        // flowchart boxes not yet put in
        if let Some(pending) = &self.grown {
            if shown.elements.iter().any(|e| e.id == pending.source) {
                Arc::make_mut(&mut shown.elements).extend(pending.made.iter().cloned());
            }
        }
        // what the eraser has marked shows faded
        if let Some(eraser) = self.erasing.as_ref().filter(|e| !e.is_empty()) {
            for e in Arc::make_mut(&mut shown.elements) {
                if let Some(faded) = eraser.faded(e.id) {
                    *e = faded.clone();
                }
            }
        }
        shown
    }

    /// The text box, over the canvas whose top left corner is at `origin`.
    pub(crate) fn text_box(&mut self, ctx: &egui::Context, canvas: egui::Rect) {
        let Some(typing) = &self.typing else { return };
        let (id, started) = (typing.id, typing.started);
        let Some(element) = self.drawing.elements.iter().find(|e| e.id == id) else {
            self.typing = None;
            return;
        };
        let element = (**element).clone();
        let zoom = self.view.zoom;
        let rect = element.rect();
        // free text grows from its corner; a label is centred in its shape and wraps to it
        let room = (element.shape.is_box() || element.shape.is_line()).then(|| label::room(&element));
        // a text of fixed width wraps too, but from its own corner
        let wrap = room.or(element.wrap);
        let origin = match room {
            Some(room) => label::corner(&element, text::wrapped_height(&element.text, element.style.face, label::size(&element), room)),
            None => rect.origin(),
        };
        let at = self.view.affine() * origin;
        let size = ((label::size(&element) * zoom) as f32).clamp(SIZES.0, SIZES.1);
        let [r, g, b] = theme::shown(element.ink(), element.ink_role(), self.dark);
        let color = egui::Color32::from_rgb(r, g, b);
        let width = wrap.map_or_else(|| (rect.width() * zoom) as f32 + size, |room| (room * zoom) as f32);
        let across = match element.style.align.on(element.shape) {
            TextAlign::Right => egui::Align::RIGHT,
            TextAlign::Centre => egui::Align::Center,
            _ => egui::Align::LEFT,
        };
        // a text's box has room to spare for the caret: it is shared out as the lines stand
        let spare = if wrap.is_some() { 0.0 } else { size * element.style.align.part(element.shape) as f32 };
        let format = egui::text::TextFormat {
            font_id: egui::FontId::new(size, ready_family(ctx, element.style.face)),
            color,
            line_height: Some(size * 1.25),
            ..Default::default()
        };

        // Ctrl+Enter ends; Enter alone is a new line
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Enter)) {
            self.finish_typing();
            return;
        }
        // the line under its label is whole while typing: the canvas colour covers it
        let cover = (element.shape.is_line() && !element.text.is_empty()).then(|| {
            let hole = label::area(&element);
            let on_screen = |p: Point| {
                let p = self.view.affine() * p;
                canvas.min + egui::vec2(p.x as f32, p.y as f32)
            };
            let [r, g, b] = theme::background(self.dark);
            (egui::Rect::from_two_pos(on_screen(hole.origin()), on_screen(Point::new(hole.x1, hole.y1))), egui::Color32::from_rgb(r, g, b))
        });
        let mut typed = element.text.clone();
        let box_id = egui::Id::unique(("typing", id));
        let shown = egui::Area::new(box_id)
            .order(egui::Order::Middle)
            .fixed_pos(canvas.min + egui::vec2(at.x as f32 - spare, at.y as f32))
            .constrain(false)
            .show(ctx, |ui| {
                ui.set_clip_rect(canvas);
                if let Some((hole, colour)) = cover {
                    ui.painter().rect_filled(hole, 0.0, colour);
                }
                let mut layouter = |ui: &egui::Ui, buffer: &dyn egui::TextBuffer, _wrap: f32| {
                    let mut job = egui::text::LayoutJob::single_section(buffer.as_str().to_owned(), format.clone());
                    job.wrap.max_width = if wrap.is_some() { width } else { f32::INFINITY };
                    job.halign = across;
                    job.keep_trailing_whitespace = true;
                    ui.painter().layout_job(job)
                };
                let edit = egui::TextEdit::multiline(&mut typed)
                    .id(box_id.with("edit"))
                    .frame(egui::Frame::NONE)
                    .margin(egui::Margin::ZERO)
                    .desired_rows(1)
                    .desired_width(width)
                    .align(egui::Align2([across, egui::Align::TOP]))
                    .char_limit(MOST_TEXT / 4)
                    .layouter(&mut layouter);
                edit.show(ui).response.response
            });
        let response = shown.inner;
        if !started {
            response.request_focus();
        }
        if let Some(typing) = &mut self.typing {
            typing.area = shown.response.rect;
            typing.started = true;
        }
        if typed != element.text {
            let mut new = element;
            new.text = typed;
            new.fit();
            // a note grows as it is typed on: the paper shown under the letters grows with it
            if new.note.is_some() {
                if let Some(typing) = &mut self.typing {
                    let mut blank = new.clone();
                    blank.text.clear();
                    typing.blank = Arc::new(blank);
                }
            }
            if let Some(slot) = Arc::make_mut(&mut self.drawing.elements).iter_mut().find(|e| e.id == id) {
                *slot = Arc::new(new);
            }
            self.revision += 1;
            ctx.request_repaint();
        }
        // Esc takes the focus away
        if started && response.lost_focus() {
            self.finish_typing();
            ctx.request_repaint();
        }
    }
}
