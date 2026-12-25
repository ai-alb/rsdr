//! The export window: what the picture will look like, what goes into it, and the three kinds of
//! file. The preview is drawn off the UI thread.

use std::sync::mpsc::{self, Receiver, TryRecvError};

use eframe::egui::{self, pos2, vec2, Color32, Rect, Sense, Stroke, StrokeKind};

use super::glyphs::Glyph;
use super::sheet::{self, part};
use super::widgets::{self, colors};
use crate::app::App;
use crate::area::Area;
use crate::files::{self, Ask};
use crate::picture;
use crate::png::{self, Preview};
use crate::theme;
use crate::tools::Tool;

/// The largest preview, in points.
const VIEW: egui::Vec2 = vec2(412.0, 354.0);
/// Width of the column of settings.
const SIDE: f32 = 264.0;
const GAP: f32 = 24.0;

/// What a preview was made from: it is made again when any of this changes.
#[derive(Clone, Copy, PartialEq)]
struct Key {
    revision: usize,
    area: Area,
    clear: bool,
    dark: bool,
}

/// What a file size was measured for.
#[derive(Clone, Copy, PartialEq)]
struct SizeKey {
    look: Key,
    file: u8,
    embed: bool,
    scale: u8,
}

/// The export window while it is open.
#[derive(Default)]
pub(crate) struct Window {
    key: Option<Key>,
    coming: Option<Receiver<Result<Preview, String>>>,
    shown: Option<Result<(egui::TextureHandle, [f64; 2]), String>>,
    sizing: Option<(SizeKey, Receiver<Option<usize>>)>,
    /// The bytes of the file as last measured; `None` if it could not be made.
    sized: Option<(SizeKey, Option<usize>)>,
}

/// The kind of file the window saves.
fn kind_of(file: u8) -> Ask {
    match file {
        0 => Ask::Png,
        1 => Ask::Svg,
        _ => Ask::Word,
    }
}

impl App {
    /// Open the window, with whatever was being typed or dragged finished first.
    pub(crate) fn open_export(&mut self) {
        if self.typing.is_some() {
            self.finish_typing();
        }
        self.finish_gesture();
        if self.tool == Tool::ExportArea {
            self.leave_area();
        }
        self.chrome.menu = false;
        // as in Excalidraw: with something selected, that is what is exported at first
        self.files.choice.area = if self.selection.is_empty() { Area::Drawing } else { Area::Selected };
        self.reopen_export();
    }

    /// Show the window with its settings as they are.
    pub(crate) fn reopen_export(&mut self) {
        self.chrome.export = Some(Window::default());
    }

    /// `Selected` with nothing selected.
    fn nothing_chosen(&self) -> bool {
        self.files.choice.area == Area::Selected && self.selection.is_empty()
    }

    /// Start a new preview if what goes into the picture changed, and take one that is ready.
    fn preview(&mut self, ctx: &egui::Context, window: &mut Window) {
        let choice = self.files.choice;
        let key = Key { revision: self.revision, area: choice.area, clear: choice.clear, dark: choice.dark };
        if window.key != Some(key) {
            window.key = Some(key);
            window.shown = None;
            let (elements, area) = self.export_parts(choice.area);
            let box_of = (VIEW * ctx.pixels_per_point()).round();
            let (done, coming) = mpsc::channel();
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                // a broken picture must end as a message, not as silence
                let made = crate::picture::caught(|| png::preview(&elements, area, choice.clear, choice.dark, f64::from(box_of.x), f64::from(box_of.y)))
                    .unwrap_or_else(|_| Err("the picture could not be drawn".into()));
                // nobody is listening if the window was closed
                let _ = done.send(made);
                ctx.request_repaint();
            });
            window.coming = Some(coming);
        }
        if let Some(made) = window.coming.as_ref().and_then(|r| r.try_recv().ok()) {
            window.coming = None;
            window.shown = Some(made.map(|p| {
                let image = egui::ColorImage::from_rgba_premultiplied([p.width.into(), p.height.into()], &p.rgba);
                (ctx.load_texture("export-preview", image, egui::TextureOptions::LINEAR), p.around)
            }));
        }
    }

    /// The settings as they are now, once a preview of them was asked for.
    fn size_key(&self, window: &Window) -> Option<SizeKey> {
        let choice = self.files.choice;
        // the scale changes a PNG only
        let scale = if choice.file == 0 { choice.scale } else { 1 };
        window.key.map(|look| SizeKey { look, file: choice.file, embed: choice.embed, scale })
    }

    /// Make the file off the UI thread to learn its size: one at a time, as a big PNG takes much memory.
    fn measure(&mut self, ctx: &egui::Context, window: &mut Window) {
        if let Some((key, coming)) = window.sizing.take() {
            match coming.try_recv() {
                Ok(bytes) => window.sized = Some((key, bytes)),
                Err(TryRecvError::Empty) => window.sizing = Some((key, coming)),
                Err(TryRecvError::Disconnected) => window.sized = Some((key, None)),
            }
        }
        let Some(key) = self.size_key(window) else { return };
        let choice = self.files.choice;
        if self.nothing_chosen() || window.sizing.is_some() || window.sized.is_some_and(|(of, _)| of == key) {
            return;
        }
        let (elements, area) = self.export_parts(choice.area);
        let (done, coming) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let bytes = files::file_bytes(&elements, area, choice, kind_of(choice.file)).ok().map(|(bytes, _)| bytes.len());
            // nobody is listening if the window was closed
            let _ = done.send(bytes);
            ctx.request_repaint();
        });
        window.sizing = Some((key, coming));
    }

    /// Once a frame, over everything else.
    pub(crate) fn export_window(&mut self, ctx: &egui::Context) {
        let Some(mut window) = self.chrome.export.take() else { return };
        self.preview(ctx, &mut window);
        self.measure(ctx, &mut window);
        let dark = self.dark;
        let screen = ctx.content_rect();
        // the preview gives way first in a small window
        let wide = (screen.width() - SIDE - GAP - 96.0).clamp(160.0, VIEW.x);
        let high = (screen.height() - 160.0).clamp(160.0, VIEW.y);
        let mut close = false;
        let mut ask = None;
        let mut copy = false;
        let mut pick = false;
        let frame = sheet::frame(dark, egui::Margin::symmetric(24, 20));
        let modal = egui::Modal::new(egui::Id::unique("export")).frame(frame).show(ctx, |ui| {
            let p = colors(dark);
            let width = wide + GAP + SIDE;
            ui.set_width(width);
            ui.spacing_mut().item_spacing = vec2(0.0, 12.0);
            let (top, _) = ui.allocate_exact_size(vec2(width, 32.0), Sense::hover());
            ui.painter().text(top.left_center(), egui::Align2::LEFT_CENTER, "Export image", egui::FontId::proportional(20.0), p.accent);
            let cross = Rect::from_min_size(pos2(top.right() - 32.0, top.top()), vec2(32.0, 32.0));
            ui.painter().rect_filled(cross, 8.0, p.button);
            close |= widgets::cross_at(ui, cross, "Close (Esc)").clicked();
            let (body, _) = ui.allocate_exact_size(vec2(width, (high + 26.0).max(376.0)), Sense::hover());

            let left = Rect::from_min_size(body.min, vec2(wide, high));
            let caption = self.preview_box(ui, left, &window);
            ui.painter().text(pos2(left.center().x, body.bottom()), egui::Align2::CENTER_BOTTOM, caption, egui::FontId::proportional(12.0), p.faint);

            let right = Rect::from_min_max(pos2(body.right() - SIDE, body.top()), body.max);
            ui.scope_builder(egui::UiBuilder::new().max_rect(right), |ui| {
                ui.set_width(SIDE);
                ui.spacing_mut().item_spacing = vec2(0.0, 8.0);
                let out = &mut self.files.choice;
                let files = [part("PNG", "A picture of pixels"), part("SVG", "A vector picture that looks the same everywhere"), part("Word", "A small SVG with real text, to insert into Word")];
                if let Some(i) = sheet::switch(ui, "File type", usize::from(out.file.min(2)), files) {
                    out.file = i as u8;
                }
                let all = part("Drawing", "The whole drawing");
                let chosen = part("Selected", "Only the selected shapes; one frame alone: what is inside its edges");
                let boxed = part("Pick\u{2026}", "Drag a box on the canvas: what is inside it, cut at its edges");
                if !self.selection.is_empty() {
                    let at = match out.area {
                        Area::Drawing => 0,
                        Area::Selected => 1,
                        Area::Picked(_) => 2,
                    };
                    match sheet::switch(ui, "Area", at, [all, chosen, boxed]) {
                        Some(0) => out.area = Area::Drawing,
                        Some(1) => out.area = Area::Selected,
                        Some(_) => pick = true,
                        None => {}
                    }
                } else {
                    let at = usize::from(matches!(out.area, Area::Picked(_)));
                    match sheet::switch(ui, "Area", at, [all, boxed]) {
                        Some(0) => out.area = Area::Drawing,
                        Some(_) => pick = true,
                        None => {}
                    }
                }
                let behind = [part("Off", "See-through background"), part("On", "On a background")];
                if let Some(i) = sheet::switch(ui, "Background", usize::from(!out.clear), behind) {
                    out.clear = i == 0;
                }
                let colours = [part("Off", "Colours on white"), part("On", "Colours as on the dark canvas")];
                if let Some(i) = sheet::switch(ui, "Dark mode", usize::from(out.dark), colours) {
                    out.dark = i == 1;
                }
                let inside = [part("Off", "A picture only"), part("On", "The shapes go inside the file: drop or open it here to edit them again")];
                if let Some(i) = sheet::switch(ui, "Embed drawing", usize::from(out.embed), inside) {
                    out.embed = i == 1;
                }
                if out.file == 0 {
                    let sizes = [part("1x", "At the drawing's size"), part("2x", "At twice the drawing's size"), part("3x", "At three times the drawing's size")];
                    if let Some(i) = sheet::switch(ui, "Scale", usize::from(out.scale.clamp(1, 3)) - 1, sizes) {
                        out.scale = i as u8 + 1;
                    }
                }
                let (kind, save, clip) = match out.file {
                    0 => (Ask::Png, "Save PNG", "Put the picture on the clipboard (without the drawing inside)"),
                    1 => (Ask::Svg, "Save SVG", "Put the SVG code on the clipboard"),
                    _ => (Ask::Word, "Save SVG for Word", "Put the SVG code on the clipboard"),
                };
                // the buttons stand at the bottom of the column
                ui.add_space((ui.available_height() - 2.0 * 40.0 - 8.0).max(0.0));
                let any = !self.nothing_chosen();
                ui.add_enabled_ui(any, |ui| {
                    if sheet::big(ui, Glyph::Open, save, true, "Save to a file").clicked() {
                        ask = Some(kind);
                    }
                    copy = sheet::big(ui, Glyph::Picture, "Copy to clipboard", false, clip).clicked();
                });
            });
        });
        close |= modal.should_close();
        if pick {
            self.set_tool(Tool::ExportArea);
            ctx.request_repaint();
        } else if copy {
            self.copy_export(ctx);
        } else if let Some(kind) = ask {
            // the window goes, so that the outcome can be seen
            self.files.ask = Some(kind);
            ctx.request_repaint();
        } else if !close {
            self.chrome.export = Some(window);
        }
    }

    /// What the window shows, on the clipboard: a picture, or the code of an SVG.
    fn copy_export(&mut self, ctx: &egui::Context) {
        let choice = self.files.choice;
        let (elements, area) = self.export_parts(choice.area);
        if choice.file == 0 {
            self.copy_parts(ctx, elements, area);
            return;
        }
        self.copy_svg(ctx, elements, area, choice.file == 2);
    }

    /// The selection, on the clipboard as the code of an SVG.
    pub(crate) fn copy_as_svg(&mut self, ctx: &egui::Context) {
        if self.busy() {
            return;
        }
        let (elements, area) = self.export_parts(Area::Selected);
        self.copy_svg(ctx, elements, area, false);
    }

    /// `word`: as `SVG for Word`. Colours, background and embedding as last chosen for export.
    fn copy_svg(&mut self, ctx: &egui::Context, elements: std::sync::Arc<Vec<std::sync::Arc<crate::doc::Element>>>, area: Option<vello_common::kurbo::Rect>, word: bool) {
        let choice = self.files.choice;
        // the embedded drawing is cleaned as for a saved file
        let made = crate::svg::write(&elements, area, word, choice.clear, choice.dark).and_then(|text| {
            if !choice.embed {
                return Ok((text, 0));
            }
            let (shapes, stills) = crate::embed::clean(&elements)?;
            Ok((crate::embed::svg(text, &crate::format::write(&shapes)), stills))
        });
        match made {
            Ok((text, stills)) => {
                ctx.copy_text(text);
                let kind = if word { files::Ask::Word } else { files::Ask::Svg };
                let more = files::still_inside(&elements, area.is_some(), choice.embed, kind);
                let still = if stills > 0 { format!("; animations too large to cut, first frame only: {stills}") } else { String::new() };
                self.files.note = format!("SVG code copied{still}{more}");
            }
            Err(e) => self.files.note = format!("Not copied: {e}"),
        }
    }

    /// The preview in `area`. Returns the line that goes under it.
    fn preview_box(&self, ui: &mut egui::Ui, area: Rect, window: &Window) -> String {
        let choice = self.files.choice;
        let p = colors(self.dark);
        let painter = ui.painter_at(area);
        let [r, g, b] = theme::background(choice.dark);
        painter.rect_filled(area, 10.0, if choice.clear { p.button } else { Color32::from_rgb(r, g, b) });
        if choice.clear {
            // squares show what is see-through
            const STEP: f32 = 12.0;
            let inside = area.shrink(10.0);
            for x in 0..(inside.width() / STEP) as usize {
                for y in 0..(inside.height() / STEP) as usize {
                    if (x + y) % 2 == 0 {
                        let at = inside.min + vec2(x as f32, y as f32) * STEP;
                        painter.rect_filled(Rect::from_min_size(at, egui::Vec2::splat(STEP)), 0.0, Color32::from_gray(150));
                    }
                }
            }
        }
        let name = self.book.sheet(self.book.current).map_or("", |s| &*s.name);
        let empty = self.nothing_chosen();
        let message = |text: &str| {
            let ink = if choice.clear { p.text } else { Color32::from_gray(110) };
            painter.text(area.center(), egui::Align2::CENTER_CENTER, text, egui::FontId::proportional(13.0), ink);
        };
        let caption = match &window.shown {
            _ if empty => {
                message("Nothing is selected");
                name.to_owned()
            }
            Some(Ok((texture, around))) => {
                let size = texture.resolution_vec2() / ui.ctx().pixels_per_point();
                let room = area.shrink(10.0);
                let size = size * (room.width() / size.x).min(room.height() / size.y).min(1.0);
                let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                painter.image(texture.id(), Rect::from_center_size(area.center(), size), whole, Color32::WHITE);
                let (w, h) = png::size_of(*around, f64::from(choice.scale));
                let bytes = window.sized.filter(|&(of, _)| self.size_key(window) == Some(of)).and_then(|(_, bytes)| bytes);
                let bytes = bytes.map_or_else(String::new, |n| format!(" \u{b7} {}", picture::size_text(n)));
                format!("{name} \u{b7} {w} \u{d7} {h} px{bytes}")
            }
            Some(Err(e)) => {
                message(e);
                name.to_owned()
            }
            None => {
                message("Drawing the preview\u{2026}");
                name.to_owned()
            }
        };
        painter.rect_stroke(area, 10.0, Stroke::new(1.0, p.line), StrokeKind::Inside);
        caption
    }
}
