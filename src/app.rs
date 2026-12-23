use std::sync::Arc;
use std::time::Instant;

use eframe::{egui, egui_wgpu::RenderState};
use vello_common::kurbo::{Affine, Point, Size, Vec2};

use crate::bench::{Bench, CANVAS};
use crate::book::Book;
use crate::canvas::Canvas;
use crate::doc::{self, Document, Style};
use crate::editor::{self, Typing};
use crate::eraser::Eraser;
use crate::files::Files;
use crate::history::History;
use crate::overlay;
use crate::select::Selection;
use crate::shapes::{Content, Load};
use crate::tabs::Tabs;
use crate::tools::{Draft, Tool};
use crate::ui::bars::Chrome;
use crate::view::View;

/// Step of one press of a zoom button or key.
const ZOOM_STEP: f64 = 1.2;

/// A view change asked for by a button or key.
#[derive(Clone, Copy)]
pub(crate) enum Command {
    ZoomIn,
    ZoomOut,
    Actual,
    Fit,
}

/// The fields `input.rs` works on are shared with it.
pub struct App {
    pub(crate) canvas: Canvas,
    pub(crate) view: View,
    pub(crate) grid: bool,
    pub(crate) dark: bool,
    /// Cards show only while the pointer is at their side of the window.
    pub(crate) autohide: bool,
    pub(crate) minimap: bool,
    /// Drags snap to other shapes.
    pub(crate) snap: bool,
    pub(crate) chrome: Chrome,
    pub(crate) files: Files,
    /// All drawings. The shown one is worked on in `drawing` and `view`; its entry here lags.
    pub(crate) book: Book,
    pub(crate) tabs: Tabs,
    /// The shown drawing.
    pub(crate) drawing: Document,
    /// Goes up with every change to what is drawn.
    pub(crate) revision: usize,
    pub(crate) tool: Tool,
    /// Stay with a drawing tool after a shape instead of going back to Select.
    pub(crate) keep_tool: bool,
    pub(crate) selection: Selection,
    pub(crate) history: History,
    /// Used for new shapes.
    pub(crate) style: Style,
    pub(crate) draft: Option<Draft>,
    /// The text being typed.
    pub(crate) typing: Option<Typing>,
    /// The eraser drag under way.
    pub(crate) erasing: Option<Eraser>,
    /// The draft as it is shown; replaced only when the draft changes.
    pub(crate) shown_draft: Option<Arc<doc::Element>>,
    pub(crate) next_seed: u64,
    pub(crate) bench: Option<Bench>,
    /// Outcome of the last benchmark, shown in the status card.
    pub(crate) note: String,
    last_frame: Instant,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        crate::ui::widgets::set_style(&cc.egui_ctx);
        cc.egui_ctx.set_theme(egui::Theme::Dark);
        // Ctrl with plus, minus and 0 belong to the drawing, not to the size of the interface
        cc.egui_ctx.options_mut(|o| o.zoom_with_keyboard = false);
        let mut app = Self {
            canvas: Canvas::default(),
            view: View::default(),
            grid: false,
            dark: true,
            autohide: true,
            minimap: false,
            snap: true,
            chrome: Chrome::default(),
            files: Files::default(),
            book: Book::default(),
            tabs: Tabs::default(),
            drawing: Document::default(),
            revision: 0,
            tool: Tool::Select,
            keep_tool: false,
            selection: Selection::default(),
            history: History::default(),
            style: Style::default(),
            draft: None,
            typing: None,
            erasing: None,
            shown_draft: None,
            next_seed: 1,
            bench: None,
            note: String::new(),
            last_frame: Instant::now(),
        };
        editor::add_fonts(&cc.egui_ctx);
        app.open_at_start(&cc.egui_ctx);
        app
    }
}

impl eframe::App for App {
    fn on_exit(&mut self) {
        self.close();
    }

    /// `Tab` switches auto-hide. It is taken before `egui` sees it and moves the keyboard focus.
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        if ctx.text_edit_focused() {
            return;
        }
        raw.events.retain(|event| match event {
            egui::Event::Key { key: egui::Key::Tab, pressed, repeat, modifiers, .. } if !modifiers.any() => {
                if *pressed && !*repeat {
                    self.chrome.tab = true;
                }
                false
            }
            _ => true,
        });
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let now = Instant::now();
        let interval = (now - self.last_frame).as_secs_f32() * 1000.0;
        self.last_frame = now;
        let running = self.bench.is_some();
        // what the bars show; they are built before the mouse is handled
        let shown = (self.revision, self.selection.len(), self.tool);
        self.typing_pressed_outside(ui.ctx());
        self.chrome.interval = interval;
        let mut command = if running { None } else { self.keys(ui.ctx()) };
        // before the canvas, so a zoom button works in this frame
        if let Some(asked) = self.cards(ui.ctx(), frame.wgpu_render_state(), running) {
            command = Some(asked);
        }
        // a benchmark started just now must not be handed this frame's mouse or keys
        let running = running || self.bench.is_some();
        let mut canvas_rect = egui::Rect::NOTHING;
        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| {
            let (rect, resp) = ui.allocate_exact_size(ui.available_size(), egui::Sense::click_and_drag());
            canvas_rect = rect;
            let ppp = ui.ctx().pixels_per_point() as f64;
            if !running {
                let size = Size::new(rect.width().into(), rect.height().into());
                if let Some(command) = command {
                    self.apply(command, size);
                }
                // a press on the canvas closes the menu
                if self.chrome.menu && resp.contains_pointer() && ui.input(|i| i.pointer.any_pressed()) {
                    self.chrome.menu = false;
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
                let shown_drawing = self.shown_drawing();
                let drawn = self.canvas.draw(rs, size, view, content, &shown_drawing, draft, grid, dark, self.bench.is_some(), clear);
                if let Some(id) = drawn {
                    let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
                    ui.painter().image(id, rect, uv, egui::Color32::WHITE);
                }
                if self.bench.is_none() {
                    let guides = self.draft.as_ref().map_or_else(|| self.selection.guides(), Draft::guides);
                    overlay::paint(&ui.painter_at(rect), rect.min, self.view, &self.selection, &self.drawing, guides);
                    let attaching: Vec<u64> = match &self.shown_draft {
                        Some(draft) => draft.bind.iter().flatten().map(|b| b.id).collect(),
                        None => self.selection.attaching(&self.drawing),
                    };
                    overlay::targets(&ui.painter_at(rect), rect.min, self.view, &self.drawing, &attaching);
                    let moving_view = resp.dragged_by(egui::PointerButton::Middle) || resp.dragged_by(egui::PointerButton::Secondary) || ui.input(|i| i.key_down(egui::Key::Space));
                    if self.tool == Tool::Erase && !moving_view {
                        let now = ui.input(|i| i.time);
                        let pointer = resp.hover_pos().or_else(|| resp.interact_pointer_pos());
                        overlay::eraser(&ui.painter_at(rect), rect.min, self.view, self.erasing.as_ref(), pointer, now, self.dark);
                        // the trail goes on fading while the pointer rests
                        if self.erasing.is_some() {
                            ui.ctx().request_repaint();
                        }
                    }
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
        if !running {
            self.text_box(ui.ctx(), canvas_rect);
        }
        self.autosave();
        self.file_dialogs(ui.ctx(), frame);
        // an overflow answer is read by drawing one more frame
        if self.bench.is_some() || self.canvas.pending() || shown != (self.revision, self.selection.len(), self.tool) {
            ui.ctx().request_repaint();
        }
    }
}

impl App {
    pub(crate) fn set_dark(&mut self, ctx: &egui::Context, dark: bool) {
        self.dark = dark;
        ctx.set_theme(if dark { egui::Theme::Dark } else { egui::Theme::Light });
    }

    pub(crate) fn start_benchmark(&mut self, rs: Option<&RenderState>) {
        match rs {
            Some(rs) => {
                self.finish_typing();
                self.finish_gesture();
                self.bench = Some(Bench::new(gpu_line(rs)));
                self.canvas.reset_growth();
                self.note.clear();
            }
            None => self.note = "Benchmark not started: no graphics device".into(),
        }
    }

    pub(crate) fn stop_benchmark(&mut self) {
        self.bench = None;
        self.canvas.reset_growth();
        self.note = "Benchmark stopped".into();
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
