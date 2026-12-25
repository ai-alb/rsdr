//! The sticky note and the bucket: tools that act on one click.

use std::sync::Arc;

use vello_common::kurbo::{Point, Rect, Vec2};

use crate::app::App;
use crate::doc::{Element, Fill, Look, Shape, Style};
use crate::links;
use crate::note;
use crate::tools::{Draft, Tool};

/// The settings of a new note: yellow paper, ready for the chosen ink and font.
pub(crate) fn paper(style: Style) -> Style {
    Style { fill: Fill::Solid, fill_color: note::PAPER, width: 1.0, look: Look::Clean, round: true, ..style }
}

impl App {
    /// A click: a square of paper of the usual size with its middle at `at`.
    pub(crate) fn put_note(&mut self, at: Point) {
        if self.busy() || self.typing.is_some() {
            return;
        }
        let half = Vec2::new(note::SIDE, note::SIDE) / 2.0;
        let mut element = Draft::note(self.style, self.next_seed, at - half).element().clone();
        element.to = at + half;
        self.next_seed += 1;
        self.add_note(element);
    }

    /// A drag ended: the note takes the size dragged out, from the corner the drag began at.
    pub(crate) fn drag_note(&mut self, mut element: Element) {
        let least = note::smallest(element.style.size, element.style.date_size);
        let (from, to) = (element.from, element.to);
        let side = |from: f64, to: f64, least: f64| from + (to - from).abs().max(least).copysign(to - from);
        let end = Point::new(side(from.x, to.x, least.x), side(from.y, to.y, least.y));
        let rect = Rect::from_points(from, end);
        (element.from, element.to) = (rect.origin(), Point::new(rect.x1, rect.y1));
        if let Some(n) = &mut element.note {
            n.base = rect.height();
        }
        self.add_note(element);
    }

    /// Put the note on the drawing, ready to be written on.
    fn add_note(&mut self, element: Element) {
        let before = self.drawing.elements.clone();
        let id = element.id;
        self.drawing.add(element);
        crate::frames::adopt(std::sync::Arc::make_mut(&mut self.drawing.elements).as_mut_slice(), &[id], None);
        self.start_typing(id, before);
    }

    /// Give the topmost box, or closed line or stroke, under `at` the chosen background.
    pub(crate) fn pour(&mut self, at: Point) {
        if self.busy() {
            return;
        }
        let under = self.drawing.elements.iter().rposition(|e| {
            let boxed = e.shape.is_box() && e.shape != Shape::Frame && links::inside(e, at);
            // a stroke keeps its turn apart from its points
            let looped = e.loops() && crate::closed::holds(e, if e.angle == 0.0 { at } else { e.turn().inverse() * at });
            // not where its frame has cut it away
            !e.locked && (boxed || looped) && crate::frames::shows(&self.drawing.elements, e, at)
        });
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
