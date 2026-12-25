//! The selection's frame, handles and marquee, painted by `egui` over the canvas.

use eframe::egui::{self, Color32, Pos2, Shape, Stroke, StrokeKind};
use vello_common::kurbo::Point;

use crate::doc::Document;
use crate::eraser::Eraser;
use crate::laser::Laser;
use crate::lasso::Lasso;
use crate::geom;
use crate::links;
use crate::select::{Handle, Selection, PAD, TURN_GAP};
use crate::snap::Guide;
use crate::view::View;

pub(crate) const SEL: Color32 = Color32::from_rgb(43, 108, 240);
/// Half the size of a handle, in screen points.
const KNOB: f32 = 4.5;
const GUIDE: Color32 = Color32::from_rgb(255, 107, 107);
/// Half the length of the marks on a guide, in screen points.
const CROSS: f32 = 2.5;
const BAR: f32 = 6.0;
/// Radius of the eraser's pointer.
const RING: f32 = 5.0;
/// How far outside a shape its attach outline runs, in screen points.
const TARGET: f32 = 4.0;

/// `origin`: top left corner of the canvas on screen.
pub fn paint(painter: &egui::Painter, origin: Pos2, view: View, selection: &Selection, drawing: &Document, guides: &[Guide]) {
    let screen = |p: Point| {
        let q = view.affine() * p;
        origin + egui::vec2(q.x as f32, q.y as f32)
    };
    let line = Stroke::new(1.5, SEL);
    // with several selected, mark each one
    if selection.len() > 1 {
        let thin = Stroke::new(1.0, SEL.gamma_multiply(0.55));
        for e in selection.elements(drawing) {
            let b = geom::bounds(e);
            let r = egui::Rect::from_two_pos(screen(Point::new(b.x0, b.y0)), screen(Point::new(b.x1, b.y1))).expand(3.0);
            if painter.clip_rect().intersects(r) {
                let ring = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()];
                painter.extend(Shape::dashed_line(&ring, thin, 4.0, 3.0));
            }
        }
    }
    let pad = PAD / view.zoom;
    let frame = selection.frame(drawing);
    if let Some(frame) = frame {
        painter.add(Shape::closed_line(frame.corners(pad).map(screen).to_vec(), line));
    }
    // bigger handles on a frame that is big on screen
    let grow = frame.map_or(1.0, |f| f.grow(view.zoom)) as f32;
    let size = KNOB * grow;
    for (end, control) in selection.arms(drawing) {
        painter.line_segment([screen(end), screen(control)], Stroke::new(1.0, SEL.gamma_multiply(0.55)));
    }
    for (handle, at) in selection.handles(drawing, view.zoom) {
        let at = screen(at);
        match handle {
            Handle::Corner(_) => {
                let knob = egui::Rect::from_center_size(at, egui::Vec2::splat(size * 2.0));
                painter.rect_filled(knob, 1.0, Color32::WHITE);
                painter.rect_stroke(knob, 1.0, line, StrokeKind::Middle);
            }
            Handle::Side(_) => {
                painter.circle(at, size * 0.8, Color32::WHITE, line);
            }
            Handle::Turn => {
                if let Some(frame) = frame {
                    // a stalk from the handle towards the middle
                    let middle = screen(frame.rect.center());
                    painter.line_segment([at + (middle - at).normalized() * TURN_GAP as f32 * grow, at], line);
                }
                painter.circle(at, size, Color32::WHITE, line);
            }
            Handle::Node(node) => {
                // chosen in point mode
                let fill = if selection.point_chosen(drawing, node) { SEL } else { Color32::WHITE };
                painter.circle(at, KNOB, fill, line);
            }
            Handle::Control(node) => {
                let fill = if selection.point_chosen(drawing, node) { SEL } else { Color32::WHITE };
                painter.circle(at, KNOB * 0.65, fill, Stroke::new(1.0, SEL));
            }
            Handle::Mid(_) => {
                painter.circle_filled(at, KNOB * 0.75, SEL.gamma_multiply(0.45));
            }
        }
    }
    if let Some(area) = selection.marquee() {
        let r = egui::Rect::from_two_pos(screen(Point::new(area.x0, area.y0)), screen(Point::new(area.x1, area.y1)));
        painter.rect_filled(r, 0.0, SEL.gamma_multiply(0.1));
        painter.rect_stroke(r, 0.0, Stroke::new(1.0, SEL), StrokeKind::Middle);
    }
    guide_lines(painter, guides, screen);
}

/// Outline the shapes, by number, that a line end is attaching to.
pub fn targets(painter: &egui::Painter, origin: Pos2, view: View, drawing: &Document, ids: &[u64]) {
    let screen = |p: Point| {
        let q = view.affine() * p;
        origin + egui::vec2(q.x as f32, q.y as f32)
    };
    let pen = Stroke::new(2.0, SEL.gamma_multiply(0.7));
    for e in drawing.elements.iter().filter(|e| ids.contains(&e.id)) {
        let ring = links::outline(e, f64::from(TARGET) / view.zoom + e.margin()).into_iter().map(screen).collect();
        painter.add(Shape::closed_line(ring, pen));
    }
}

/// The eraser: its fading trail, and a ring where the pointer is.
pub fn eraser(painter: &egui::Painter, origin: Pos2, view: View, eraser: Option<&Eraser>, pointer: Option<Pos2>, now: f64, dark: bool) {
    let (ink, paper) = if dark { (Color32::WHITE, Color32::BLACK) } else { (Color32::BLACK, Color32::WHITE) };
    let screen = |p: Point| {
        let q = view.affine() * p;
        origin + egui::vec2(q.x as f32, q.y as f32)
    };
    for (from, to, width) in eraser.map(|e| e.trail(now)).unwrap_or_default() {
        painter.line_segment([screen(from), screen(to)], Stroke::new(width as f32, ink.gamma_multiply(0.2)));
    }
    if let Some(at) = pointer {
        painter.circle(at, RING, paper, Stroke::new(1.0, ink));
    }
}

/// The box being dragged to pick what to export.
pub fn area(painter: &egui::Painter, origin: Pos2, view: View, from: Point, to: Point) {
    let screen = |p: Point| {
        let q = view.affine() * p;
        origin + egui::vec2(q.x as f32, q.y as f32)
    };
    let r = egui::Rect::from_two_pos(screen(from), screen(to));
    painter.rect_filled(r, 0.0, SEL.gamma_multiply(0.1));
    painter.rect_stroke(r, 0.0, Stroke::new(1.5, SEL), StrokeKind::Middle);
}

/// The loop of the lasso, closed by a faint line back to its start.
pub fn lasso(painter: &egui::Painter, origin: Pos2, view: View, lasso: &Lasso) {
    let screen = |p: Point| {
        let q = view.affine() * p;
        origin + egui::vec2(q.x as f32, q.y as f32)
    };
    let line: Vec<Pos2> = lasso.points.iter().map(|&p| screen(p)).collect();
    if let [first, .., last] = line[..] {
        painter.line_segment([last, first], Stroke::new(1.0, SEL.gamma_multiply(0.4)));
    }
    painter.add(Shape::line(line, Stroke::new(1.5, SEL)));
}

/// The edges of a picture being cropped, with a square to drag at each corner and side.
pub fn crop(painter: &egui::Painter, origin: Pos2, view: View, e: &crate::doc::Element) {
    let (r, turn) = (e.rect(), view.affine() * e.turn());
    let screen = |x: f64, y: f64| {
        let q = turn * Point::new(x, y);
        origin + egui::vec2(q.x as f32, q.y as f32)
    };
    let corners = [screen(r.x0, r.y0), screen(r.x1, r.y0), screen(r.x1, r.y1), screen(r.x0, r.y1)];
    painter.add(Shape::closed_line(corners.to_vec(), Stroke::new(1.0, SEL)));
    // thick corners just outside the kept part, as Excalidraw marks a crop
    let zoom = view.zoom;
    let (out, arm) = (1.5 / zoom, 20.0 / zoom);
    let (wide, high) = (arm.min(r.width() / 2.0), arm.min(r.height() / 2.0));
    for (x, across) in [(r.x0 - out, wide), (r.x1 + out, -wide)] {
        for (y, down) in [(r.y0 - out, high), (r.y1 + out, -high)] {
            let bracket = vec![screen(x + across, y), screen(x, y), screen(x, y + down)];
            painter.add(Shape::line(bracket, Stroke::new(3.0, SEL)));
        }
    }
}

/// The laser's fading trail, and a dot where the pointer is if it is the tool.
pub fn laser(painter: &egui::Painter, origin: Pos2, view: View, laser: &Laser, pointer: Option<Pos2>, now: f64) {
    let red = Color32::from_rgb(255, 40, 40);
    let screen = |p: Point| {
        let q = view.affine() * p;
        origin + egui::vec2(q.x as f32, q.y as f32)
    };
    for (from, to, width) in laser.pieces(now) {
        painter.line_segment([screen(from), screen(to)], Stroke::new(width as f32, red));
        painter.circle_filled(screen(to), width as f32 / 2.0, red);
    }
    if let Some(at) = pointer {
        painter.circle_filled(at, 4.0, red);
    }
}

/// Lines through what is level, with crosses at the points; equal gaps with a bar at each edge.
fn guide_lines(painter: &egui::Painter, guides: &[Guide], screen: impl Fn(Point) -> Pos2) {
    let pen = Stroke::new(1.0, GUIDE);
    for guide in guides {
        match guide {
            Guide::Points(points) => {
                let (Some(&first), Some(&last)) = (points.first(), points.last()) else { continue };
                painter.line_segment([screen(first), screen(last)], pen);
                for &p in points {
                    let at = screen(p);
                    for arm in [egui::vec2(CROSS, CROSS), egui::vec2(CROSS, -CROSS)] {
                        painter.line_segment([at - arm, at + arm], pen);
                    }
                }
            }
            Guide::Gap(from, to) => {
                let (from, to) = (screen(*from), screen(*to));
                let side = (to - from).normalized().rot90() * BAR;
                painter.line_segment([from, to], pen);
                for end in [from, to] {
                    painter.line_segment([end - side, end + side], pen);
                }
            }
        }
    }
}
