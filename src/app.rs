use std::time::Instant;

use eframe::{egui, egui_wgpu::RenderState};
use vello_common::kurbo::{Affine, Vec2};

use crate::bench::{Bench, Kind, CANVAS};
use crate::canvas::Canvas;
use crate::shapes::{Content, Load};

pub struct App {
    canvas: Canvas,
    view: Affine,
    count: usize,
    heavy: bool,
    kind: Kind,
    continuous: bool,
    bench: Option<Bench>,
    /// Outcome of the last benchmark, shown in the status bar.
    note: String,
    last_frame: Instant,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        cc.egui_ctx.set_theme(egui::Theme::Light);
        Self {
            canvas: Canvas::default(),
            view: Affine::IDENTITY,
            count: 1_000,
            heavy: true,
            kind: Kind::Grow,
            continuous: false,
            bench: None,
            note: String::new(),
            last_frame: Instant::now(),
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let now = Instant::now();
        let interval = (now - self.last_frame).as_secs_f32() * 1000.0;
        self.last_frame = now;
        let running = self.bench.is_some();
        egui::Panel::top("bar").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.add_enabled_ui(!running, |ui| {
                    ui.label("Shapes");
                    for (n, name) in [(1_000, "1k"), (5_000, "5k"), (10_000, "10k"), (20_000, "20k"), (50_000, "50k")] {
                        if ui.selectable_label(self.count == n, name).on_hover_text("Number of test shapes").clicked() {
                            self.count = n;
                        }
                    }
                    ui.separator();
                    ui.label("Style");
                    if ui.selectable_label(!self.heavy, "Plain").on_hover_text("Solid fill, single outline").clicked() {
                        self.heavy = false;
                    }
                    if ui.selectable_label(self.heavy, "Heavy").on_hover_text("Hachure fill, double outline").clicked() {
                        self.heavy = true;
                    }
                    ui.separator();
                    ui.label("Renderer");
                    for kind in Kind::ALL {
                        let tip = match kind {
                            Kind::Gpu => "Paths prepared on the CPU",
                            Kind::Vello => "Paths prepared on the GPU",
                            Kind::Reuse => "Prepared on the GPU, shapes encoded once",
                            Kind::Grow => "Same, grows GPU buffers when a frame does not fit",
                        };
                        if ui.selectable_label(self.kind == kind, kind.name()).on_hover_text(tip).clicked() {
                            self.kind = kind;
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
                ui.separator();
                let run = egui::Button::new("Run benchmark");
                if ui.add_enabled(!running, run).on_hover_text("Redraw on a 4K canvas the cases compute vello used to leave blank, copy the report").clicked() {
                    match frame.wgpu_render_state() {
                        Some(rs) => {
                            self.bench = Some(Bench::new(gpu_line(rs)));
                            self.canvas.reset_growth();
                            self.note.clear();
                        }
                        None => self.note = "Benchmark not started: no graphics device".into(),
                    }
                }
                if ui.add_enabled(running, egui::Button::new("Stop")).on_hover_text("Cancel the benchmark").clicked() {
                    self.bench = None;
                    self.canvas.reset_growth();
                    self.note = "Benchmark stopped".into();
                }
            });
        });
        egui::Panel::bottom("status").show(ui, |ui| {
            let dt = ui.input(|i| i.unstable_dt) * 1000.0;
            let state = match &self.bench {
                Some(b) => {
                    let (current, total) = b.progress();
                    format!("Benchmark {current} of {total}: keep this window in front, do not touch it")
                }
                None => format!(
                    "Zoom {:.0} %   |   drawn {} of {}   |   canvas CPU {:.2} ms   |   frame interval {dt:.1} ms",
                    self.view.as_coeffs()[0] * 100.0,
                    self.canvas.times.shown,
                    self.canvas.total(),
                    self.canvas.times.cpu()
                ),
            };
            ui.label(state);
            if self.bench.is_none() && self.canvas.fallback {
                ui.label("Too big for compute vello: drawn with vello_gpu");
            }
            if !self.note.is_empty() {
                ui.label(&self.note);
            }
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
                // a running benchmark sets its own canvas, content and zoom and draws every frame
                let (size, kind, content, view, always) = match &self.bench {
                    Some(b) => {
                        let (kind, content, zoom) = b.case();
                        (CANVAS, kind, content, Affine::scale(zoom), true)
                    }
                    None => {
                        let content = Content { load: Load::Grid, count: self.count, heavy: self.heavy };
                        ((w, h), self.kind, content, Affine::scale(ppp) * self.view, self.continuous)
                    }
                };
                // clearing costs an upload, so a benchmark does it only on the frame it checks.
                // `Grow` keeps the old picture while its buffers grow.
                let clear = self.bench.as_ref().map_or(kind != Kind::Grow, |b| b.wants_pixels());
                let drawn = self.canvas.draw(rs, size, kind, view, content, always, self.bench.is_some(), clear);
                if let Some(id) = drawn {
                    let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
                    ui.painter().image(id, rect, uv, egui::Color32::WHITE);
                }
                if let Some(bench) = &mut self.bench {
                    let mut sample = self.canvas.times;
                    sample.interval = interval;
                    if drawn.is_some() {
                        if bench.wants_pixels() {
                            bench.set_pixels(self.canvas.pixels(rs));
                        }
                        let running_case = bench.progress().0;
                        if let Some(report) = bench.push(sample) {
                            let report = format!("{report}canvas {} x {} px\n", size.0, size.1);
                            ui.ctx().copy_text(report.clone());
                            self.note = save(&report);
                            self.bench = None;
                            self.canvas.reset_growth();
                            // one more frame, so the status bar and canvas leave the benchmark
                            ui.ctx().request_repaint();
                        } else if bench.progress().0 != running_case {
                            if !bench.keeps_buffers() {
                                self.canvas.reset_growth();
                            }
                            // keep the finished rows on disk, in case a heavier case ends the app
                            let saved = save(&bench.partial());
                            if saved.contains("failed") {
                                self.note = saved;
                            }
                        }
                    }
                }
            }
        });
        // an overflow answer is read by drawing one more frame
        if self.continuous || self.bench.is_some() || self.canvas.pending() {
            ui.ctx().request_repaint();
        }
    }
}

fn gpu_line(rs: &RenderState) -> String {
    let info = rs.adapter.get_info();
    format!(
        "rsdraw {} benchmark\nGPU: {} ({:?}, {:?}), driver {} {}",
        include_str!("../VERSION").trim(),
        info.name,
        info.device_type,
        info.backend,
        info.driver,
        info.driver_info
    )
}

/// Write the report next to the exe. Returns the line for the status bar.
fn save(report: &str) -> String {
    let written = std::env::current_exe().and_then(|exe| {
        let path = exe.with_file_name("benchmark.txt");
        std::fs::write(&path, report).map(|()| path)
    });
    match written {
        Ok(path) => format!("Report copied to clipboard and saved to {}", path.display()),
        Err(e) => format!("Report copied to clipboard. Saving benchmark.txt failed: {e}"),
    }
}
