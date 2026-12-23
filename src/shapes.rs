//! What the renderers draw. An element can also have a simple form for when it is tiny on screen.
//! No `egui` here, so it can be tested on its own.

use vello_common::kurbo::{Affine, BezPath, Point, Rect, Vec2};

use crate::clip;

pub type Rgb = [u8; 3];

/// An element reaching this little past the view is not worth cutting.
const SLACK: f64 = 16.0;
/// Typical width of a shape, for deciding when shapes are tiny.
const WIDTH: f64 = 70.0;
/// A shape narrower than this many pixels is drawn in its simple form.
const SIMPLE_BELOW: f64 = 16.0;

#[derive(Clone, Copy)]
pub enum Paint {
    Fill,
    Stroke(f64),
    /// Filled, in the colour of an outline (a solid arrowhead).
    Solid,
}

pub struct Item {
    pub path: BezPath,
    pub paint: Paint,
    pub color: Rgb,
}

pub struct Element {
    /// Drawing coordinates, including wobble and line width.
    bounds: Rect,
    /// The item paths are relative to this point. The renderer works in `f32`, which is only
    /// precise enough for deep zoom when the numbers are small.
    origin: Vec2,
    full: Vec<Item>,
    /// Flat fill and plain outline. Empty if `full` is already that.
    simple: Vec<Item>,
    /// So many segments that the part off screen is worth cutting away.
    big: bool,
    /// How opaque it is drawn.
    pub alpha: f32,
}

impl Element {
    pub fn new(bounds: Rect, mut full: Vec<Item>, mut simple: Vec<Item>, big: bool) -> Self {
        let origin = bounds.origin().to_vec2();
        for item in full.iter_mut().chain(&mut simple) {
            item.path.apply_affine(Affine::translate(-origin));
        }
        Self { bounds, origin, full, simple, big, alpha: 1.0 }
    }

    /// Drawing coordinates, including wobble and line width.
    pub fn bounds(&self) -> Rect {
        self.bounds
    }

    /// The transform for this element's items under `view`, composed while still in `f64`.
    pub fn transform(&self, view: Affine) -> Affine {
        view * Affine::translate(self.origin)
    }

    pub fn items(&self, simple: bool) -> &[Item] {
        if simple && !self.simple.is_empty() {
            &self.simple
        } else {
            &self.full
        }
    }

    /// The items cut down to `area` (drawing coordinates). `None`: use `items` as they are,
    /// because the element is small or wholly inside.
    pub fn clipped(&self, area: Rect) -> Option<Vec<Item>> {
        let b = self.bounds;
        let inside = b.x0 >= area.x0 - SLACK && b.y0 >= area.y0 - SLACK && b.x1 <= area.x1 + SLACK && b.y1 <= area.y1 + SLACK;
        if !self.big || inside {
            return None;
        }
        let area = area - self.origin;
        let cut = |item: &Item| {
            let path = match item.paint {
                Paint::Fill | Paint::Solid => clip::fill(&item.path, area),
                Paint::Stroke(width) => clip::stroke(&item.path, area.inflate(width * 2.0, width * 2.0)),
            };
            Item { path, paint: item.paint, color: item.color }
        };
        Some(self.full.iter().map(cut).collect())
    }
}

/// Indices of the elements that touch a canvas of `width` x `height` pixels, in drawing order.
pub fn visible(elements: &[Element], view: Affine, width: f64, height: f64) -> Vec<usize> {
    let area = view.inverse().transform_rect_bbox(Rect::new(0.0, 0.0, width, height));
    elements
        .iter()
        .enumerate()
        .filter(|(_, e)| e.bounds.x1 >= area.x0 && e.bounds.x0 <= area.x1 && e.bounds.y1 >= area.y0 && e.bounds.y0 <= area.y1)
        .map(|(i, _)| i)
        .collect()
}

/// Whether shapes are so small at this view that the simple form is enough.
pub fn is_simple(view: Affine) -> bool {
    WIDTH * view.as_coeffs()[0] < SIMPLE_BELOW
}

/// Small fixed-seed generator (xorshift), so an element gets the same wobble every time.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self((seed + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    /// A value in 0..=1.
    pub fn unit(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % 2001) as f64 / 2000.0
    }

    /// A value in -amount..amount.
    pub fn jitter(&mut self, amount: f64) -> f64 {
        (self.unit() * 2.0 - 1.0) * amount
    }

    pub fn near(&mut self, p: Point, amount: f64) -> Point {
        let dx = self.jitter(amount);
        let dy = self.jitter(amount);
        p + Vec2::new(dx, dy)
    }
}
