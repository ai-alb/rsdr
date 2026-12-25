//! The shapes of a diagram placed by its own reader (`pie`, `timeline`): numbered from 1, in one
//! group.

use vello_common::kurbo::{Point, Vec2};

use super::layout::blank;
use crate::doc::{Dash, Element, Fill, Head, LineShape, Shape, Style, VAlign};
use crate::shapes::Rgb;

/// Pale, so that dark letters on them can be read. Repeated after the last.
const COLOURS: [Rgb; 8] = [[165, 216, 255], [255, 201, 201], [178, 242, 187], [255, 236, 153], [208, 191, 255], [255, 216, 168], [153, 233, 242], [252, 194, 215]];

pub(super) fn colour(n: usize) -> Rgb {
    COLOURS[n % COLOURS.len()]
}

pub(super) struct Sheet {
    pub(super) made: Vec<Element>,
    plain: Style,
}

impl Sheet {
    pub(super) fn new(style: Style) -> Self {
        let plain = Style { fill: Fill::None, ink: None, width: 2.0, dash: Dash::Solid, line: LineShape::Straight, tail: Head::None, head: Head::None, size: 16.0, valign: VAlign::Middle, ..style };
        Self { made: Vec::new(), plain }
    }

    pub(super) fn plain(&self) -> Style {
        self.plain
    }

    pub(super) fn add(&mut self, shape: Shape, from: Point, to: Point, style: Style) -> &mut Element {
        let mut e = blank(shape, from, to, style);
        e.id = self.made.len() as u64 + 1;
        e.seed = e.id;
        e.groups = vec![1];
        self.made.push(e);
        let last = self.made.len() - 1;
        &mut self.made[last]
    }

    /// A box with words in it.
    pub(super) fn boxed(&mut self, text: &str, from: Point, to: Point, style: Style) {
        self.add(Shape::Rectangle, from, to, style).text = text.to_owned();
    }

    /// A text whose box has `at` at the share `anchor` of its width and height.
    pub(super) fn text(&mut self, text: &str, at: Point, anchor: (f64, f64), letters: f64) {
        let style = Style { size: letters, ..self.plain };
        let size: Vec2 = crate::text::measure(text, style.face, letters);
        let from = at - Vec2::new(size.x * anchor.0, size.y * anchor.1);
        self.add(Shape::Text, from, from + size, style).text = text.to_owned();
    }
}
