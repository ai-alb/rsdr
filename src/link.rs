//! Links on shapes: the box over the selected shape, the mark on the canvas, opening in the
//! browser. Laid out as Excalidraw does it (`Hyperlink.tsx`).

use crate::mode::Mode;
use crate::bindings::Act;
use std::sync::Arc;

use eframe::egui::{self, pos2, vec2, Align2, Color32, Pos2, Rect, Stroke, StrokeKind};
use vello_common::kurbo::{Point, Vec2};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows_core::{HSTRING, PCWSTR};

use crate::app::App;
use crate::doc::Element;
use crate::geom;
use crate::links;
use crate::tools::Tool;
use crate::ui::icons::Icon;
use crate::ui::symbols;
use crate::ui::widgets::{self, BUTTON};

/// The longest address that can be typed.
const MOST: usize = 2000;
/// The mark: its size, how far out of the shape's top right corner it sits (clear of the
/// resize handle there), in screen points.
const RADIUS: f32 = 8.0;
const OUT: f32 = 18.0;
/// The box: the width inside it, how far above the shape it floats, and how long it stays once
/// the pointer has left both.
const WIDTH: f32 = 370.0;
const ABOVE: f32 = 43.0;
const AWAY: f64 = 0.5;
/// The width of the button that links to a shape.
const TO_SHAPE_WIDTH: f32 = BUTTON;
/// How near an outline a press picks a shape to link to, in screen points.
const PICK: f64 = 6.0;
/// The part of the canvas a shape may fill when a link leads to it.
const ROOM: f64 = 0.8;

/// The link box over the selected shape.
#[derive(Default)]
pub(crate) struct LinkBox {
    /// The shape the box is for.
    id: Option<u64>,
    text: String,
    /// Typed, not yet put on the shape.
    dirty: bool,
    /// `Ctrl+K` or the side panel's button asked for the address to be typed.
    focus: bool,
    /// The address is being typed.
    pub(crate) editing: bool,
    /// The cursor is still to go into the address.
    grab: bool,
    /// The next press on a shape links to it.
    pub(crate) picking: bool,
    /// The pointer left: the box is gone until the shape is selected again.
    hidden: bool,
    /// Since when the pointer has been away.
    away: Option<f64>,
}

fn field() -> egui::Id {
    egui::Id::unique("link-box")
}

/// What to hand to Windows for a typed link. Only web and mail addresses: a link may come from
/// an imported file, and must never start a program or open a file.
pub(crate) fn target(link: &str) -> Option<String> {
    let link = link.trim();
    if link.is_empty() || link.contains('\\') || link.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return None;
    }
    let lower = link.to_ascii_lowercase();
    if ["http://", "https://", "mailto:"].iter().any(|s| lower.starts_with(s)) {
        return Some(link.to_string());
    }
    // no scheme: a host such as `example.com` or `example.com:8080/page`
    let host = link.split(['/', '?', '#']).next().unwrap_or_default();
    let (name, port) = host.split_once(':').map_or((host, None), |(n, p)| (n, Some(p)));
    let plain = name.contains('.') && !name.starts_with('.') && port.is_none_or(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()));
    plain.then(|| format!("https://{link}"))
}

impl App {
    /// The shape selected alone.
    pub(crate) fn sole(&self) -> Option<&Arc<Element>> {
        let mut chosen = self.selection.elements(&self.drawing);
        match (chosen.next(), chosen.next()) {
            (Some(e), None) => Some(e),
            _ => None,
        }
    }

    /// Put what was typed on its shape, as one undo step. Waits while a drag is under way.
    pub(crate) fn settle_link(&mut self) {
        if !self.link_box.dirty || self.busy() {
            return;
        }
        self.link_box.dirty = false;
        let link = self.link_box.text.trim().to_string();
        let Some(i) = self.drawing.elements.iter().position(|e| Some(e.id) == self.link_box.id) else { return };
        if self.drawing.elements[i].link == link {
            return;
        }
        let before = self.drawing.elements.clone();
        let elements = Arc::make_mut(&mut self.drawing.elements);
        Arc::make_mut(&mut elements[i]).link = link;
        self.history.record(before, &self.drawing.elements);
        self.revision += 1;
    }

    pub(crate) fn ask_link(&mut self) {
        if self.sole().is_some() {
            self.link_box.focus = true;
            self.chrome.menu = false;
        } else {
            self.files.note = "Link: select one shape first".into();
        }
    }

    /// `Esc` in the address: keep what was typed and show it.
    pub(crate) fn end_link_edit(&mut self) {
        self.link_box.editing = false;
        self.settle_link();
    }

    /// A press while a shape to link to is being chosen. A press on nothing gives up.
    pub(crate) fn pick_link(&mut self, at: Point) {
        self.link_box.picking = false;
        let from = self.link_box.id;
        let reach = PICK / self.view.zoom;
        let others = || self.drawing.elements.iter().rev().filter(|e| Some(e.id) != from);
        // an outline under the pointer first, else a box the pointer is in
        let found = others().find(|e| geom::hit(e, at, reach)).or_else(|| others().find(|e| !e.shape.is_line() && geom::bounds(e).contains(at)));
        let Some(to) = found.map(|e| e.id) else { return };
        self.link_box.text = links::to_shape(to);
        self.link_box.dirty = true;
        self.link_box.hidden = false;
        self.settle_link();
    }

    /// Show a shape (a link leads to it, or the search found it) in the middle, and select it.
    pub(crate) fn go_to(&mut self, id: u64) {
        let Some((area, locked)) = self.drawing.elements.iter().find(|e| e.id == id).map(|e| (geom::bounds(e), e.locked)) else {
            self.files.note = "That shape is not in this drawing".into();
            return;
        };
        let size = self.canvas_size;
        let fits = |side: f64, taken: f64| side * ROOM / taken.max(1.0);
        // the zoom stays, unless the shape would not fit
        let zoom = self.view.zoom.min(fits(size.width, area.width())).min(fits(size.height, area.height()));
        self.view.zoom_to(Point::ZERO, zoom);
        self.view.offset = Vec2::new(size.width / 2.0, size.height / 2.0) - area.center().to_vec2() * self.view.zoom;
        if !locked {
            self.selection.choose([id]);
        }
    }

    /// Where the shape is on screen.
    fn on_screen(&self, e: &Element, origin: Pos2) -> Rect {
        let area = e.extent();
        let to_screen = self.view.affine() * e.turn();
        let mut around = Rect::NOTHING;
        for (x, y) in [(area.x0, area.y0), (area.x1, area.y0), (area.x1, area.y1), (area.x0, area.y1)] {
            let p = to_screen * Point::new(x, y);
            around.extend_with(origin + vec2(p.x as f32, p.y as f32));
        }
        around
    }

    /// Once a frame: the box over the selected shape. It shows for a shape with a link, and when
    /// one is to be typed. `origin`: the canvas's corner in the window.
    pub(crate) fn link_popup(&mut self, ctx: &egui::Context, origin: Pos2) {
        if self.mode == Mode::View {
            return;
        }
        // typed text whose box was left goes on its shape
        let chosen = self.sole().map(|e| e.id);
        if self.link_box.dirty && (chosen != self.link_box.id || !ctx.memory(|m| m.has_focus(field()))) {
            self.settle_link();
            ctx.request_repaint();
            if self.link_box.dirty {
                return;
            }
        }
        let Some((id, link, shape)) = self.sole().map(|e| (e.id, e.link.clone(), self.on_screen(e, origin))) else {
            self.link_box = LinkBox::default();
            return;
        };
        if self.link_box.id != Some(id) {
            self.link_box = LinkBox { id: Some(id), focus: self.link_box.focus, ..LinkBox::default() };
        }
        if self.link_box.focus {
            self.link_box.focus = false;
            self.link_box.editing = true;
            self.link_box.grab = true;
            self.link_box.hidden = false;
            self.link_box.picking = false;
            // a link to a shape is not an address to edit
            self.link_box.text = if links::target_id(&link).is_some() { String::new() } else { link.clone() };
        }
        // undo and redo change it under the box
        if !self.link_box.editing {
            self.link_box.text.clone_from(&link);
        }
        let pointer = ctx.input(|i| i.pointer.hover_pos());
        if pointer.is_some_and(|p| !link.is_empty() && self.over_mark(p, origin)) {
            self.link_box.hidden = false;
        }
        let wanted = self.link_box.editing || (!link.is_empty() && !self.link_box.hidden);
        // out of the way while the shape is dragged, or something else is open
        if !wanted || self.link_box.picking || self.busy() || self.typing.is_some() || self.chrome.menu || self.chrome.export.is_some() || egui::Popup::is_any_open(ctx) {
            return;
        }
        // under the shape when there is no room over it
        let over = shape.top() - ABOVE - 50.0 > ctx.content_rect().top() + 56.0;
        let (pivot, at) = if over { (Align2::CENTER_BOTTOM, pos2(shape.center().x, shape.top() - ABOVE)) } else { (Align2::CENTER_TOP, pos2(shape.center().x, shape.bottom() + 16.0)) };
        let dark = self.dark;
        let shown = egui::Area::new(egui::Id::unique("link-popup")).order(egui::Order::Middle).pivot(pivot).fixed_pos(at).show(ctx, |ui| {
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
            widgets::frame(dark, 5.0).show(ui, |ui| self.link_row(ui, &link));
        });
        // gone a moment after the pointer leaves the shape and the box
        let keep = shown.response.rect.union(shape).expand(15.0);
        let (now, moving) = ctx.input(|i| (i.time, i.pointer.is_moving()));
        if self.link_box.editing || pointer.is_none_or(|p| keep.contains(p)) {
            self.link_box.away = None;
        } else if moving || self.link_box.away.is_some() {
            let since = *self.link_box.away.get_or_insert(now);
            if now - since >= AWAY {
                self.link_box.hidden = true;
                self.link_box.away = None;
                ctx.request_repaint();
            } else {
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(AWAY - (now - since)));
            }
        }
    }

    /// The address, or the place to type it, then the buttons to change and remove it.
    fn link_row(&mut self, ui: &mut egui::Ui, link: &str) {
        let accent = widgets::colors(self.dark).accent;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let room = vec2(WIDTH - 2.0 * (BUTTON + 4.0) - TO_SHAPE_WIDTH - 4.0, BUTTON);
            ui.allocate_ui_with_layout(room, egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.set_min_size(room);
                ui.add_space(8.0);
                if self.link_box.editing {
                    let edit = ui.add(egui::TextEdit::singleline(&mut self.link_box.text).id(field()).frame(egui::Frame::NONE).hint_text("Type or paste your link here").desired_width(room.x - 16.0).char_limit(MOST));
                    if edit.changed() {
                        self.link_box.dirty = true;
                    }
                    if self.link_box.grab {
                        edit.request_focus();
                        self.link_box.grab = !edit.has_focus();
                    } else if edit.lost_focus() {
                        self.end_link_edit();
                    }
                } else if link.is_empty() {
                    ui.weak("No link is set");
                } else {
                    let (shown, tip) = if links::target_id(link).is_some() {
                        ("Linked shape".to_string(), "Go to it".to_string())
                    } else {
                        (short(link, 32), format!("Open {link}"))
                    };
                    let words = egui::RichText::new(shown).size(13.0).color(accent).underline();
                    if ui.add(egui::Button::new(words).frame(false)).on_hover_text(tip).clicked() {
                        self.open_link(link);
                    }
                }
            });
            // always there: a button that came and went with the typing would lose its click
            if widgets::button(ui, Icon::Drawn(symbols::TARGET), false, "Link to another shape: press this, then the shape").clicked() {
                self.settle_link();
                self.link_box.editing = false;
                self.link_box.picking = true;
                self.set_tool(Tool::Select);
                ui.ctx().request_repaint();
            }
            if !self.link_box.editing && widgets::button(ui, Icon::Pen, false, &self.keymap.tip("Change the link", Act::Link)).clicked() {
                self.ask_link();
                ui.ctx().request_repaint();
            }
            if !link.is_empty() && widgets::button(ui, Icon::Delete, false, "Remove the link").clicked() {
                self.link_box.text.clear();
                self.link_box.dirty = true;
                self.end_link_edit();
            }
        });
    }

    fn open_link(&mut self, link: &str) {
        if let Some(id) = links::target_id(link) {
            self.go_to(id);
            return;
        }
        let Some(address) = target(link) else {
            self.files.note = "Only web and mail links can be opened".into();
            return;
        };
        // SAFETY: the strings live through the call, which copies what it keeps
        let result = unsafe { ShellExecuteW(None, &HSTRING::from("open"), &HSTRING::from(address), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL) };
        // 32 or less is an error code
        if result.0 as usize <= 32 {
            self.files.note = "Windows could not open the link".into();
        }
    }

    /// Where the mark of a linked shape is, on screen.
    fn mark_at(&self, e: &Element, origin: Pos2) -> Pos2 {
        let area = e.extent();
        let corner = self.view.affine() * (e.turn() * Point::new(area.x1, area.y0));
        origin + vec2(corner.x as f32 + OUT, corner.y as f32 - OUT)
    }

    /// The topmost linked shape whose mark is under `at`.
    fn marked(&self, at: Pos2, origin: Pos2) -> Option<&Arc<Element>> {
        self.drawing.elements.iter().rev().find(|e| !e.link.is_empty() && self.mark_at(e, origin).distance(at) <= RADIUS + 2.0)
    }

    pub(crate) fn over_mark(&self, at: Pos2, origin: Pos2) -> bool {
        self.marked(at, origin).is_some()
    }

    /// A press at `at`: open the link whose mark is there. `false`: no mark there.
    pub(crate) fn press_mark(&mut self, at: Pos2, origin: Pos2) -> bool {
        let Some(link) = self.marked(at, origin).map(|e| e.link.clone()) else { return false };
        self.open_link(&link);
        true
    }

    /// The marks of all linked shapes, and the address of the one pointed at.
    pub(crate) fn link_marks(&self, painter: &egui::Painter, origin: Pos2, pointer: Option<Pos2>) {
        for e in self.drawing.elements.iter().filter(|e| !e.link.is_empty()) {
            let at = self.mark_at(e, origin);
            if !painter.clip_rect().expand(RADIUS).contains(at) {
                continue;
            }
            let paint = widgets::colors(self.dark);
            let back = Rect::from_center_size(at, egui::Vec2::splat(2.0 * RADIUS));
            painter.rect_filled(back, 4.0, paint.card);
            painter.rect_stroke(back, 4.0, Stroke::new(1.0, paint.line), StrokeKind::Inside);
            let pen = Stroke::new(1.5, paint.accent);
            let line = |points: &[(f32, f32)]| painter.line(points.iter().map(|&(x, y)| at + vec2(x, y)).collect(), pen);
            line(&[(-1.0, -3.0), (-4.0, -3.0), (-4.0, 4.0), (3.0, 4.0), (3.0, 1.0)]);
            line(&[(-0.5, 0.5), (4.0, -4.0)]);
            line(&[(1.0, -4.0), (4.0, -4.0), (4.0, -1.0)]);
        }
        let Some(pointer) = pointer else { return };
        if let Some(e) = self.marked(pointer, origin) {
            let shown = if links::target_id(&e.link).is_some() { "Linked shape".to_string() } else { short(&e.link, 80) };
            let text = painter.layout_no_wrap(shown, egui::FontId::proportional(12.0), Color32::WHITE);
            let place = egui::Rect::from_min_size(pointer + vec2(12.0, 14.0), text.size());
            painter.rect_filled(place.expand(5.0), 4.0, Color32::from_black_alpha(220));
            painter.galley(place.min, text, Color32::WHITE);
        }
    }
}

/// The first `most` letters of an address.
fn short(link: &str, most: usize) -> String {
    let mut shown: String = link.chars().take(most).collect();
    if shown.len() < link.len() {
        shown.push('\u{2026}');
    }
    shown
}

#[cfg(test)]
mod tests {
    use super::target;

    #[test]
    fn only_web_and_mail_links_open() {
        assert_eq!(target(" https://a.example/x?y=1 ").as_deref(), Some("https://a.example/x?y=1"));
        assert_eq!(target("example.com:8080/p").as_deref(), Some("https://example.com:8080/p"));
        assert_eq!(target("mailto:a@b.example").as_deref(), Some("mailto:a@b.example"));
        for bad in ["", "calc", "C:\\x.exe", "\\\\server\\x", "file:///c:/x", "javascript:alert(1)", "a b.com", ".hidden"] {
            assert_eq!(target(bad), None, "{bad}");
        }
    }
}
