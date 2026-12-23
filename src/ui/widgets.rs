//! The floating cards and their buttons. Only `egui` and the icons, so it compiles on its own.

use eframe::egui::{self, Color32};

use super::icons::{self, Icon};

pub const RED: Color32 = Color32::from_rgb(224, 49, 49);
/// Side of the usual button.
pub const BUTTON: f32 = 32.0;

/// Background of a chosen button, and the colour of its icon.
pub fn accent(dark: bool) -> (Color32, Color32) {
    if dark {
        (Color32::from_rgb(64, 62, 106), Color32::from_rgb(224, 223, 255))
    } else {
        (Color32::from_rgb(224, 223, 255), Color32::from_rgb(48, 46, 110))
    }
}

/// The box a card sits in.
pub fn frame(dark: bool) -> egui::Frame {
    let fill = if dark { Color32::from_rgb(35, 35, 41) } else { Color32::WHITE };
    let edge = if dark { Color32::from_rgb(52, 52, 60) } else { Color32::from_rgb(222, 222, 228) };
    egui::Frame::NONE
        .fill(fill)
        .stroke(egui::Stroke::new(1.0, edge))
        .corner_radius(8.0)
        .inner_margin(4.0)
        .shadow(egui::Shadow { offset: [0, 1], blur: 8, spread: 0, color: Color32::from_black_alpha(70) })
}

/// A square button with an icon. `chosen` highlights it; `key` is printed in its corner.
pub fn button(ui: &mut egui::Ui, icon: Icon, chosen: bool, key: &str, tip: &str) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(egui::Vec2::splat(BUTTON), egui::Sense::click());
    let enabled = ui.is_enabled();
    let dark = ui.visuals().dark_mode;
    let (back, ink) = accent(dark);
    if chosen {
        ui.painter().rect_filled(rect, 6.0, back);
    } else if enabled && resp.hovered() {
        ui.painter().rect_filled(rect, 6.0, ui.visuals().widgets.hovered.weak_bg_fill);
    }
    let color = if !enabled {
        ui.visuals().weak_text_color().gamma_multiply(0.5)
    } else if icon == Icon::Delete {
        RED
    } else if chosen {
        ink
    } else {
        ui.visuals().text_color()
    };
    icons::paint(ui.painter(), icons::square(rect, 18.0), icon, color);
    if !key.is_empty() {
        let corner = rect.right_bottom() - egui::vec2(3.0, 1.0);
        ui.painter().text(corner, egui::Align2::RIGHT_BOTTOM, key, egui::FontId::proportional(9.0), color.gamma_multiply(0.7));
    }
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, enabled, chosen, tip));
    resp.on_hover_text(tip).on_disabled_hover_text(tip)
}

/// The small name above a group of buttons.
pub fn heading(ui: &mut egui::Ui, text: &str) {
    ui.add_space(4.0);
    ui.label(egui::RichText::new(text).small().weak());
}

/// One button per choice, side by side; the chosen one is highlighted.
pub fn choices<T: PartialEq + Copy>(ui: &mut egui::Ui, title: &str, now: T, list: &[(T, Icon, &str)]) -> Option<T> {
    let mut picked = None;
    heading(ui, title);
    ui.horizontal_wrapped(|ui| {
        for &(value, icon, tip) in list {
            if button(ui, icon, now == value, "", tip).clicked() {
                picked = Some(value);
            }
        }
    });
    picked
}

/// A small cross, for closing a tab or a message.
pub fn close(ui: &mut egui::Ui, tip: &str) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(egui::Vec2::splat(20.0), egui::Sense::click());
    let enabled = ui.is_enabled();
    if enabled && resp.hovered() {
        ui.painter().rect_filled(rect, 4.0, ui.visuals().widgets.hovered.weak_bg_fill);
    }
    let color = if enabled { ui.visuals().text_color() } else { ui.visuals().weak_text_color().gamma_multiply(0.5) };
    icons::paint(ui.painter(), icons::square(rect, 14.0), Icon::Close, color);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, tip));
    resp.on_hover_text(tip)
}
