//! What the minimap card holds.

use eframe::egui::{self, pos2, vec2, Stroke, StrokeKind};
use vello_common::kurbo::{Point, Rect, Size};

use super::widgets;
use crate::app::App;
use crate::geom;
use crate::minimap::Map;

const SIZE: egui::Vec2 = vec2(200.0, 140.0);

/// Kept between frames: the boxes of the shapes, and the map held still during a drag.
#[derive(Default)]
pub(crate) struct MiniMap {
    boxes: Vec<Rect>,
    all: Option<Rect>,
    /// The `revision` the boxes were made at.
    made: Option<usize>,
    held: Option<Map>,
}

impl App {
    pub(crate) fn minimap_card(&mut self, ui: &mut egui::Ui) {
        ui.set_width(SIZE.x);
        ui.horizontal(|ui| {
            ui.strong("Minimap");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if widgets::close(ui, "Hide the minimap").clicked() {
                    self.minimap = false;
                }
            });
        });
        let cache = &mut self.chrome.map;
        if cache.made != Some(self.revision) {
            cache.boxes = self.drawing.elements.iter().map(|e| geom::bounds(e)).collect();
            cache.all = cache.boxes.iter().copied().reduce(|a, b| a.union(b));
            cache.made = Some(self.revision);
        }
        let (rect, resp) = ui.allocate_exact_size(SIZE, egui::Sense::click_and_drag());
        // the canvas fills the window
        let screen = ui.ctx().content_rect().size();
        let (width, height) = (f64::from(screen.x), f64::from(screen.y));
        let seen = self.view.affine().inverse().transform_rect_bbox(Rect::new(0.0, 0.0, width, height));
        let map = cache.held.unwrap_or_else(|| Map::fit(cache.all, seen, Size::new(SIZE.x.into(), SIZE.y.into())));

        let on = |p: Point| {
            let p = map.place(p);
            rect.min + vec2(p.x as f32, p.y as f32)
        };
        let painter = ui.painter_at(rect);
        let grey = ui.visuals().weak_text_color();
        for b in &cache.boxes {
            // a shape too small to see still gets a dot
            let (a, z) = (on(Point::new(b.x0, b.y0)), on(Point::new(b.x1, b.y1)));
            let shape = egui::Rect::from_min_max(a, pos2(z.x.max(a.x + 1.5), z.y.max(a.y + 1.5)));
            painter.rect_filled(shape, 0.0, grey.gamma_multiply(0.6));
        }
        let outline = egui::Rect::from_min_max(on(Point::new(seen.x0, seen.y0)), on(Point::new(seen.x1, seen.y1)));
        let ink = widgets::accent(ui.visuals().dark_mode).1;
        painter.rect_stroke(outline, 2.0, Stroke::new(1.5, ink), StrokeKind::Inside);

        let pressed = resp.clicked() || resp.is_pointer_button_down_on();
        if let Some(p) = resp.interact_pointer_pos().filter(|_| pressed) {
            let at = p - rect.min;
            let to = map.drawing(Point::new(at.x.into(), at.y.into()));
            self.view.offset = vello_common::kurbo::Vec2::new(width / 2.0, height / 2.0) - to.to_vec2() * self.view.zoom;
        }
        // the map stays as it was at the press, or it would slide away under the pointer
        cache.held = resp.is_pointer_button_down_on().then_some(map);
        resp.on_hover_text("Click or drag to move the view");
    }
}
