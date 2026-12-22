//! Test shapes for the benchmark: a grid of rectangles and ellipses, plain or heavy.
//! Heavy = two wobbly outlines plus hachure fill, roughly the load of the hand-drawn look.
//! No `egui` here, so it can be tested on its own.

use vello_common::kurbo::{BezPath, Ellipse, Point, Rect, Shape, Vec2};

pub type Rgb = [u8; 3];

const FILL: Rgb = [165, 216, 255];
const HATCH: Rgb = [74, 158, 237];
const LINE: Rgb = [30, 30, 30];
const GAP: f64 = 8.0;

#[derive(Clone, Copy)]
pub enum Paint {
    Fill,
    Stroke(f64),
}

pub struct Item {
    pub path: BezPath,
    pub paint: Paint,
    pub color: Rgb,
}

pub fn shapes(count: usize, heavy: bool) -> Vec<Item> {
    let columns = (count as f64).sqrt().ceil() as usize;
    let mut items = Vec::with_capacity(count * 2);
    for i in 0..count {
        let x = (i % columns) as f64 * 90.0 + 20.0;
        let y = (i / columns) as f64 * 70.0 + 20.0;
        let r = Rect::new(x, y, x + 70.0, y + 50.0);
        let round = i % 2 == 1;
        if heavy {
            let mut rng = Rng::new(i as u64);
            items.push(Item { path: hachure(r, round, &mut rng), paint: Paint::Stroke(1.5), color: HATCH });
            let mut outline = BezPath::new();
            for _ in 0..2 {
                if round {
                    wobbly_ellipse(&mut outline, r, &mut rng);
                } else {
                    wobbly_rect(&mut outline, r, &mut rng);
                }
            }
            items.push(Item { path: outline, paint: Paint::Stroke(2.0), color: LINE });
        } else {
            let path = if round { Ellipse::from_rect(r).to_path(0.1) } else { r.to_path(0.1) };
            items.push(Item { path: path.clone(), paint: Paint::Fill, color: FILL });
            items.push(Item { path, paint: Paint::Stroke(2.0), color: LINE });
        }
    }
    items
}

/// Small fixed-seed generator (xorshift), so every run and every renderer gets the same shapes.
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self((seed + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    /// A value in -amount..amount.
    fn jitter(&mut self, amount: f64) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 % 2001) as f64 / 1000.0 - 1.0) * amount
    }

    fn near(&mut self, p: Point, amount: f64) -> Point {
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
