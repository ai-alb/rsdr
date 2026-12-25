//! Tool icons taken from Excalidraw (`components/icons.tsx`): SVG path data on a 24 x 24 grid.

use eframe::egui::{self, Color32, Pos2, Rect, Shape, Stroke};
use vello_common::kurbo::{self, Affine, BezPath, PathEl};

pub const NOTE: &[&str] = &[
    "M6 4h12a2 2 0 0 1 2 2v9l-5 5h-9a2 2 0 0 1 -2 -2v-12a2 2 0 0 1 2 -2z",
    "M14 20v-4a2 2 0 0 1 2 -2h4",
    "M8 9h8",
    "M8 13h5",
];
pub const BUCKET: &[&str] = &[
    "M5 16l1.465 1.638a2 2 0 1 1 -3.015 .099l1.55 -1.737z",
    "M13.737 9.737c2.299 -2.3 3.23 -5.095 2.081 -6.245c-1.15 -1.15 -3.945 -.217 -6.244 2.082c-2.3 2.299 -3.231 5.095 -2.082 6.244c1.15 1.15 3.946 .218 6.245 -2.081z",
    "M7.492 11.818c.362 .362 .768 .676 1.208 .934l6.895 4.047c1.078 .557 2.255 -.075 3.692 -1.512c1.437 -1.437 2.07 -2.614 1.512 -3.692c-.372 -.718 -1.72 -3.017 -4.047 -6.895a6.015 6.015 0 0 0 -.934 -1.208",
];

/// Excalidraw's help mark. Its dot is drawn a little long so it shows at small sizes.
pub const HELP: &[&str] = &[
    "M12 12m-9 0a9 9 0 1 0 18 0a9 9 0 1 0 -18 0",
    "M12 16.6l0 .8",
    "M12 13.5a1.5 1.5 0 0 1 1 -1.5a2.6 2.6 0 1 0 -3 -4",
];
pub const AUTO_SHAPE: &[&str] = &[
    "M3 9.5a6.5 6.5 0 1 0 13 0a6.5 6.5 0 1 0 -13 0",
    "M10 12a2 2 0 0 1 2 -2h7a2 2 0 0 1 2 2v7a2 2 0 0 1 -2 2h-7a2 2 0 0 1 -2 -2l0 -7",
];
pub const LASSO: &[&str] = &[
    "M4.028 13.252c-.657 -.972 -1.028 -2.078 -1.028 -3.252c0 -3.866 4.03 -7 9 -7s9 3.134 9 7s-4.03 7 -9 7c-1.913 0 -3.686 -.464 -5.144 -1.255",
    "M5 15m-2 0a2 2 0 1 0 4 0a2 2 0 1 0 -4 0",
    "M5 17c0 1.42 .316 2.805 1 4",
];
/// On a 20 x 20 grid, lying a quarter turn back.
const LASER: &[&str] = &[
    "m9.644 13.69 7.774-7.773a2.357 2.357 0 0 0-3.334-3.334l-7.773 7.774L8 12l1.643 1.69Z",
    "m13.25 3.417 3.333 3.333M10 10l2-2M5 15l3-3M2.156 17.894l1-1M5.453 19.029l-.144-1.407M2.377 11.887l.866 1.118M8.354 17.273l-1.194-.758M.953 14.652l1.408.13",
];

/// Draw the paths in the square `rect`.
pub fn paint(painter: &egui::Painter, rect: Rect, paths: &[&str], color: Color32) {
    paint_on(painter, rect, paths, color, 24.0, Affine::IDENTITY);
}

pub fn paint_laser(painter: &egui::Painter, rect: Rect, color: Color32) {
    let quarter = Affine::rotate_about(std::f64::consts::FRAC_PI_2, kurbo::Point::new(10.0, 10.0));
    paint_on(painter, rect, LASER, color, 20.0, quarter);
}

/// The lasso: its loop dashed, the knot and the tail whole.
pub fn paint_lasso(painter: &egui::Painter, rect: Rect, color: Color32) {
    let unit = rect.width() / 24.0;
    let stroke = Stroke::new(1.4, color);
    let [first, rest @ ..] = LASSO else { return };
    let Ok(path) = BezPath::from_svg(first) else { return };
    let mut line: Vec<Pos2> = Vec::new();
    kurbo::flatten(path, 0.05, |el| {
        if let PathEl::MoveTo(p) | PathEl::LineTo(p) = el {
            line.push(rect.min + egui::vec2(p.x as f32, p.y as f32) * unit);
        }
    });
    painter.extend(Shape::dashed_line(&line, stroke, 3.6 * unit, 2.8 * unit));
    paint(painter, rect, rest, color);
}

/// Paths on a square grid of side `grid`, moved by `turn` first.
pub(super) fn paint_on(painter: &egui::Painter, rect: Rect, paths: &[&str], color: Color32, grid: f32, turn: Affine) {
    let unit = rect.width() / grid;
    let at = |p: kurbo::Point| rect.min + egui::vec2(p.x as f32, p.y as f32) * unit;
    let stroke = Stroke::new(1.4, color);
    for data in paths {
        let Ok(mut path) = BezPath::from_svg(data) else { continue };
        path.apply_affine(turn);
        let mut line: Vec<Pos2> = Vec::new();
        kurbo::flatten(path, 0.05, |el| match el {
            PathEl::MoveTo(p) => {
                if line.len() > 1 {
                    painter.add(Shape::line(std::mem::take(&mut line), stroke));
                }
                line.clear();
                line.push(at(p));
            }
            PathEl::LineTo(p) => line.push(at(p)),
            PathEl::ClosePath => {
                if let Some(&first) = line.first() {
                    line.push(first);
                }
            }
            _ => {}
        });
        if line.len() > 1 {
            painter.add(Shape::line(line, stroke));
        }
    }
}
