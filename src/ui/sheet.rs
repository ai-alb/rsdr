//! The parts of the menu and the export window: lines, headings, switches and big buttons.
//! Only `egui` and the icons.

use eframe::egui::{self, pos2, vec2, Align2, Color32, FontId, Rect, Sense, Stroke, StrokeKind, Vec2};

use super::glyphs::{self, Glyph};
use super::tool_icons;
use super::widgets::colors;

/// Width of a switch in the export window; all are as wide, so they line up.
pub const SWITCH: f32 = 156.0;
/// Width of a switch in the menu.
const MENU_SWITCH: f32 = 116.0;

/// The title line of a window, with the cross at its right end. Returns whether that was clicked.
pub fn header(ui: &mut egui::Ui, title: &str, close: &str) -> bool {
    let p = colors(ui.visuals().dark_mode);
    let width = ui.available_width();
    let (row, _) = ui.allocate_exact_size(vec2(width, 32.0), Sense::hover());
    ui.painter().text(row.left_center() + vec2(10.0, 0.0), Align2::LEFT_CENTER, title, FontId::proportional(15.0), p.text);
    let at = square(row.right_center() - vec2(16.0, 0.0), 24.0);
    super::widgets::cross_at(ui, at, close).clicked()
}

/// The box of the menu and of the export window.
pub fn frame(dark: bool, margin: egui::Margin) -> egui::Frame {
    super::widgets::frame(dark, 0.0).corner_radius(12.0).inner_margin(margin)
}

fn square(centre: egui::Pos2, side: f32) -> Rect {
    Rect::from_center_size(centre, Vec2::splat(side))
}

/// A line of the menu: icon (`None`: a question mark), words, and the shortcut at the right.
pub fn line(ui: &mut egui::Ui, glyph: Option<Glyph>, text: &str, keys: &str, tip: &str) -> egui::Response {
    let p = colors(ui.visuals().dark_mode);
    let width = ui.available_width();
    let (row, resp) = ui.allocate_exact_size(vec2(width, 30.0), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(row, 6.0, p.hover);
    }
    let left = row.left_center();
    match glyph {
        Some(glyph) => glyphs::paint(ui.painter(), square(left + vec2(16.0, 0.0), 16.0), glyph, p.soft),
        // the one row without a glyph of its own: the keys
        None => tool_icons::paint(ui.painter(), square(left + vec2(16.0, 0.0), 16.0), tool_icons::HELP, p.soft),
    }
    ui.painter().text(left + vec2(32.0, 0.0), Align2::LEFT_CENTER, text, FontId::proportional(13.0), p.text);
    ui.painter().text(row.right_center() - vec2(8.0, 0.0), Align2::RIGHT_CENTER, keys, FontId::proportional(11.0), p.faint);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, text));
    resp.on_hover_text(tip)
}

/// The small name of a group of settings.
pub fn section(ui: &mut egui::Ui, name: &str) {
    let p = colors(ui.visuals().dark_mode);
    let width = ui.available_width();
    let (row, _) = ui.allocate_exact_size(vec2(width, 22.0), Sense::hover());
    ui.painter().text(row.left_center() + vec2(8.0, 1.0), Align2::LEFT_CENTER, name, FontId::proportional(11.0), p.faint);
}

/// One choice of a switch.
#[derive(Clone, Copy)]
pub struct Part<'a> {
    pub name: &'a str,
    pub glyph: Option<Glyph>,
    pub tip: &'a str,
}

pub fn part<'a>(name: &'a str, tip: &'a str) -> Part<'a> {
    Part { name, glyph: None, tip }
}

/// A setting of the export window: its name, and one button for each answer in a shared track.
/// `chosen` is filled; the one clicked is returned.
pub fn switch<const N: usize>(ui: &mut egui::Ui, title: &str, chosen: usize, parts: [Part<'_>; N]) -> Option<usize> {
    let p = colors(ui.visuals().dark_mode);
    let width = ui.available_width();
    let (row, _) = ui.allocate_exact_size(vec2(width, 40.0), Sense::hover());
    ui.painter().text(row.left_center(), Align2::LEFT_CENTER, title, FontId::proportional(14.0), p.text);
    choices(ui, row, (row.right() - SWITCH, row.right()), title, chosen, parts)
}

/// The same as a line of the menu: lower, with a narrow track. No title = the track fills the line.
pub fn setting<const N: usize>(ui: &mut egui::Ui, title: &str, chosen: usize, parts: [Part<'_>; N]) -> Option<usize> {
    let p = colors(ui.visuals().dark_mode);
    let width = ui.available_width();
    let (row, _) = ui.allocate_exact_size(vec2(width, 32.0), Sense::hover());
    ui.painter().text(row.left_center() + vec2(8.0, 0.0), Align2::LEFT_CENTER, title, FontId::proportional(13.0), p.text);
    let right = row.right() - 4.0;
    let left = if title.is_empty() { row.left() + 4.0 } else { right - MENU_SWITCH };
    choices(ui, row, (left, right), title, chosen, parts)
}

/// The track of a switch from `left` to `right`, in the middle of `row`.
fn choices<const N: usize>(ui: &mut egui::Ui, row: Rect, (left, right): (f32, f32), title: &str, chosen: usize, parts: [Part<'_>; N]) -> Option<usize> {
    let p = colors(ui.visuals().dark_mode);
    let painter = ui.painter().clone();
    let track = Rect::from_min_max(pos2(left, row.center().y - 13.0), pos2(right, row.center().y + 13.0));
    painter.rect_stroke(track, 8.0, Stroke::new(1.0, p.line), StrokeKind::Inside);
    let each = (right - left - 4.0) / N as f32;
    let mut picked = None;
    for (i, part) in parts.into_iter().enumerate() {
        let at = Rect::from_min_size(track.min + vec2(2.0 + each * i as f32, 2.0), vec2(each, 22.0));
        let resp = ui.interact(at, ui.scope_id().with((title, i)), Sense::click());
        let on = chosen == i;
        if on {
            painter.rect_filled(at, 6.0, p.chosen);
        } else if resp.hovered() {
            painter.rect_filled(at, 6.0, p.hover);
        }
        let ink = if on { p.chosen_ink } else { p.soft };
        let galley = painter.layout_no_wrap(part.name.to_owned(), FontId::proportional(12.0), ink);
        // an icon stands for its word where the track is narrow
        let (icon, words) = match part.glyph {
            Some(_) if each < 64.0 => (14.0, 0.0),
            Some(_) => (19.0, galley.size().x),
            None => (0.0, galley.size().x),
        };
        let mut from = at.center().x - (words + icon) / 2.0;
        if let Some(glyph) = part.glyph {
            glyphs::paint(&painter, square(pos2(from + 7.0, at.center().y), 14.0), glyph, ink);
            from += icon;
        }
        if words > 0.0 {
            painter.galley(pos2(from, at.center().y - galley.size().y / 2.0), galley, ink);
        }
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, part.name));
        if resp.on_hover_text(part.tip).clicked() {
            picked = Some(i);
        }
    }
    picked
}

/// A wide button with an icon. `filled`: the main one.
pub fn big(ui: &mut egui::Ui, glyph: Glyph, text: &str, filled: bool, tip: &str) -> egui::Response {
    let p = colors(ui.visuals().dark_mode);
    let width = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 40.0), Sense::click());
    let enabled = ui.is_enabled();
    let over = enabled && resp.hovered();
    let mut ink = if filled { p.accent_ink } else { p.text };
    if filled {
        let fill = if over { p.accent.gamma_multiply(0.85) } else { p.accent };
        ui.painter().rect_filled(rect, 8.0, fill);
    } else {
        if over {
            ui.painter().rect_filled(rect, 8.0, p.hover);
        }
        ui.painter().rect_stroke(rect, 8.0, Stroke::new(1.0, p.line), StrokeKind::Inside);
    }
    if !enabled {
        ui.painter().rect_filled(rect, 8.0, Color32::from_black_alpha(96));
        ink = ink.gamma_multiply(0.6);
    }
    let galley = ui.painter().layout_no_wrap(text.to_owned(), FontId::proportional(14.0), ink);
    let from = rect.center().x - (galley.size().x + 24.0) / 2.0;
    glyphs::paint(ui.painter(), square(pos2(from + 8.0, rect.center().y), 16.0), glyph, ink);
    ui.painter().galley(pos2(from + 24.0, rect.center().y - galley.size().y / 2.0), galley, ink);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, text));
    resp.on_hover_text(tip)
}
