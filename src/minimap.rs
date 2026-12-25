//! The small map of the whole drawing: how drawing points land on it and back.
//! No `egui` here, so it can be tested on its own.

use vello_common::kurbo::{Point, Rect, Size, Vec2};

/// Space kept free inside the card, in screen points.
const PAD: f64 = 6.0;

/// map = drawing * scale + offset, from the top left corner of the map.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Map {
    scale: f64,
    offset: Vec2,
}

impl Map {
    /// A map of `size` that shows all of the drawing and the part now on screen.
    pub fn fit(content: Option<Rect>, seen: Rect, size: Size) -> Self {
        let all = content.map_or(seen, |c| c.union(seen));
        let scale = ((size.width - PAD * 2.0) / all.width().max(1.0)).min((size.height - PAD * 2.0) / all.height().max(1.0));
        let offset = Vec2::new(size.width / 2.0, size.height / 2.0) - all.center().to_vec2() * scale;
        Self { scale, offset }
    }

    pub fn place(self, p: Point) -> Point {
        (p.to_vec2() * self.scale + self.offset).to_point()
    }

    pub fn drawing(self, p: Point) -> Point {
        ((p.to_vec2() - self.offset) / self.scale).to_point()
    }
}
