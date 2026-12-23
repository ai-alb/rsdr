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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shows_everything_and_maps_back() {
        let size = Size::new(200.0, 140.0);
        let content = Rect::new(-500.0, 0.0, 3000.0, 800.0);
        let seen = Rect::new(2000.0, 500.0, 3500.0, 1500.0);
        let map = Map::fit(Some(content), seen, size);
        for r in [content, seen] {
            for p in [Point::new(r.x0, r.y0), Point::new(r.x1, r.y1)] {
                let on = map.place(p);
                assert!(on.x >= PAD - 1e-9 && on.x <= size.width - PAD + 1e-9, "{on:?}");
                assert!(on.y >= PAD - 1e-9 && on.y <= size.height - PAD + 1e-9, "{on:?}");
                assert!((map.drawing(on) - p).hypot() < 1e-9);
            }
        }
    }

    #[test]
    fn an_empty_drawing_shows_the_screen_in_the_middle() {
        let seen = Rect::new(0.0, 0.0, 1280.0, 800.0);
        let map = Map::fit(None, seen, Size::new(200.0, 140.0));
        assert!((map.place(seen.center()) - Point::new(100.0, 70.0)).hypot() < 1e-9);
    }
}
