use std::sync::mpsc::Receiver;
use std::sync::Arc;
use std::time::Instant;

use eframe::egui;
use vello_common::kurbo::{Affine, Point, Size, Vec2};

use crate::mode::Mode;
use crate::bindings::Keymap;
use crate::book::Book;
use crate::canvas::Canvas;
use crate::dnd::{self, Landed};
use crate::doc::{self, Document, Style};
use crate::editor::{self, Typing};
use crate::eraser::Eraser;
use crate::laser::Laser;
use crate::lasso::Lasso;
use crate::files::Files;
use crate::geom;
use crate::history::History;
use crate::link::LinkBox;
use crate::overlay;
use crate::select::Selection;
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
    /// Show the selected shapes. `true`: as large as they go, `false`: no larger than 100 %.
    Chosen(bool),
    /// Move the view by this many canvas widths and heights.
    Page(f64, f64),
}

/// The fields `input.rs` works on are shared with it.
pub struct App {
    pub(crate) canvas: Canvas,
    pub(crate) view: View,
    pub(crate) grid: bool,
    pub(crate) mode: Mode,
    /// The stats card was asked for.
    pub(crate) stats: bool,
    pub(crate) dark: bool,
    /// Cards show only while the pointer is at their side of the window.
    pub(crate) autohide: bool,
    pub(crate) minimap: bool,
    /// Drags snap to other shapes.
    pub(crate) snap: bool,
    /// Arrow and line ends attach to shapes.
    pub(crate) binding: bool,
    /// The line of hints under the tools shows.
    pub(crate) hints: bool,
    /// Which key does what.
    pub(crate) keymap: Keymap,
    pub(crate) chrome: Chrome,
    pub(crate) files: Files,
    /// What is dropped on the window arrives here; `None` if dropping could not be set up.
    pub(crate) drops: Option<Receiver<Landed>>,
    pub(crate) copied: crate::copy::Copied,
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
    pub(crate) link_box: LinkBox,
    pub(crate) search: Option<crate::search::Search>,
    /// The eraser drag under way.
    pub(crate) erasing: Option<Eraser>,
    /// The loop being dragged with the lasso.
    pub(crate) lasso: Option<Lasso>,
    /// The eyedropper, while a colour is being picked.
    pub(crate) picking: Option<crate::eyedrop::Picking>,
    /// The edge of a picture being cropped that is held.
    pub(crate) crop_grab: Option<crate::crop::Grab>,
    /// The box being dragged to pick what to export: where it started, and the pointer.
    pub(crate) area_drag: Option<(Point, Point)>,
    /// The box being dragged with the Text tool: where it started, and the pointer.
    pub(crate) text_drag: Option<(Point, Point)>,
    pub(crate) laser: Laser,
    /// The draft as it is shown; replaced only when the draft changes.
    pub(crate) shown_draft: Option<Arc<doc::Element>>,
    pub(crate) next_seed: u64,
    /// Flowchart boxes being added with Ctrl held.
    pub(crate) grown: Option<crate::flowchart::Pending>,
    last_frame: Instant,
    /// The canvas in screen points, as last shown.
    pub(crate) canvas_size: Size,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        crate::ui::widgets::set_style(&cc.egui_ctx);
        cc.egui_ctx.set_theme(egui::Theme::Dark);
        // Ctrl with plus, minus and 0 belong to the drawing, not to the size of the interface
        cc.egui_ctx.options_mut(|o| o.zoom_with_keyboard = false);
        // pictures put out by earlier runs: off the UI thread, the temporary folder may be slow
        std::thread::spawn(|| crate::dnd::out::sweep(None));
        let mut app = Self {
            canvas: Canvas::default(),
            view: View::default(),
            grid: false,
            mode: Mode::Edit,
            stats: false,
            dark: true,
            autohide: true,
            minimap: false,
            snap: true,
            binding: true,
            hints: true,
            keymap: Keymap::default(),
            chrome: Chrome::default(),
            files: Files::default(),
            drops: None,
            copied: Default::default(),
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
            link_box: LinkBox::default(),
            search: None,
            erasing: None,
            lasso: None,
            picking: None,
            crop_grab: None,
            area_drag: None,
            text_drag: None,
            laser: Laser::default(),
            shown_draft: None,
            next_seed: 1,
            grown: None,
            last_frame: Instant::now(),
            canvas_size: Size::new(1280.0, 800.0),
        };
        editor::add_fonts(&cc.egui_ctx, None);
        let ctx = cc.egui_ctx.clone();
        app.canvas.pictures.wake_with(move || ctx.request_repaint());
        app.open_at_start(&cc.egui_ctx);
        let ctx = cc.egui_ctx.clone();
        match dnd::watch(cc, move || ctx.request_repaint()) {
            Ok(drops) => app.drops = Some(drops),
            Err(e) => app.files.note = format!("Dropping into the window is off: {e}"),
        }
        app
    }
}

impl eframe::App for App {
    fn on_exit(&mut self) {
        self.close();
    }

    /// `Tab` switches auto-hide. It is taken before `egui` sees it and moves the keyboard focus.
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        if ctx.text_edit_focused() || self.chrome.covered() {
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
        // what the bars show; they are built before the mouse is handled
        let shown = (self.revision, self.selection.len(), self.tool, self.view.zoom);
        self.typing_pressed_outside(ui.ctx());
        self.chrome.interval = interval;
        let mut command = self.keys(ui.ctx());
        // before the canvas, so a zoom button works in this frame
        if let Some(asked) = self.cards(ui.ctx()) {
            command = Some(asked);
        }
        let mut canvas_rect = egui::Rect::NOTHING;
        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| {
            let (rect, resp) = ui.allocate_exact_size(ui.available_size(), egui::Sense::click_and_drag());
            canvas_rect = rect;
            let ppp = ui.ctx().pixels_per_point() as f64;
            let size = Size::new(rect.width().into(), rect.height().into());
            self.canvas_size = size;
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
            if let Some(rs) = frame.wgpu_render_state() {
                let w = (rect.width() as f64 * ppp).round().clamp(1.0, 8192.0) as u16;
                let h = (rect.height() as f64 * ppp).round().clamp(1.0, 8192.0) as u16;
                let view = Affine::scale(ppp) * self.view.affine();
                let grid = self.grid.then_some(ppp);
                let draft = self.shown_draft.as_ref();
                let shown_drawing = self.shown_drawing();
                let drawn = self.canvas.draw(rs, (w, h), view, self.revision, &shown_drawing, draft, grid, self.dark);
                if let Some(id) = drawn {
                    let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
                    ui.painter().image(id, rect, uv, egui::Color32::WHITE);
                }
                if let Some(wait) = self.canvas.wait() {
                    ui.ctx().request_repaint_after(wait);
                }
                let guides = self.draft.as_ref().map_or_else(|| self.selection.guides(), Draft::guides);
                if let Tool::Crop(id) = self.tool {
                    if let Some(e) = self.drawing.elements.iter().find(|e| e.id == id) {
                        overlay::crop(&ui.painter_at(rect), rect.min, self.view, e);
                    }
                } else {
                    overlay::paint(&ui.painter_at(rect), rect.min, self.view, &self.selection, &self.drawing, guides);
                }
                let attaching: Vec<u64> = match &self.shown_draft {
                    Some(draft) => draft.bind.iter().flatten().map(|b| b.id).collect(),
                    None => self.selection.attaching(&self.drawing),
                };
                overlay::targets(&ui.painter_at(rect), rect.min, self.view, &self.drawing, &attaching);
                self.link_marks(&ui.painter_at(rect), rect.min, resp.hover_pos());
                self.pick_sample(&ui.painter_at(rect));
                let moving_view = resp.dragged_by(egui::PointerButton::Middle) || resp.dragged_by(egui::PointerButton::Secondary) || ui.input(|i| i.key_down(egui::Key::Space));
                if let Some(lasso) = &self.lasso {
                    overlay::lasso(&ui.painter_at(rect), rect.min, self.view, lasso);
                }
                if let Some((from, to)) = self.area_drag.or(self.text_drag) {
                    overlay::area(&ui.painter_at(rect), rect.min, self.view, from, to);
                }
                let now = ui.input(|i| i.time);
                let trail = self.laser.age(now);
                let dot = resp.hover_pos().filter(|_| self.tool == Tool::Laser && !moving_view);
                overlay::laser(&ui.painter_at(rect), rect.min, self.view, &self.laser, dot, now);
                // the trail goes on fading while the pointer rests
                if trail {
                    ui.ctx().request_repaint();
                }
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
        });
        self.text_box(ui.ctx(), canvas_rect);
        self.take_drops(ui.ctx(), canvas_rect.min);
        self.take_arrivals();
        self.link_popup(ui.ctx(), canvas_rect.min);
        self.search_box(ui.ctx());
        self.take_copied_picture(ui.ctx());
        self.palette_window(ui.ctx());
        self.library_window(ui.ctx());
        self.export_window(ui.ctx());
        self.help_window(ui.ctx());
        self.font_window(ui.ctx());
        self.reencode_window(ui.ctx());
        self.converted();
        self.autosave();
        self.file_dialogs(ui.ctx(), frame);
        // an overflow answer is read by drawing one more frame
        // a message set after the cards were built needs one more frame to show
        if self.canvas.pending() || self.files.note != self.files.seen || shown != (self.revision, self.selection.len(), self.tool, self.view.zoom) {
            ui.ctx().request_repaint();
        }
    }
}

impl App {
    pub(crate) fn set_dark(&mut self, ctx: &egui::Context, dark: bool) {
        self.dark = dark;
        ctx.set_theme(if dark { egui::Theme::Dark } else { egui::Theme::Light });
    }

    /// `size`: the canvas in screen points. Zoom steps keep its centre in place.
    pub(crate) fn apply(&mut self, command: Command, size: Size) {
        let centre = Point::new(size.width / 2.0, size.height / 2.0);
        match command {
            Command::ZoomIn => self.view.zoom_to(centre, self.view.zoom * ZOOM_STEP),
            Command::ZoomOut => self.view.zoom_to(centre, self.view.zoom / ZOOM_STEP),
            Command::Actual => self.view.zoom_to(centre, 1.0),
            Command::Fit => self.view = View::fit(self.canvas.bounds(), size),
            Command::Page(x, y) => self.view.pan(Vec2::new(x * size.width, y * size.height)),
            Command::Chosen(fill) => {
                let area = self.selection.elements(&self.drawing).map(|e| geom::bounds(e)).reduce(|a, b| a.union(b));
                match area {
                    Some(area) => self.view = View::fit_within(Some(area), size, if fill { f64::MAX } else { 1.0 }),
                    None => self.files.note = "Zoom to selection: select something first".into(),
                }
            }
        }
    }
}
