//! Tool icons taken from Excalidraw (`components/icons.tsx`): SVG path data on a 24 x 24 grid.

use eframe::egui::{self, Color32, Pos2, Rect, Shape, Stroke};
use vello_common::kurbo::{self, BezPath, PathEl};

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

/// Draw the paths in the square `rect`.
pub fn paint(painter: &egui::Painter, rect: Rect, paths: &[&str], color: Color32) {
    let unit = rect.width() / 24.0;
    let at = |p: kurbo::Point| rect.min + egui::vec2(p.x as f32, p.y as f32) * unit;
    let stroke = Stroke::new(1.4, color);
    for data in paths {
        let Ok(path) = BezPath::from_svg(data) else { continue };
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
