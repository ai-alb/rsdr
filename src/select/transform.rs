//! What a move, turn or resize does to one element, and where the turn handle rests.
//! No `egui` here, so it can be tested on its own.

use std::f64::consts::{FRAC_PI_2, TAU};
use std::sync::Arc;

use vello_common::kurbo::{Affine, Point, Rect, Vec2};

use crate::doc::{Element, Shape, TEXT_SIZES};

use super::Frame;

/// `gap` above the middle of the top edge of `frame`, turned with it. The outline lies `pad`
/// outside the frame.
pub(super) fn top_knob(frame: Frame, pad: f64, gap: f64) -> Point {
    let (sin, cos) = frame.angle.sin_cos();
    let reach = frame.rect.height() / 2.0 + pad + gap;
    frame.rect.center() + Vec2::new(sin, -cos) * reach
}

/// The angle all the shapes that keep one are turned by; 0 if they differ. Lines keep none.
pub(super) fn shared_angle(elements: &[Arc<Element>]) -> f64 {
    let mut angles = elements.iter().filter(|e| !e.shape.is_line()).map(|e| e.angle);
    let Some(first) = angles.next() else { return 0.0 };
    if angles.all(|a| (a - first).abs() < 1e-9) { first } else { 0.0 }
}

pub(super) fn moved_by(e: &Element, by: Vec2) -> Element {
    let mut new = e.clone();
    new.map_points(|p| p + by);
    new
}

pub(super) fn turned(e: &Element, centre: Point, angle: f64) -> Element {
    let turn = Affine::rotate_about(angle, centre);
    let mut new = e.clone();
    if e.shape.is_line() {
        new.map_points(|p| turn * p);
        // pinned pieces stay level or upright through quarter turns only
        let quarters = angle / FRAC_PI_2;
        if (quarters - quarters.round()).abs() > 1e-9 {
            new.pins.clear();
        }
    } else {
        let middle = e.extent().center();
        new = moved_by(e, turn * middle - middle);
        let total = (e.angle + angle).rem_euclid(TAU);
        // back to exactly upright after a full circle
        new.angle = if total < 1e-9 || TAU - total < 1e-9 { 0.0 } else { total };
    }
    new
}

#[derive(Clone, Copy)]
pub(super) struct Scale {
    pub(super) anchor: Point,
    pub(super) x: f64,
    pub(super) y: f64,
}

impl Scale {
    fn point(self, p: Point) -> Point {
        Point::new(self.anchor.x + (p.x - self.anchor.x) * self.x, self.anchor.y + (p.y - self.anchor.y) * self.y)
    }
}

/// A text given the width its `side` (0 left, 1 right) is dragged to by `by`: the lines wrap
/// anew. The other side and the top stay where they were on screen.
pub(super) fn widened(e: &Element, side: usize, by: Vec2) -> Element {
    let mut new = e.clone();
    let area = e.rect();
    // the drag as seen along the text's own sides
    let along = Affine::rotate(-e.angle) * by.to_point();
    let sign = if side == 0 { -1.0 } else { 1.0 };
    // never narrower than one letter's height
    let width = (area.width() + sign * along.x).max(e.style.size);
    new.wrap = Some(width);
    let x = if side == 0 { area.x1 - width } else { area.x0 };
    (new.from, new.to) = (Point::new(x, area.y0), Point::new(x + width, area.y1));
    new.fit();
    if e.angle != 0.0 {
        // the text turns about its middle, which has moved: hold the far top corner on screen
        let held = |r: Rect| Point::new(if side == 0 { r.x1 } else { r.x0 }, r.y0);
        let shift = e.turn() * held(area) - new.turn() * held(new.rect());
        new = moved_by(&new, shift);
    }
    new
}

/// One element on its own, scaled along its own sides.
pub(super) fn resized(e: &Element, scale: Scale) -> Element {
    let mut new = if e.shape == Shape::Text {
        text_scaled(e, scale)
    } else {
        let mut new = e.clone();
        new.map_points(|p| scale.point(p));
        mirror_crossed(&mut new, scale);
        new
    };
    if e.angle != 0.0 {
        // the element turns about its own centre, which has moved: shift it so that the
        // anchored corner stays where it was on screen
        let middle = new.extent().center();
        new = moved_by(&new, e.turn() * middle - middle);
    }
    crate::note::resized(&mut new, scale.x, scale.y);
    new
}

/// Text keeps its proportions and is never mirrored: its letters grow by the mean of the two
/// factors, about the same anchor.
fn text_scaled(e: &Element, scale: Scale) -> Element {
    let mut new = e.clone();
    let factor = (scale.x.abs() + scale.y.abs()) / 2.0;
    new.style.size = (e.style.size * factor).clamp(TEXT_SIZES.0, TEXT_SIZES.1);
    let factor = new.style.size / e.style.size;
    new.map_points(|p| scale.anchor + (p - scale.anchor) * factor);
    new.wrap = e.wrap.map(|w| w * factor);
    new.fit();
    new
}

/// One element of a group, scaled along the sides of the screen.
pub(super) fn scaled(e: &Element, scale: Scale) -> Element {
    if e.shape == Shape::Text && e.angle == 0.0 {
        return text_scaled(e, scale);
    }
    let mut new = e.clone();
    if e.angle == 0.0 {
        new.map_points(|p| scale.point(p));
    } else {
        // `scale` is even here: size by it, and a mirrored shape turns the other way
        let centre = e.extent().center();
        let middle = scale.point(centre);
        new.map_points(|p| middle + Vec2::new((p.x - centre.x) * scale.x, (p.y - centre.y) * scale.y));
        if scale.x * scale.y < 0.0 {
            new.angle = (TAU - e.angle).rem_euclid(TAU);
        }
    }
    mirror_crossed(&mut new, scale);
    crate::note::resized(&mut new, scale.x, scale.y);
    new
}

/// A picture dragged past the opposite side is shown mirrored that way. Other shapes are
/// mirrored by their points.
fn mirror_crossed(new: &mut Element, scale: Scale) {
    if matches!(new.shape, Shape::Image | Shape::Path) {
        new.mirror[0] ^= scale.x < 0.0;
        new.mirror[1] ^= scale.y < 0.0;
    }
}
