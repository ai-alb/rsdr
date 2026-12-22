use eframe::egui;
use vello_common::kurbo::{Affine, Vec2};

use crate::canvas::Canvas;

pub struct App {
    canvas: Canvas,
    view: Affine,
    count: usize,
    continuous: bool,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        cc.egui_ctx.set_theme(egui::Theme::Light);
        Self { canvas: Canvas::default(), view: Affine::IDENTITY, count: 1_000, continuous: false }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        egui::Panel::top("bar").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label("Shapes");
                for (n, name) in [(1_000, "1k"), (10_000, "10k"), (50_000, "50k")] {
                    if ui.selectable_label(self.count == n, name).on_hover_text("Number of test shapes").clicked() {
                        self.count = n;
                    }
                }
                ui.separator();
                ui.label("Redraw");
                if ui.selectable_label(!self.continuous, "On change").on_hover_text("Draw only when the view changes").clicked() {
                    self.continuous = false;
                }
                if ui.selectable_label(self.continuous, "Always").on_hover_text("Draw every frame to measure speed").clicked() {
                    self.continuous = true;
                }
            });
        });
        egui::Panel::bottom("status").show(ui, |ui| {
            let dt = ui.input(|i| i.unstable_dt) * 1000.0;
            ui.label(format!(
                "Zoom {:.0} %   |   canvas CPU {:.2} ms   |   frame interval {dt:.1} ms",
                self.view.as_coeffs()[0] * 100.0,
                self.canvas.cpu_ms
            ));
        });
        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| {
            let (rect, resp) = ui.allocate_exact_size(ui.available_size(), egui::Sense::click_and_drag());
            let ppp = ui.ctx().pixels_per_point() as f64;
            let d = resp.drag_delta();
            self.view = Affine::translate(Vec2::new(d.x as f64, d.y as f64)) * self.view;
            if let Some(p) = resp.hover_pos() {
                let (zoom, scroll) = ui.input(|i| (i.zoom_delta() as f64, i.smooth_scroll_delta));
                let old = self.view.as_coeffs()[0];
                let factor = (old * zoom).clamp(0.1, 8.0) / old;
                let c = p - rect.min;
                let c = Vec2::new(c.x as f64, c.y as f64);
                self.view = Affine::translate(Vec2::new(scroll.x as f64, scroll.y as f64))
                    * Affine::translate(c)
                    * Affine::scale(factor)
                    * Affine::translate(-c)
                    * self.view;
            }
            if let Some(rs) = frame.wgpu_render_state() {
                let w = (rect.width() as f64 * ppp).round().clamp(1.0, 8192.0) as u16;
                let h = (rect.height() as f64 * ppp).round().clamp(1.0, 8192.0) as u16;
                let view = Affine::scale(ppp) * self.view;
                if let Some(id) = self.canvas.draw(rs, (w, h), view, self.count, self.continuous) {
                    let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
                    ui.painter().image(id, rect, uv, egui::Color32::WHITE);
                }
            }
        });
        if self.continuous {
            ui.ctx().request_repaint();
        }
    }
}
