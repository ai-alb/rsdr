//! What the renderers draw, and the test shapes for the benchmark: a grid of rectangles and ellipses, plain or heavy,
//! or one huge path like a big imported SVG.
//! Heavy = two wobbly outlines plus hachure fill, roughly the load of the hand-drawn look.
//! Each element also has a simple form for when it is tiny on screen.
//! No `egui` here, so it can be tested on its own.

use vello_common::kurbo::{Affine, BezPath, Ellipse, Point, Rect, Shape, Vec2};

use crate::clip;

pub type Rgb = [u8; 3];

const FILL: Rgb = [165, 216, 255];
const HATCH: Rgb = [74, 158, 237];
const LINE: Rgb = [30, 30, 30];
const GAP: f64 = 8.0;
/// An element reaching this little past the view is not worth cutting.
const SLACK: f64 = 16.0;
/// Width of a test shape, for deciding when shapes are tiny.
const WIDTH: f64 = 70.0;
/// How far a flattened curve may stray, in drawing units: under a third of a pixel at full zoom.
const TOLERANCE: f64 = 0.001;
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

/// What the canvas holds.
#[derive(Clone, Copy, PartialEq)]
pub enum Load {
    /// Many small shapes; the count is shapes.
    Grid,
    /// One element that culling cannot thin out; the count is curve segments.
    Huge,
    /// The user's drawing; the count goes up with every change to it.
    Drawing,
}

#[derive(Clone, Copy, PartialEq)]
pub struct Content {
    pub load: Load,
    pub count: usize,
    /// Grid only: hachure and double outline.
    pub heavy: bool,
}

pub fn elements(content: Content) -> Vec<Element> {
    match content.load {
        Load::Grid => grid(content.count, content.heavy),
        Load::Huge => vec![huge(content.count)],
        // built element by element as the drawing changes
        Load::Drawing => Vec::new(),
    }
}

/// One filled and outlined path of closed cubic blobs, spread over a 4K area.
fn huge(segments: usize) -> Element {
    const PER_BLOB: usize = 8;
    let blobs = (segments / PER_BLOB).max(1);
    let area = Rect::new(0.0, 0.0, 3840.0, 2160.0);
    let columns = (blobs as f64 * area.width() / area.height()).sqrt().ceil() as usize;
    let rows = blobs.div_ceil(columns);
    let (w, h) = (area.width() / columns as f64, area.height() / rows as f64);
    let mut rng = Rng::new(segments as u64);
    let mut path = BezPath::new();
    for i in 0..blobs {
        let x = (i % columns) as f64 * w;
        let y = (i / columns) as f64 * h;
        wobbly_ellipse(&mut path, Rect::new(x, y, x + w, y + h).inflate(-w * 0.1, -h * 0.1), &mut rng);
        path.close_path();
    }
    let bounds = path.bounding_box().inflate(2.0, 2.0);
    // the fill is dark enough to count in the benchmark's `ink` check
    let full = vec![
        Item { path: path.clone(), paint: Paint::Fill, color: HATCH },
        Item { path, paint: Paint::Stroke(1.0), color: LINE },
    ];
    Element::new(bounds, full, Vec::new(), true)
}

/// `count` rectangles and ellipses in turn, in a square grid.
fn grid(count: usize, heavy: bool) -> Vec<Element> {
    let columns = (count as f64).sqrt().ceil() as usize;
    (0..count)
        .map(|i| {
            let x = (i % columns) as f64 * 90.0 + 20.0;
            let y = (i / columns) as f64 * 70.0 + 20.0;
            let r = Rect::new(x, y, x + 70.0, y + 50.0);
            let round = i % 2 == 1;
            let path = if round { Ellipse::from_rect(r).to_path(TOLERANCE) } else { r.to_path(TOLERANCE) };
            let plain = vec![
                Item { path: path.clone(), paint: Paint::Fill, color: FILL },
                Item { path, paint: Paint::Stroke(2.0), color: LINE },
            ];
            let (full, simple) = if heavy { (rough(r, round, i), plain) } else { (plain, Vec::new()) };
            let bounds = full.iter().fold(r, |all, item| all.union(item.path.bounding_box())).inflate(2.0, 2.0);
            Element::new(bounds, full, simple, false)
        })
        .collect()
}

fn rough(r: Rect, round: bool, seed: usize) -> Vec<Item> {
    let mut rng = Rng::new(seed as u64);
    let hatch = Item { path: hachure(r, round, &mut rng), paint: Paint::Stroke(1.5), color: HATCH };
    let mut outline = BezPath::new();
    for _ in 0..2 {
        if round {
            wobbly_ellipse(&mut outline, r, &mut rng);
        } else {
            wobbly_rect(&mut outline, r, &mut rng);
        }
    }
    vec![hatch, Item { path: outline, paint: Paint::Stroke(2.0), color: LINE }]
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

/// Small fixed-seed generator (xorshift), so every run and every renderer gets the same shapes.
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

/// A slightly bent cubic from `a` to `b`.
fn wobbly_line(path: &mut BezPath, a: Point, b: Point, rng: &mut Rng) {
    let c1 = rng.near(a.lerp(b, 0.33), 2.0);
    let c2 = rng.near(a.lerp(b, 0.66), 2.0);
    path.move_to(rng.near(a, 1.0));
    path.curve_to(c1, c2, rng.near(b, 1.0));
}

fn wobbly_rect(path: &mut BezPath, r: Rect, rng: &mut Rng) {
    let corners = [Point::new(r.x0, r.y0), Point::new(r.x1, r.y0), Point::new(r.x1, r.y1), Point::new(r.x0, r.y1)];
    for k in 0..4 {
        wobbly_line(path, corners[k], corners[(k + 1) % 4], rng);
    }
}

fn wobbly_ellipse(path: &mut BezPath, r: Rect, rng: &mut Rng) {
    const STEPS: usize = 8;
    let (center, rx, ry) = (r.center(), r.width() / 2.0, r.height() / 2.0);
    let step = std::f64::consts::TAU / STEPS as f64;
    // control point distance for a circular arc of one step
    let k = 4.0 / 3.0 * (step / 4.0).tan();
    let at = |angle: f64| {
        let (s, c) = angle.sin_cos();
        (center + Vec2::new(rx * c, ry * s), Vec2::new(-rx * s, ry * c))
    };
    path.move_to(rng.near(at(0.0).0, 1.0));
    for i in 0..STEPS {
        let (a, da) = at(i as f64 * step);
        let (b, db) = at((i + 1) as f64 * step);
        let c1 = rng.near(a + da * k, 1.0);
        let c2 = rng.near(b - db * k, 1.0);
        path.curve_to(c1, c2, rng.near(b, 1.0));
    }
}

/// 45 degree lines (x + y = c) clipped to the rectangle or its inscribed ellipse.
fn hachure(r: Rect, round: bool, rng: &mut Rng) -> BezPath {
    let mut path = BezPath::new();
    let mut c = r.x0 + r.y0 + GAP / 2.0;
    while c < r.x1 + r.y1 {
        let ends = if round {
            // (x/rx)^2 + ((k - x)/ry)^2 = 1, relative to the centre
            let (center, rx, ry) = (r.center(), r.width() / 2.0, r.height() / 2.0);
            let k = c - center.x - center.y;
            let qa = 1.0 / (rx * rx) + 1.0 / (ry * ry);
            let qb = -2.0 * k / (ry * ry);
            let qc = k * k / (ry * ry) - 1.0;
            let d = qb * qb - 4.0 * qa * qc;
            (d > 0.0).then(|| ((-qb - d.sqrt()) / (2.0 * qa) + center.x, (-qb + d.sqrt()) / (2.0 * qa) + center.x))
        } else {
            let (from, to) = (r.x0.max(c - r.y1), r.x1.min(c - r.y0));
            (from < to).then_some((from, to))
        };
        if let Some((from, to)) = ends {
            wobbly_line(&mut path, Point::new(from, c - from), Point::new(to, c - to), rng);
        }
        c += GAP;
    }
    path
}
