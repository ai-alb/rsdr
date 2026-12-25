//! Which part of the drawing is on screen: pan, zoom, fit, and the background grid.
//! No `egui` here, so it can be tested on its own.

use vello_common::kurbo::{Affine, BezPath, Point, Rect, Size, Vec2};

const MIN_ZOOM: f64 = 0.1;
const MAX_ZOOM: f64 = 256.0;
/// Space left around the drawing by `fit`, in screen points.
const MARGIN: f64 = 90.0;
/// `fit` does not enlarge a small drawing beyond this.
const FIT_MAX_ZOOM: f64 = 2.0;
/// Grid spacing in drawing units.
const GRID: f64 = 20.0;
/// Lines closer than this many screen points are thinned out to every fifth.
const GRID_MIN: f64 = 7.0;

/// screen = drawing * zoom + offset, in screen points.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct View {
    pub zoom: f64,
    pub offset: Vec2,
}

impl Default for View {
    fn default() -> Self {
        Self { zoom: 1.0, offset: Vec2::ZERO }
    }
}

impl View {
    pub fn affine(self) -> Affine {
        Affine::translate(self.offset) * Affine::scale(self.zoom)
    }

    pub fn pan(&mut self, by: Vec2) {
        self.offset += by;
    }

    /// Zoom to `zoom` (kept within the limits) with the drawing point under `at` staying there.
    pub fn zoom_to(&mut self, at: Point, zoom: f64) {
        let zoom = zoom.clamp(MIN_ZOOM, MAX_ZOOM);
        let factor = zoom / self.zoom;
        self.offset = at.to_vec2() - (at.to_vec2() - self.offset) * factor;
        self.zoom = zoom;
    }

    /// The view that centres `content` in a canvas of `size`. Empty drawing: the start view.
    pub fn fit(content: Option<Rect>, size: Size) -> Self {
        Self::fit_within(content, size, FIT_MAX_ZOOM)
    }

    /// As `fit`, zooming in no further than `most`.
    pub fn fit_within(content: Option<Rect>, size: Size, most: f64) -> Self {
        let Some(b) = content else { return Self::default() };
        let room = |side: f64, taken: f64| (side - MARGIN * 2.0) / taken.max(1.0);
        let zoom = room(size.width, b.width()).min(room(size.height, b.height())).min(most).clamp(MIN_ZOOM, MAX_ZOOM);
        let offset = Vec2::new(size.width / 2.0, size.height / 2.0) - b.center().to_vec2() * zoom;
        Self { zoom, offset }
    }
}

/// Grid lines for a canvas of `width` x `height` pixels, in pixel coordinates.
/// `view` maps the drawing to pixels and `ppp` is pixels per screen point.
/// `None`: zoomed out so far that a grid would only be noise.
pub fn grid_lines(view: Affine, width: f64, height: f64, ppp: f64) -> Option<BezPath> {
    let [scale, _, _, _, x, y] = view.as_coeffs();
    let mut step = GRID * scale;
    if step < GRID_MIN * ppp {
        step *= 5.0;
    }
    if step.is_nan() || step < GRID_MIN * ppp {
        return None;
    }
    let mut path = BezPath::new();
    let mut at = x.rem_euclid(step);
    while at <= width {
        let px = at.round() + 0.5;
        path.move_to((px, 0.0));
        path.line_to((px, height));
        at += step;
    }
    let mut at = y.rem_euclid(step);
    while at <= height {
        let py = at.round() + 0.5;
        path.move_to((0.0, py));
        path.line_to((width, py));
        at += step;
    }
    Some(path)
}
