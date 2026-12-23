use std::time::Instant;

use eframe::{egui, egui_wgpu::RenderState};
use vello_common::kurbo::{Affine, Point, Size, Vec2};

use crate::bench::{Bench, Kind, CANVAS};
use crate::canvas::Canvas;
use crate::shapes::{Content, Load};
use crate::view::View;

/// Step of one press of a zoom button or key.
const ZOOM_STEP: f64 = 1.2;

/// A view change asked for by a button or key.
#[derive(Clone, Copy)]
enum Command {
    ZoomIn,
    ZoomOut,
    Actual,
    Fit,
}

pub struct App {
    canvas: Canvas,
    view: View,
    grid: bool,
    dark: bool,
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
        cc.egui_ctx.set_theme(egui::Theme::Dark);
        // Ctrl with plus, minus and 0 belong to the drawing, not to the size of the interface
        cc.egui_ctx.options_mut(|o| o.zoom_with_keyboard = false);
        Self {
            canvas: Canvas::default(),
            view: View::default(),
            grid: false,
            dark: true,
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
        let mut command = if running { None } else { self.keys(ui.ctx()) };
        egui::Panel::bottom("view").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.add_enabled_ui(!running, |ui| {
                    for (what, name, tip) in [
                        (Command::ZoomOut, "-", "Zoom out (-)"),
                        (Command::ZoomIn, "+", "Zoom in (+)"),
                        (Command::Actual, "100 %", "Actual size (Z or Ctrl+0)"),
                        (Command::Fit, "Fit", "Zoom to fit the drawing (Shift+1)"),
                    ] {
                        if ui.button(name).on_hover_text(tip).clicked() {
                            command = Some(what);
                        }
                    }
                    ui.separator();
                    ui.label("Grid");
                    if ui.selectable_label(self.grid, "Show").on_hover_text("Show the grid (G)").clicked() {
                        self.grid = true;
                    }
                    if ui.selectable_label(!self.grid, "Hide").on_hover_text("Hide the grid (G)").clicked() {
                        self.grid = false;
                    }
                    ui.separator();
                    ui.label("Theme");
                    if ui.selectable_label(self.dark, "Dark").on_hover_text("Dark interface and canvas").clicked() {
                        self.dark = true;
                        ui.ctx().set_theme(egui::Theme::Dark);
                    }
                    if ui.selectable_label(!self.dark, "Light").on_hover_text("Light interface and canvas").clicked() {
                        self.dark = false;
                        ui.ctx().set_theme(egui::Theme::Light);
                    }
                });
            });
            let dt = ui.input(|i| i.unstable_dt) * 1000.0;
            let state = match &self.bench {
                Some(b) => {
                    let (current, total) = b.progress();
                    format!("Benchmark {current} of {total}: keep this window in front, do not touch it")
                }
                None => format!(
                    "Zoom {:.0} %   |   drawn {} of {}   |   canvas CPU {:.2} ms   |   frame interval {dt:.1} ms",
                    self.view.zoom * 100.0,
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
            if !running {
                let size = Size::new(rect.width().into(), rect.height().into());
                if let Some(command) = command {
                    self.apply(command, size);
                }
                let d = resp.drag_delta();
                self.view.pan(Vec2::new(d.x.into(), d.y.into()));
                if resp.dragged() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                }
                if let Some(p) = resp.hover_pos() {
                    let (zoom, scroll) = ui.input(|i| (f64::from(i.zoom_delta()), i.smooth_scroll_delta));
                    let at = p - rect.min;
                    self.view.zoom_to(Point::new(at.x.into(), at.y.into()), self.view.zoom * zoom);
                    self.view.pan(Vec2::new(scroll.x.into(), scroll.y.into()));
                }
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
                        ((w, h), self.kind, content, Affine::scale(ppp) * self.view.affine(), self.continuous)
                    }
                };
                // clearing costs an upload, so a benchmark does it only on the frame it checks.
                // `Grow` keeps the old picture while its buffers grow.
                let clear = self.bench.as_ref().map_or(kind != Kind::Grow, |b| b.wants_pixels());
                let grid = (self.bench.is_none() && self.grid).then_some(ppp);
                // the benchmark stays light, so its numbers compare with earlier reports
                let dark = self.bench.is_none() && self.dark;
                let drawn = self.canvas.draw(rs, size, kind, view, content, grid, dark, always, self.bench.is_some(), clear);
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

impl App {
    /// View keys. Returns the zoom or fit asked for.
    fn keys(&mut self, ctx: &egui::Context) -> Option<Command> {
        ctx.input(|i| {
            let ctrl = i.modifiers.command;
            let shift = i.modifiers.shift;
            if !ctrl && i.key_pressed(egui::Key::G) {
                self.grid = !self.grid;
            }
            if i.key_pressed(egui::Key::Minus) {
                Some(Command::ZoomOut)
            } else if i.key_pressed(egui::Key::Plus) || i.key_pressed(egui::Key::Equals) {
                Some(Command::ZoomIn)
            } else if (!ctrl && i.key_pressed(egui::Key::Z)) || (ctrl && i.key_pressed(egui::Key::Num0)) {
                Some(Command::Actual)
            } else if i.key_pressed(egui::Key::Exclamationmark) || (shift && i.key_pressed(egui::Key::Num1)) {
                Some(Command::Fit)
            } else {
                None
            }
        })
    }

    /// `size`: the canvas in screen points. Zoom steps keep its centre in place.
    fn apply(&mut self, command: Command, size: Size) {
        let centre = Point::new(size.width / 2.0, size.height / 2.0);
        match command {
            Command::ZoomIn => self.view.zoom_to(centre, self.view.zoom * ZOOM_STEP),
            Command::ZoomOut => self.view.zoom_to(centre, self.view.zoom / ZOOM_STEP),
            Command::Actual => self.view.zoom_to(centre, 1.0),
            Command::Fit => self.view = View::fit(self.canvas.bounds(), size),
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
