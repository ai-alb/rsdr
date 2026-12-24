//! Links on shapes: the box in the side panel, the mark on the canvas, opening in the browser.

use std::sync::Arc;

use eframe::egui::{self, vec2, Color32, Pos2, Stroke};
use vello_common::kurbo::Point;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows_core::{HSTRING, PCWSTR};

use crate::app::App;
use crate::doc::Element;
use crate::overlay::SEL;
use crate::ui::widgets::{self, heading, BUTTON};

/// The longest address that can be typed.
const MOST: usize = 2000;
/// The mark: its size, how far out of the shape's top right corner it sits (clear of the
/// resize handle there), in screen points.
const RADIUS: f32 = 8.0;
const OUT: f32 = 18.0;

/// The address box of the side panel.
#[derive(Default)]
pub(crate) struct LinkBox {
    /// The shape whose link is in the box.
    id: Option<u64>,
    text: String,
    /// Typed, not yet put on the shape.
    dirty: bool,
    /// `Ctrl+K`: show the panel and put the cursor in the box.
    pub(crate) focus: bool,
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
    fn sole(&self) -> Option<&Arc<Element>> {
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

    /// Once a frame: a box left, or gone with its panel, is put on its shape.
    pub(crate) fn link_frame(&mut self, ctx: &egui::Context) {
        let left = !ctx.memory(|m| m.has_focus(field())) || self.sole().map(|e| e.id) != self.link_box.id;
        if self.link_box.dirty && left {
            self.settle_link();
            ctx.request_repaint();
        }
    }

    pub(crate) fn ask_link(&mut self) {
        if self.sole().is_some() {
            self.link_box.focus = true;
            self.chrome.menu = false;
        } else {
            self.files.note = "Ctrl+K: select one shape first".into();
        }
    }

    pub(crate) fn link_section(&mut self, ui: &mut egui::Ui) {
        let Some((id, link)) = self.sole().map(|e| (e.id, e.link.clone())) else { return };
        if self.link_box.id != Some(id) {
            self.settle_link();
            if self.link_box.dirty {
                return;
            }
            self.link_box = LinkBox { id: Some(id), text: link.clone(), dirty: false, focus: self.link_box.focus };
        } else if !self.link_box.dirty {
            // undo and redo change it under the box
            self.link_box.text.clone_from(&link);
        }
        heading(ui, "Link");
        let edit = ui.add(egui::TextEdit::singleline(&mut self.link_box.text).id(field()).hint_text("Web address").desired_width(ui.available_width()).char_limit(MOST));
        if edit.changed() {
            self.link_box.dirty = true;
        }
        if self.link_box.focus {
            self.link_box.focus = false;
            edit.request_focus();
            edit.scroll_to_me(None);
        }
        if edit.lost_focus() {
            self.settle_link();
        }
        if !link.is_empty() && widgets::chip(ui, "Open", 12.0, vec2(0.0, BUTTON), false, true, "Open in the browser; empty the box to remove the link").clicked() {
            self.open_link(&link);
        }
    }

    fn open_link(&mut self, link: &str) {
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
            painter.circle_filled(at, RADIUS, SEL);
            // an arrow leaving to the top right
            let pen = Stroke::new(1.5, Color32::WHITE);
            painter.line_segment([at + vec2(-3.0, 3.0), at + vec2(3.0, -3.0)], pen);
            painter.line_segment([at + vec2(-1.0, -3.0), at + vec2(3.0, -3.0)], pen);
            painter.line_segment([at + vec2(3.0, -3.0), at + vec2(3.0, 1.0)], pen);
        }
        let Some(pointer) = pointer else { return };
        if let Some(e) = self.marked(pointer, origin) {
            let mut shown: String = e.link.chars().take(80).collect();
            if shown.len() < e.link.len() {
                shown.push('\u{2026}');
            }
            let text = painter.layout_no_wrap(shown, egui::FontId::proportional(12.0), Color32::WHITE);
            let place = egui::Rect::from_min_size(pointer + vec2(12.0, 14.0), text.size());
            painter.rect_filled(place.expand(5.0), 4.0, Color32::from_black_alpha(220));
            painter.galley(place.min, text, Color32::WHITE);
        }
    }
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
