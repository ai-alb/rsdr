//! The sticky note and the bucket: tools that act on one click.

use std::sync::Arc;

use vello_common::kurbo::{Point, Vec2};

use crate::app::App;
use crate::doc::{Element, Fill, Look, Shape, Style};
use crate::links;
use crate::tools::Tool;

/// Side of a new note, in drawing units.
const NOTE_SIDE: f64 = 200.0;
const NOTE_PAPER: [u8; 3] = [255, 236, 153];

impl App {
    /// A square of yellow paper with its middle at `at`, ready to be written on.
    pub(crate) fn put_note(&mut self, at: Point) {
        if self.busy() || self.typing.is_some() {
            return;
        }
        let before = self.drawing.elements.clone();
        let id = self.next_seed;
        self.next_seed += 1;
        let half = Vec2::new(NOTE_SIDE, NOTE_SIDE) / 2.0;
        let style = Style { fill: Fill::Solid, fill_color: NOTE_PAPER, width: 1.0, look: Look::Clean, round: false, ..self.style };
        let element = Element { id, shape: Shape::Rectangle, from: at - half, to: at + half, mid: Vec::new(), angle: 0.0, style, seed: id, text: String::new(), bind: [None; 2], pins: Vec::new(), picture: None, mirror: [false; 2], link: String::new(), groups: Vec::new(), locked: false };
        self.drawing.add(element);
        self.start_typing(id, before);
    }

    /// Give the topmost box under `at` the chosen background.
    pub(crate) fn pour(&mut self, at: Point) {
        if self.busy() {
            return;
        }
        let under = self.drawing.elements.iter().rposition(|e| !e.locked && e.shape.is_box() && links::inside(e, at));
        let Some(i) = under else {
            self.files.note = "Bucket fill: click inside a shape".into();
            return;
        };
        // a background of "none" would pour nothing
        let fill = if self.style.fill == Fill::None { Fill::Solid } else { self.style.fill };
        let mut element = (*self.drawing.elements[i]).clone();
        if element.style.fill == fill && element.style.fill_color == self.style.fill_color {
            return;
        }
        (element.style.fill, element.style.fill_color) = (fill, self.style.fill_color);
        let before = self.drawing.elements.clone();
        Arc::make_mut(&mut self.drawing.elements)[i] = Arc::new(element);
        self.history.record(before, &self.drawing.elements);
        self.revision += 1;
        if !self.keep_tool {
            self.tool = Tool::Select;
        }
    }
}
