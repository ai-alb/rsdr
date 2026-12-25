//! The look of the floating cards and everything on them. Only `egui` and the icons, so it
//! compiles on its own.

use eframe::egui::{self, pos2, vec2, Align2, Color32, FontId, Rect, Sense, Stroke, StrokeKind, Vec2};

use super::icons::{self, Icon};

pub const RED: Color32 = Color32::from_rgb(224, 49, 49);
/// Side of a button inside a card.
pub const BUTTON: f32 = 32.0;
/// Side of a button of a bar.
pub const BAR: f32 = 36.0;
/// Width inside the style card.
pub const PANEL_WIDTH: f32 = 200.0;
const SWATCH: f32 = 24.0;

/// The colours of the interface.
pub struct Paint {
    pub card: Color32,
    pub button: Color32,
    pub hover: Color32,
    /// Behind a chosen tool, and the colour of its icon.
    pub chosen: Color32,
    pub chosen_ink: Color32,
    /// Behind the chosen word of a row, and the word itself.
    pub accent: Color32,
    pub accent_ink: Color32,
    pub text: Color32,
    pub faint: Color32,
    pub line: Color32,
    pub soft: Color32,
}

pub fn colors(dark: bool) -> Paint {
    let c = Color32::from_rgb;
    if dark {
        Paint {
            card: c(35, 35, 41),
            button: c(46, 45, 57),
            hover: c(56, 55, 69),
            chosen: c(64, 62, 106),
            chosen_ink: c(224, 223, 255),
            accent: c(168, 165, 255),
            accent_ink: c(18, 18, 18),
            text: c(227, 227, 232),
            faint: c(154, 154, 166),
            line: c(61, 61, 72),
            soft: c(195, 195, 204),
        }
    } else {
        Paint {
            card: Color32::WHITE,
            button: c(241, 240, 245),
            hover: c(231, 230, 238),
            chosen: c(224, 223, 255),
            chosen_ink: c(48, 46, 110),
            accent: c(91, 87, 209),
            accent_ink: Color32::WHITE,
            text: c(27, 27, 31),
            faint: c(110, 110, 120),
            line: c(222, 222, 228),
            soft: c(74, 74, 84),
        }
    }
}

/// The fill and text colour of a message. The text is light on dark in the dark theme: `egui`
/// thickens the edges of all letters there for that case, so dark letters look jagged.
pub fn notice(dark: bool) -> (Color32, Color32) {
    if dark {
        (Color32::from_rgb(91, 87, 209), Color32::WHITE)
    } else {
        let other = colors(true);
        (other.card, other.text)
    }
}

fn paint_of(ui: &egui::Ui) -> Paint {
    colors(ui.visuals().dark_mode)
}

/// Give the things `egui` draws itself (popups, text boxes, plain buttons) the same colours.
pub fn set_style(ctx: &egui::Context) {
    for (theme, dark) in [(egui::Theme::Dark, true), (egui::Theme::Light, false)] {
        let p = colors(dark);
        let mut v = if dark { egui::Visuals::dark() } else { egui::Visuals::light() };
        v.window_fill = p.card;
        v.window_stroke = Stroke::new(1.0, p.line);
        v.weak_text_color = Some(p.faint);
        v.selection.bg_fill = p.chosen;
        v.selection.stroke = Stroke::new(1.0, p.chosen_ink);
        v.widgets.noninteractive.fg_stroke.color = p.text;
        v.widgets.noninteractive.bg_stroke.color = p.line;
        v.widgets.inactive.fg_stroke.color = p.text;
        v.widgets.inactive.weak_bg_fill = p.button;
        v.widgets.hovered.weak_bg_fill = p.hover;
        v.widgets.active.weak_bg_fill = p.hover;
        ctx.set_visuals_of(theme, v);
    }
}

/// The box a card sits in.
pub fn frame(dark: bool, margin: f32) -> egui::Frame {
    egui::Frame::NONE
        .fill(colors(dark).card)
        .corner_radius(8.0)
        .inner_margin(margin)
        .shadow(egui::Shadow { offset: [0, 5], blur: 14, spread: 0, color: Color32::from_black_alpha(72) })
}

fn icon_button(ui: &mut egui::Ui, side: f32, rest: bool, icon: Icon, chosen: bool, key: &str, tip: &str) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(side), Sense::click());
    let enabled = ui.is_enabled();
    let p = paint_of(ui);
    let back = if chosen {
        Some(p.chosen)
    } else if enabled && resp.hovered() {
        Some(p.hover)
    } else {
        rest.then_some(p.button)
    };
    if let Some(back) = back {
        ui.painter().rect_filled(rect, 8.0, back);
    }
    let color = if !enabled {
        p.faint.gamma_multiply(0.6)
    } else if icon == Icon::Delete {
        RED
    } else if chosen {
        p.chosen_ink
    } else {
        p.text
    };
    icons::paint(ui.painter(), icons::square(rect, 18.0), icon, color);
    if !key.is_empty() {
        let corner = rect.right_bottom() - vec2(3.0, 1.0);
        ui.painter().text(corner, Align2::RIGHT_BOTTOM, key, FontId::proportional(10.0), p.faint);
    }
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, enabled, chosen, tip));
    resp.on_hover_text(tip).on_disabled_hover_text(tip)
}

/// A square button with an icon inside a card. `chosen` highlights it.
pub fn button(ui: &mut egui::Ui, icon: Icon, chosen: bool, tip: &str) -> egui::Response {
    icon_button(ui, BUTTON, true, icon, chosen, "", tip)
}

/// The button of a bar: flat until chosen. `key` is printed in its corner.
pub fn bar_button(ui: &mut egui::Ui, icon: Icon, chosen: bool, key: &str, tip: &str) -> egui::Response {
    icon_button(ui, BAR, false, icon, chosen, key, tip)
}

/// A button with an icon and words, centred with room round them: one that stands alone.
pub fn labelled(ui: &mut egui::Ui, icon: Icon, text: &str, tip: &str) -> egui::Response {
    let p = paint_of(ui);
    let galley = ui.painter().layout_no_wrap(text.to_owned(), FontId::proportional(13.0), p.text);
    // 14 before the icon, 18 for it, 8 to the words, 18 after them
    let (rect, resp) = ui.allocate_exact_size(vec2(galley.size().x + 58.0, BAR), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(rect, 6.0, p.hover);
    }
    let place = Rect::from_min_size(rect.min + vec2(14.0, 0.0), vec2(18.0, BAR));
    icons::paint(ui.painter(), icons::square(place, 18.0), icon, p.text);
    ui.painter().galley(pos2(rect.left() + 40.0, rect.center().y - galley.size().y / 2.0), galley, p.text);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, text));
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tip)
}

/// A button with words. `rest`: it has a background when not chosen.
pub fn chip(ui: &mut egui::Ui, text: &str, size: f32, min: Vec2, chosen: bool, rest: bool, tip: &str) -> egui::Response {
    let p = paint_of(ui);
    let ink = if chosen { p.chosen_ink } else { p.text };
    let galley = ui.painter().layout_no_wrap(text.to_owned(), FontId::proportional(size), ink);
    let want = vec2((galley.size().x + 16.0).max(min.x), min.y);
    let (rect, resp) = ui.allocate_exact_size(want, Sense::click());
    let enabled = ui.is_enabled();
    let back = if chosen {
        Some(p.chosen)
    } else if enabled && resp.hovered() {
        Some(p.hover)
    } else {
        rest.then_some(p.button)
    };
    if let Some(back) = back {
        ui.painter().rect_filled(rect, 8.0, back);
    }
    let at = rect.center() - galley.size() / 2.0;
    ui.painter().galley(at, galley, ink);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, enabled, chosen, tip));
    resp.on_hover_text(tip)
}

/// The name above a group of buttons, small and plain as in Excalidraw: space parts the groups.
pub fn heading(ui: &mut egui::Ui, text: &str) {
    let p = paint_of(ui);
    if ui.min_rect().height() > 0.0 {
        ui.add_space(8.0);
    }
    ui.label(egui::RichText::new(text).size(12.0).color(p.text));
}

/// Names on the left and their values on the right, in one shaded box.
pub fn facts(ui: &mut egui::Ui, rows: &[(&str, String)]) {
    const ROW: f32 = 24.0;
    let p = paint_of(ui);
    let width = ui.available_width();
    let (card, _) = ui.allocate_exact_size(vec2(width, ROW * rows.len() as f32), Sense::hover());
    ui.painter().rect_filled(card, 8.0, p.button);
    for (i, (name, value)) in rows.iter().enumerate() {
        let row = Rect::from_min_size(card.min + vec2(0.0, ROW * i as f32), vec2(width, ROW));
        if i > 0 {
            ui.painter().hline(row.shrink2(vec2(8.0, 0.0)).x_range(), row.top(), Stroke::new(1.0, p.line));
        }
        ui.painter().text(row.left_center() + vec2(8.0, 0.0), Align2::LEFT_CENTER, *name, FontId::proportional(12.0), p.faint);
        // a value too long for its place ends in "…", and hovering shows all of it
        let taken = ui.painter().layout_no_wrap((*name).to_owned(), FontId::proportional(12.0), p.faint).size().x;
        let mut job = egui::text::LayoutJob::simple_singleline(value.clone(), FontId::proportional(13.0), p.text);
        job.wrap = egui::text::TextWrapping::truncate_at_width((width - taken - 24.0).max(0.0));
        let galley = ui.painter().layout_job(job);
        let cut = galley.elided;
        ui.painter().galley(pos2(row.right() - 8.0 - galley.size().x, row.center().y - galley.size().y / 2.0), galley, p.text);
        if cut {
            ui.interact(row, ui.scope_id().with(("fact", i)), Sense::hover()).on_hover_text(value.as_str());
        }
    }
}

/// One button per choice, side by side; the chosen one is highlighted. The wheel over the row
/// takes the neighbour: down the next, up the one before; it stops at the ends.
pub fn choices<T: PartialEq + Copy>(ui: &mut egui::Ui, title: &str, now: T, list: &[(T, Icon, &str)]) -> Option<T> {
    let mut picked = None;
    let mut over = false;
    heading(ui, title);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        for &(value, icon, tip) in list {
            let resp = button(ui, icon, now == value, tip);
            over |= resp.contains_pointer();
            if resp.clicked() {
                picked = Some(value);
            }
        }
    });
    let turned = notches_if(ui, over);
    if turned != 0 && !list.is_empty() {
        let last = list.len() - 1;
        // a value that no button stands for (a named font) goes to the first or the last
        let to = match list.iter().position(|c| c.0 == now) {
            Some(at) => (at as i32 - turned).clamp(0, last as i32) as usize,
            None if turned < 0 => 0,
            None => last,
        };
        if list[to].0 != now {
            picked = Some(list[to].0);
        }
    }
    picked
}

/// The thin line between groups of the menu.
pub fn divider(ui: &mut egui::Ui) {
    let p = paint_of(ui);
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(width, 3.0), Sense::hover());
    ui.painter().hline(rect.x_range(), rect.center().y, Stroke::new(1.0, p.line));
}

/// The short upright line between groups of a row.
pub fn upright(ui: &mut egui::Ui, height: f32) {
    let p = paint_of(ui);
    let (rect, _) = ui.allocate_exact_size(vec2(5.0, height), Sense::hover());
    ui.painter().vline(rect.center().x, rect.y_range(), Stroke::new(1.0, p.line));
}

/// A colour square. `colour` `None` = no colour, drawn as a chequer board.
pub fn swatch(ui: &mut egui::Ui, colour: Option<Color32>, chosen: bool, tip: &str) -> egui::Response {
    let p = paint_of(ui);
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(SWATCH), Sense::click());
    match colour {
        Some(colour) => {
            ui.painter().rect_filled(rect, 6.0, colour);
        }
        None => {
            ui.painter().rect_filled(rect, 6.0, p.button);
            let step = SWATCH / 6.0;
            for x in 0..6 {
                for y in 0..6 {
                    // the corners stay round
                    if (x + y) % 2 == 0 || ((x == 0 || x == 5) && (y == 0 || y == 5)) {
                        continue;
                    }
                    let square = Rect::from_min_size(rect.min + vec2(x as f32, y as f32) * step, Vec2::splat(step));
                    ui.painter().rect_filled(square, 0.0, p.line);
                }
            }
        }
    }
    if chosen {
        ui.painter().rect_stroke(rect.expand(3.0), 8.0, Stroke::new(2.0, p.accent), StrokeKind::Inside);
    } else if resp.hovered() {
        ui.painter().rect_stroke(rect.expand(2.0), 7.0, Stroke::new(1.0, p.faint), StrokeKind::Inside);
    }
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, chosen, tip));
    resp.on_hover_text(tip)
}

/// A square that opens a box under it. Clicking the square again leaves the box open: it closes
/// by `Esc` or a click elsewhere.
pub fn popup(ui: &mut egui::Ui, anchor: &egui::Response, add: impl FnOnce(&mut egui::Ui)) {
    let open = anchor.clicked().then_some(egui::SetOpenCommand::Bool(true));
    let id = egui::Popup::default_response_id(anchor);
    egui::Popup::menu(anchor)
        .open_memory(open)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .gap(6.0)
        .show(add);
    if anchor.clicked() {
        egui::Popup::open_id(ui.ctx(), id);
    }
}

/// Notches the wheel was turned over `resp` this frame, up counting as more. The card under it
/// does not scroll then. A touchpad, which reports points, only holds the card still.
pub fn notches(ui: &egui::Ui, resp: &egui::Response) -> i32 {
    notches_if(ui, resp.contains_pointer())
}

/// `notches` for a row of several widgets: `over` when the pointer is on one of them.
pub fn notches_if(ui: &egui::Ui, over: bool) -> i32 {
    if !over {
        return 0;
    }
    ui.input_mut(|i| {
        if i.modifiers.ctrl {
            return 0;
        }
        i.smooth_scroll_delta = Vec2::ZERO;
        let turned = |event: &egui::Event| match event {
            egui::Event::MouseWheel { unit, delta, .. } if *unit != egui::MouseWheelUnit::Point && delta.y != 0.0 => Some(if delta.y > 0.0 { 1 } else { -1 }),
            _ => None,
        };
        i.events.iter().filter_map(turned).sum()
    })
}

/// The opacity slider: a round knob on a bar, the value under the knob, as in Excalidraw.
/// Returns true when the value changed.
pub fn opacity(ui: &mut egui::Ui, value: &mut u8) -> bool {
    const KNOB: f32 = 8.0;
    let p = paint_of(ui);
    heading(ui, "Opacity");
    let width = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 2.0 * KNOB + 2.0), Sense::click_and_drag());
    // where the middle of the knob can be
    let (left, span) = (rect.left() + KNOB, rect.width() - 2.0 * KNOB);
    let mut new = *value;
    if let Some(at) = resp.interact_pointer_pos() {
        let part = ((at.x - left) / span).clamp(0.0, 1.0);
        // steps of 10, never fully clear
        new = ((part * 10.0).round() as u8 * 10).clamp(10, 100);
    }
    let turned = notches(ui, &resp);
    if turned != 0 {
        new = (i32::from(new) + turned * 10).clamp(10, 100) as u8;
    }
    let knob = left + span * f32::from(new) / 100.0;
    let bar = Rect::from_center_size(rect.center(), vec2(rect.width(), 4.0));
    ui.painter().rect_filled(bar, 2.0, p.button);
    let filled = Rect::from_min_size(bar.min, vec2(knob - bar.left(), 4.0));
    ui.painter().rect_filled(filled, 2.0, p.accent);
    // the colour of text, to stand out from the filled part of the bar
    ui.painter().circle_filled(pos2(knob, rect.center().y), KNOB, p.text);
    let font = FontId::proportional(12.0);
    let (under, _) = ui.allocate_exact_size(vec2(width, 14.0), Sense::hover());
    // near the left end the value would be written over the 0
    if new > 10 {
        ui.painter().text(under.left_center() + vec2(4.0, 0.0), Align2::LEFT_CENTER, "0", font.clone(), p.faint);
    }
    ui.painter().text(pos2(knob, under.center().y), Align2::CENTER_CENTER, new.to_string(), font, p.text);
    let changed = new != *value;
    *value = new;
    resp.on_hover_text(format!("How solid the shape is: {new} % (drag or turn the wheel)"));
    changed
}

/// A small cross, for closing a tab or a message.
pub fn close(ui: &mut egui::Ui, tip: &str) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::click());
    cross(ui, rect, resp, tip)
}

/// The cross at `rect`, for one that lies over something else.
pub fn cross_at(ui: &mut egui::Ui, rect: Rect, tip: &str) -> egui::Response {
    let resp = ui.interact(rect, ui.scope_id().with(tip), Sense::click());
    cross(ui, rect, resp, tip)
}

fn cross(ui: &egui::Ui, rect: Rect, resp: egui::Response, tip: &str) -> egui::Response {
    let p = paint_of(ui);
    let enabled = ui.is_enabled();
    if enabled && resp.hovered() {
        ui.painter().rect_filled(rect, 6.0, p.hover);
    }
    let color = if enabled { p.text } else { p.faint.gamma_multiply(0.6) };
    icons::paint(ui.painter(), icons::square(rect, 14.0), Icon::Close, color);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, tip));
    resp.on_hover_text(tip)
}

/// One tab: the name and its cross in one box. The cross turns red under the pointer.
/// Returns whether the name or the cross was clicked, and where the tab is.
pub fn tab(ui: &mut egui::Ui, name: &str, current: bool, closable: bool) -> (bool, bool, Rect) {
    let p = paint_of(ui);
    let ink = if current { p.chosen_ink } else { p.text };
    let galley = ui.painter().layout_no_wrap(name.to_owned(), FontId::proportional(13.0), ink);
    let right = if closable { 32.0 } else { 12.0 };
    let (rect, resp) = ui.allocate_exact_size(vec2(12.0 + galley.size().x + right, BAR), Sense::click());
    let at = Rect::from_center_size(pos2(rect.right() - 16.0, rect.center().y), Vec2::splat(20.0));
    let cross = closable.then(|| ui.interact(at, resp.id.with("close"), Sense::click()));
    let over_cross = cross.as_ref().is_some_and(|c| c.hovered());
    if current {
        ui.painter().rect_filled(rect, 8.0, p.chosen);
    } else if resp.hovered() || over_cross {
        ui.painter().rect_filled(rect, 8.0, p.hover);
    }
    ui.painter().galley(pos2(rect.left() + 12.0, rect.center().y - galley.size().y / 2.0), galley, ink);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, current, name));
    let mut close = false;
    if let Some(cross) = cross {
        if over_cross {
            ui.painter().rect_filled(at, 6.0, RED);
        }
        icons::paint(ui.painter(), icons::square(at, 14.0), Icon::Close, if over_cross { Color32::WHITE } else { ink });
        cross.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Close the tab"));
        close = cross.on_hover_text("Close the tab; the drawing stays in All drawings").clicked();
    }
    (resp.on_hover_text("Show this drawing").clicked(), close, rect)
}

/// A line of a list: a name over the width given, highlighted when it is the current one.
pub fn row(ui: &mut egui::Ui, name: &str, current: bool, width: f32, tip: &str) -> egui::Response {
    let p = paint_of(ui);
    let (rect, resp) = ui.allocate_exact_size(vec2(width, BUTTON), Sense::click());
    if current {
        ui.painter().rect_filled(rect, 8.0, p.chosen);
    } else if resp.hovered() {
        ui.painter().rect_filled(rect, 8.0, p.hover);
    }
    let ink = if current { p.chosen_ink } else { p.text };
    let at = rect.left_center() + vec2(10.0, 0.0);
    ui.painter_at(rect).text(at, Align2::LEFT_CENTER, name, FontId::proportional(13.0), ink);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, current, name));
    resp.on_hover_text(tip)
}

/// A colour wheel: opens every colour. `custom`: the current colour, when it is none of the
/// quick ones; it sits in the middle and the wheel is ringed.
pub fn wheel(ui: &mut egui::Ui, custom: Option<Color32>, tip: &str) -> egui::Response {
    const PARTS: u32 = 36;
    let p = paint_of(ui);
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(SWATCH), Sense::click());
    let (centre, radius) = (rect.center(), SWATCH / 2.0);
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(centre, Color32::WHITE);
    for i in 0..=PARTS {
        let turn = i as f32 / PARTS as f32;
        let colour = Color32::from(egui::ecolor::Hsva::new(turn, 0.85, 1.0, 1.0));
        mesh.colored_vertex(centre + Vec2::angled(turn * std::f32::consts::TAU) * radius, colour);
    }
    for i in 1..=PARTS {
        mesh.add_triangle(0, i, i + 1);
    }
    ui.painter().add(egui::Shape::mesh(mesh));
    if let Some(colour) = custom {
        ui.painter().circle(centre, 5.0, colour, Stroke::new(1.5, Color32::WHITE));
        ui.painter().circle_stroke(centre, radius + 2.0, Stroke::new(2.0, p.accent));
    } else if resp.hovered() {
        ui.painter().circle_stroke(centre, radius + 1.5, Stroke::new(1.0, p.faint));
    }
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tip));
    resp.on_hover_text(tip)
}
