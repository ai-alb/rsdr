//! What the renderers draw.
//! No `egui` here, so it can be tested on its own.

use std::sync::Arc;

use vello_common::kurbo::{Affine, BezPath, Point, Rect, Vec2};

use crate::clip;
use crate::picture::Picture;
use crate::theme::{self, Role};

pub type Rgb = [u8; 3];

/// An element reaching this little past the view is not worth cutting.
const SLACK: f64 = 16.0;
#[derive(Clone, Copy)]
pub enum Paint {
    Fill,
    Stroke(f64),
    /// Filled, in the colour of an outline (a solid arrowhead).
    Solid,
    /// A sticky note's paper, filled.
    Paper,
    /// The shadow under a note, filled.
    Shade,
    /// Letters on a solid fill of this colour, filled.
    Label(Rgb),
}

impl Paint {
    /// How a dark canvas is to map the colour.
    pub fn role(self) -> Role {
        match self {
            Paint::Fill => Role::Fill,
            Paint::Stroke(_) | Paint::Solid => Role::Stroke,
            Paint::Paper => Role::Paper,
            Paint::Shade => Role::Shade,
            Paint::Label(under) => Role::Label(under),
        }
    }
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
    items: Vec<Item>,
    /// So many segments that the part off screen is worth cutting away.
    big: bool,
    /// How opaque it is drawn.
    pub alpha: f32,
    /// A picture and where it goes: from the unit square to the coordinates of the items.
    pub picture: Option<(Arc<Picture>, Affine)>,
    /// The part of the unit square that shows.
    pub window: Rect,
}

impl Element {
    pub fn new(bounds: Rect, mut items: Vec<Item>, big: bool) -> Self {
        let origin = bounds.origin().to_vec2();
        for item in &mut items {
            item.path.apply_affine(Affine::translate(-origin));
        }
        Self { bounds, origin, items, big, alpha: 1.0, picture: None, window: Rect::new(0.0, 0.0, 1.0, 1.0) }
    }

    /// The colours as a dark canvas shows them, for a dark export. A picture keeps its own.
    pub fn darken(&mut self) {
        for item in &mut self.items {
            item.color = theme::shown(item.color, item.paint.role(), true);
        }
    }

    /// The `window` of a picture filling `rect`, then turned.
    pub fn framed(picture: Arc<Picture>, rect: Rect, turn: Affine, mirror: [bool; 2], opacity: u8, window: [f64; 4]) -> Self {
        let frame = turn * Affine::translate(rect.origin().to_vec2()) * Affine::scale_non_uniform(rect.width(), rect.height());
        // mirrored within the unit square the picture is drawn into
        let way = |m: bool| if m { -1.0 } else { 1.0 };
        let shift = |m: bool| if m { 1.0 } else { 0.0 };
        let frame = frame * Affine::new([way(mirror[0]), 0.0, 0.0, way(mirror[1]), shift(mirror[0]), shift(mirror[1])]);
        // from the picture's own unit square: its window is the one that fills the box
        let [l, t, r, b] = window;
        let frame = frame * Affine::scale_non_uniform(1.0 / (r - l), 1.0 / (b - t)) * Affine::translate((-l, -t));
        let window = Rect::new(l, t, r, b);
        let bounds = frame.transform_rect_bbox(window);
        let mut made = Self::new(bounds, Vec::new(), false);
        made.picture = Some((picture, Affine::translate(-made.origin) * frame));
        made.window = window;
        made.alpha = f32::from(opacity.min(100)) / 100.0;
        made
    }

    /// Drawing coordinates, including wobble and line width.
    pub fn bounds(&self) -> Rect {
        self.bounds
    }

    /// The transform for this element's items under `view`, composed while still in `f64`.
    pub fn transform(&self, view: Affine) -> Affine {
        view * Affine::translate(self.origin)
    }

    pub fn items(&self) -> &[Item] {
        &self.items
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
                Paint::Fill | Paint::Solid | Paint::Paper | Paint::Shade | Paint::Label(_) => clip::fill(&item.path, area),
                Paint::Stroke(width) => clip::stroke(&item.path, area.inflate(width * 2.0, width * 2.0)),
            };
            Item { path, paint: item.paint, color: item.color }
        };
        Some(self.items.iter().map(cut).collect())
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
