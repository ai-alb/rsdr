use std::sync::Arc;
use std::time::Instant;

use eframe::{egui, egui_wgpu::RenderState};
use vello_common::kurbo::{Affine, Point, Size, Vec2};

use crate::bench::{Bench, CANVAS};
use crate::canvas::Canvas;
use crate::doc::{self, Document, Fill, Look, Shape, Style};
use crate::shapes::{Content, Load};
use crate::tools::{Draft, Tool};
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
    drawing: Document,
    /// Goes up with every change to what is drawn.
    revision: usize,
    tool: Tool,
    /// Used for new shapes.
    style: Style,
    draft: Option<Draft>,
    /// The draft as it is shown; replaced only when the draft changes.
    shown_draft: Option<Arc<doc::Element>>,
    next_seed: u64,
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
            drawing: Document::default(),
            revision: 0,
            tool: Tool::Hand,
            style: Style::default(),
            draft: None,
            shown_draft: None,
            next_seed: 1,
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
                    ui.label("Tool");
                    for (tool, name, tip) in [
                        (Tool::Hand, "Hand", "Drag to move the view (H)"),
                        (Tool::Draw(Shape::Rectangle), "Rectangle", "Drag to draw, Shift for a square (R or 2)"),
                        (Tool::Draw(Shape::Diamond), "Diamond", "Drag to draw, Shift for equal sides (D or 3)"),
                        (Tool::Draw(Shape::Ellipse), "Ellipse", "Drag to draw, Shift for a circle (O or 4)"),
                        (Tool::Draw(Shape::Arrow), "Arrow", "Drag to draw, Shift for 15 degree steps (A or 5)"),
                        (Tool::Draw(Shape::Line), "Line", "Drag to draw, Shift for 15 degree steps (L or 6)"),
                    ] {
                        if ui.selectable_label(self.tool == tool, name).on_hover_text(tip).clicked() {
                            self.tool = tool;
                        }
                    }
                    ui.separator();
                    ui.label("Look");
                    for (look, name, tip) in [
                        (Look::Clean, "Clean", "New shapes have straight, exact outlines"),
                        (Look::Sketch, "Sketch", "New shapes look hand-drawn"),
                        (Look::Rough, "Rough", "New shapes look loosely hand-drawn"),
                    ] {
                        if ui.selectable_label(self.style.look == look, name).on_hover_text(tip).clicked() {
                            self.style.look = look;
                        }
                    }
                    ui.separator();
                    ui.label("Fill");
                    for (fill, name, tip) in [
                        (Fill::None, "None", "New shapes are not filled"),
                        (Fill::Hatch, "Hatch", "New shapes are filled with slanted lines"),
                        (Fill::Solid, "Solid", "New shapes are filled with one colour"),
                    ] {
                        if ui.selectable_label(self.style.fill == fill, name).on_hover_text(tip).clicked() {
                            self.style.fill = fill;
                        }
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
                self.pointer(ui, &resp, rect.min);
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
                // a running benchmark sets its own canvas, content and zoom
                let (size, content, view) = match &self.bench {
                    Some(b) => {
                        let (content, zoom) = b.case();
                        (CANVAS, content, Affine::scale(zoom))
                    }
                    None => {
                        let content = Content { load: Load::Drawing, count: self.revision, heavy: false };
                        ((w, h), content, Affine::scale(ppp) * self.view.affine())
                    }
                };
                // clearing costs an upload, so a benchmark does it only on the frame it checks
                let clear = self.bench.as_ref().is_some_and(|b| b.wants_pixels());
                let grid = (self.bench.is_none() && self.grid).then_some(ppp);
                // the benchmark stays light, so its numbers compare with earlier reports
                let dark = self.bench.is_none() && self.dark;
                let draft = self.shown_draft.as_ref();
                let drawn = self.canvas.draw(rs, size, view, content, &self.drawing, draft, grid, dark, self.bench.is_some(), clear);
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
        if self.bench.is_some() || self.canvas.pending() {
            ui.ctx().request_repaint();
        }
    }
}

impl App {
    /// Mouse on the canvas, whose top left corner is at `origin`: draw with the left button,
    /// or move the view (Hand, Space, middle or right button).
    fn pointer(&mut self, ui: &egui::Ui, resp: &egui::Response, origin: egui::Pos2) {
        let view = self.view;
        let to_drawing = |p: egui::Pos2| {
            let at = p - origin;
            view.affine().inverse() * Point::new(at.x.into(), at.y.into())
        };
        let (space, shift, escape, down, pressed_at, at) = ui.input(|i| {
            let p = &i.pointer;
            (i.key_down(egui::Key::Space), i.modifiers.shift, i.key_pressed(egui::Key::Escape), p.primary_down(), p.press_origin(), p.latest_pos())
        });
        if let Tool::Draw(shape) = self.tool {
            if !space && resp.drag_started_by(egui::PointerButton::Primary) {
                // the drag starts where the button went down, not where the movement was noticed
                if let Some(p) = pressed_at.or(at) {
                    self.draft = Some(Draft::new(shape, self.style, self.next_seed, to_drawing(p)));
                    self.next_seed += 1;
                }
            }
        }
        if escape {
            self.draft = None;
        }
        if let Some(draft) = &mut self.draft {
            if let Some(p) = at {
                draft.drag(to_drawing(p), shift);
            }
            // also ends the shape if the release itself was never seen (window lost the mouse)
            if !down {
                if draft.is_meant(view.zoom) {
                    self.drawing.add(draft.element().clone());
                    self.revision += 1;
                }
                self.draft = None;
            }
        }
        if self.draft.as_ref().map(Draft::element) != self.shown_draft.as_deref() {
            self.shown_draft = self.draft.as_ref().map(|d| Arc::new(d.element().clone()));
            self.revision += 1;
        }

        let drawing_tool = self.tool != Tool::Hand && !space;
        let panning = resp.dragged_by(egui::PointerButton::Middle)
            || resp.dragged_by(egui::PointerButton::Secondary)
            || (!drawing_tool && self.draft.is_none() && resp.dragged_by(egui::PointerButton::Primary));
        if panning {
            let d = resp.drag_delta();
            self.view.pan(Vec2::new(d.x.into(), d.y.into()));
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        } else if resp.hovered() {
            ui.ctx().set_cursor_icon(if drawing_tool { egui::CursorIcon::Crosshair } else { egui::CursorIcon::Grab });
        }
    }

    /// View and tool keys. Returns the zoom or fit asked for.
    fn keys(&mut self, ctx: &egui::Context) -> Option<Command> {
        ctx.input(|i| {
            let ctrl = i.modifiers.command;
            let shift = i.modifiers.shift;
            if !ctrl && i.key_pressed(egui::Key::G) {
                self.grid = !self.grid;
            }
            if !ctrl && !shift {
                for (key, number, tool) in [
                    (egui::Key::H, None, Tool::Hand),
                    (egui::Key::R, Some(egui::Key::Num2), Tool::Draw(Shape::Rectangle)),
                    (egui::Key::D, Some(egui::Key::Num3), Tool::Draw(Shape::Diamond)),
                    (egui::Key::O, Some(egui::Key::Num4), Tool::Draw(Shape::Ellipse)),
                    (egui::Key::A, Some(egui::Key::Num5), Tool::Draw(Shape::Arrow)),
                    (egui::Key::L, Some(egui::Key::Num6), Tool::Draw(Shape::Line)),
                ] {
                    if i.key_pressed(key) || number.is_some_and(|n| i.key_pressed(n)) {
                        self.tool = tool;
                    }
                }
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
