//! Inside the style card: the style of new and selected shapes, and what can be done to the
//! selected ones. Order of the sections as in the html reference.

use eframe::egui;

use crate::app::App;
use crate::arrange::Order;
use crate::doc::{Dash, Element, Face, Fill, Head, Look, Prop, Shape, Style, TEXT_SIZES};
use crate::shapes::Rgb;
use crate::theme::{self, Role};
use crate::tools::Tool;
use crate::ui::icons::Icon;
use crate::ui::widgets::{self, heading};

pub const PANEL_WIDTH: f32 = 232.0;
const SWATCH: f32 = 20.0;

const STROKES: [Rgb; 12] = [
    [30, 30, 30], [248, 249, 250], [134, 142, 150], [224, 49, 49], [247, 103, 7], [250, 176, 5],
    [47, 158, 68], [21, 170, 191], [28, 126, 214], [112, 72, 232], [230, 73, 128], [156, 102, 68],
];
const BACKGROUNDS: [Rgb; 18] = [
    [255, 201, 201], [255, 216, 168], [255, 236, 153], [140, 233, 154], [153, 233, 242], [165, 216, 255],
    [208, 191, 255], [252, 194, 215], [222, 226, 230], [255, 135, 135], [255, 169, 77], [255, 212, 59],
    [64, 192, 87], [59, 201, 219], [77, 171, 247], [177, 151, 252], [247, 131, 172], [173, 181, 189],
];
/// Near white: on a dark canvas it is drawn near black, like the first stroke colour is drawn light.
const PAPER: Rgb = [248, 249, 250];

const HEADS: [(Head, &str, &str); 13] = [
    (Head::None, "None", "No head"),
    (Head::Open, "Open", "Open arrow"),
    (Head::Double, "Double", "Two open arrows"),
    (Head::Half, "Half", "One side of an open arrow"),
    (Head::Triangle, "Triangle", "Filled triangle"),
    (Head::HollowTriangle, "Hollow tri.", "Hollow triangle"),
    (Head::Diamond, "Diamond", "Filled diamond"),
    (Head::HollowDiamond, "Hollow dia.", "Hollow diamond"),
    (Head::Dot, "Dot", "Filled dot"),
    (Head::HollowDot, "Hollow dot", "Hollow dot"),
    (Head::Bar, "Bar", "A bar across the end"),
    (Head::Crow, "Crow", "Crow\u{2019}s foot"),
    (Head::Cross, "Cross", "Cross"),
];

/// Like `widgets::choices`, with words for the settings that have no icon.
fn words<T: PartialEq + Copy>(ui: &mut egui::Ui, title: &str, now: T, list: &[(T, &str, &str)]) -> Option<T> {
    let mut picked = None;
    heading(ui, title);
    ui.horizontal_wrapped(|ui| {
        for &(value, name, tip) in list {
            if ui.selectable_label(now == value, name).on_hover_text(tip).clicked() {
                picked = Some(value);
            }
        }
    });
    picked
}

/// Colour squares, shown as they will look on the canvas, and a picker for any other colour.
/// Returns the colour chosen and whether it came from the picker.
fn colours(ui: &mut egui::Ui, title: &str, now: Rgb, list: &[Rgb], role: Role, dark: bool) -> Option<(Rgb, bool)> {
    let mut picked = None;
    heading(ui, title);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(3.0, 3.0);
        for &colour in list.iter().filter(|&&c| !(dark && role == Role::Stroke && c == PAPER)) {
            let [r, g, b] = theme::shown(colour, role, dark);
            let (rect, resp) = ui.allocate_exact_size(egui::Vec2::splat(SWATCH), egui::Sense::click());
            ui.painter().rect_filled(rect.shrink(2.0), 3.0, egui::Color32::from_rgb(r, g, b));
            if colour == now || resp.hovered() {
                let width = if colour == now { 2.0 } else { 1.0 };
                let line = egui::Stroke::new(width, ui.visuals().strong_text_color());
                ui.painter().rect_stroke(rect, 4.0, line, egui::StrokeKind::Inside);
            }
            if resp.on_hover_text(format!("#{:02x}{:02x}{:02x}", colour[0], colour[1], colour[2])).clicked() {
                picked = Some((colour, false));
            }
        }
        let mut other = now;
        if ui.color_edit_button_srgb(&mut other).on_hover_text("Any other colour").changed() {
            picked = Some((other, true));
        }
    });
    picked
}

/// Whether the shape has letters in it.
fn is_lettered(e: &Element) -> bool {
    e.shape == Shape::Text || (e.shape.is_box() && !e.text.is_empty())
}

impl App {
    /// The style shown and the kinds of shape it is for: the selection, else the drawing tool.
    fn shown_style(&self) -> (Style, Vec<Shape>) {
        let selected: Vec<_> = self.selection.elements(&self.drawing).collect();
        if let Some(first) = selected.first() {
            // each setting is read from the first selected shape it means something for
            let mut style = first.style;
            if let Some(boxed) = selected.iter().find(|e| e.shape.is_box()) {
                (style.fill, style.fill_color) = (boxed.style.fill, boxed.style.fill_color);
            }
            if let Some(rect) = selected.iter().find(|e| e.shape == Shape::Rectangle) {
                style.round = rect.style.round;
            }
            if let Some(line) = selected.iter().find(|e| e.shape.is_line()) {
                style.curved = line.style.curved;
            }
            if let Some(arrow) = selected.iter().find(|e| e.shape == Shape::Arrow) {
                (style.tail, style.head) = (arrow.style.tail, arrow.style.head);
            }
            if let Some(typed) = selected.iter().find(|e| is_lettered(e)) {
                (style.face, style.size) = (typed.style.face, typed.style.size);
            }
            return (style, selected.iter().map(|e| e.shape).collect());
        }
        match self.tool {
            Tool::Draw(shape) => (self.style, vec![shape]),
            Tool::Text => (self.style, vec![Shape::Text]),
            _ => (self.style, Vec::new()),
        }
    }

    pub(crate) fn style_panel(&mut self, ui: &mut egui::Ui) {
        let (style, kinds) = self.shown_style();
        if kinds.is_empty() {
            self.canvas_sections(ui);
            return;
        }
        self.style_sections(ui, style, &kinds);
        if !self.selection.is_empty() {
            self.selection_sections(ui);
        }
    }

    /// With nothing to style, the card holds the settings of the canvas.
    fn canvas_sections(&mut self, ui: &mut egui::Ui) {
        if let Some(v) = words(ui, "Grid", self.grid, &[(true, "Show", "Show the grid (G)"), (false, "Hide", "Hide the grid (G)")]) {
            self.grid = v;
        }
        if let Some(v) = words(ui, "Theme", self.dark, &[(true, "Dark", "Dark interface and canvas"), (false, "Light", "Light interface and canvas")]) {
            self.set_dark(ui.ctx(), v);
        }
    }

    fn style_sections(&mut self, ui: &mut egui::Ui, style: Style, kinds: &[Shape]) {
        let now = ui.input(|i| i.time);
        let dark = self.dark;
        let fits = |prop: Prop| kinds.iter().any(|&k| prop.applies(k));
        if let Some((colour, drag)) = colours(ui, "Stroke", style.stroke, &STROKES, Role::Stroke, dark) {
            self.set_prop(Prop::Stroke(colour), drag.then_some(now));
        }
        if fits(Prop::Fill(Fill::None)) {
            if let Some((colour, drag)) = colours(ui, "Background", style.fill_color, &BACKGROUNDS, Role::Fill, dark) {
                self.set_prop(Prop::Background(colour), drag.then_some(now));
            }
            let fills = [(Fill::None, Icon::FillNone, "Not filled"), (Fill::Hatch, Icon::FillHatch, "Filled with slanted lines"), (Fill::Solid, Icon::FillSolid, "Filled with one colour")];
            if let Some(v) = widgets::choices(ui, "Fill style", style.fill, &fills) {
                self.set_prop(Prop::Fill(v), None);
            }
        }
        if fits(Prop::Round(false)) {
            if let Some(v) = widgets::choices(ui, "Corners", style.round, &[(false, Icon::Sharp, "Square corners"), (true, Icon::Round, "Rounded corners")]) {
                self.set_prop(Prop::Round(v), None);
            }
        }
        let widths = [(1.0, Icon::Thin, "Thin, 1 unit wide"), (2.0, Icon::Medium, "Medium, 2 units wide"), (4.0, Icon::Bold, "Bold, 4 units wide")];
        if fits(Prop::Width(1.0)) {
            if let Some(v) = widgets::choices(ui, "Stroke width", style.width, &widths) {
                self.set_prop(Prop::Width(v), None);
            }
        }
        let dashes = [(Dash::Solid, Icon::Solid, "Unbroken outline"), (Dash::Dashed, Icon::Dashed, "Dashes"), (Dash::Dotted, Icon::Dotted, "Dots")];
        if fits(Prop::Dash(Dash::Solid)) {
            if let Some(v) = widgets::choices(ui, "Stroke style", style.dash, &dashes) {
                self.set_prop(Prop::Dash(v), None);
            }
        }
        // boxes take a font for their label, so these show only once there are letters to set
        let lettered = kinds.contains(&Shape::Text) || self.selection.elements(&self.drawing).any(|e| is_lettered(e));
        if lettered {
            let faces = [(Face::Hand, "Hand", "Segoe Print"), (Face::Sans, "Sans", "Segoe UI"), (Face::Serif, "Serif", "Georgia"), (Face::Code, "Code", "Consolas")];
            if let Some(v) = words(ui, "Font", style.face, &faces) {
                self.set_prop(Prop::Face(v), None);
            }
            let sizes = [(20.0, "S", "20"), (28.0, "M", "28"), (36.0, "L", "36"), (52.0, "XL", "52")];
            if let Some(v) = words(ui, "Text size", style.size, &sizes) {
                self.set_prop(Prop::Size(v), None);
            }
            let mut size = style.size;
            let exact = egui::DragValue::new(&mut size).range(TEXT_SIZES.0..=TEXT_SIZES.1).max_decimals(1);
            if ui.add(exact).on_hover_text("Any size from 6 to 400: drag, or click and type").changed() {
                self.set_prop(Prop::Size(size), Some(now));
            }
        }
        let looks = [(Look::Clean, Icon::Clean, "Clean: straight, exact outline"), (Look::Sketch, Icon::Sketch, "Sketch: hand-drawn"), (Look::Rough, Icon::Rough, "Rough: loosely hand-drawn")];
        if fits(Prop::Look(Look::Clean)) {
            if let Some(v) = widgets::choices(ui, "Sloppiness", style.look, &looks) {
                self.set_prop(Prop::Look(v), None);
            }
        }
        if fits(Prop::Curve(false)) {
            if let Some(v) = widgets::choices(ui, "Line shape", style.curved, &[(false, Icon::Straight, "Straight pieces"), (true, Icon::Curved, "A smooth curve through the points")]) {
                self.set_prop(Prop::Curve(v), None);
            }
        }
        if fits(Prop::Head(Head::None)) {
            // the two lists have the same names, so each needs ids of its own
            if let Some(v) = ui.push_id("tail", |ui| words(ui, "Start", style.tail, &HEADS)).inner {
                self.set_prop(Prop::Tail(v), None);
            }
            if let Some(v) = ui.push_id("head", |ui| words(ui, "End", style.head, &HEADS)).inner {
                self.set_prop(Prop::Head(v), None);
            }
        }
        heading(ui, "Opacity");
        let mut opacity = style.opacity;
        if ui.add(egui::Slider::new(&mut opacity, 10..=100).step_by(10.0).suffix(" %")).on_hover_text("How solid the shape is").changed() {
            self.set_prop(Prop::Opacity(opacity), Some(now));
        }
    }

    fn selection_sections(&mut self, ui: &mut egui::Ui) {
        ui.separator();
        ui.label(format!("{} selected", self.selection.len()));
        heading(ui, "Rotate");
        ui.horizontal(|ui| {
            for (degrees, name, tip) in [
                (-15.0_f64, "-15\u{b0}", "Turn 15 degrees anticlockwise"),
                (15.0, "+15\u{b0}", "Turn 15 degrees clockwise"),
                (90.0, "90\u{b0}", "Turn a quarter clockwise"),
            ] {
                if ui.button(name).on_hover_text(tip).clicked() {
                    self.edit(|s, d| s.rotate(d, degrees.to_radians()));
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            let oval = self.selection.has_oval(&self.drawing);
            if ui.add_enabled(oval, egui::Button::new("Make circle")).on_hover_text("Make selected ellipses round").clicked() {
                self.edit(|s, d| s.make_circle(d));
            }
            let bent = self.selection.has_bends(&self.drawing);
            if ui.add_enabled(bent, egui::Button::new("Straighten")).on_hover_text("Remove every bend (S)").clicked() {
                self.edit(|s, d| s.straighten(d));
            }
        });
        heading(ui, "Layers");
        ui.horizontal(|ui| {
            for (order, icon, tip) in [
                (Order::Back, Icon::ToBack, "To back: draw below everything"),
                (Order::Backward, Icon::Backward, "Down one place ([)"),
                (Order::Forward, Icon::Forward, "Up one place (])"),
                (Order::Front, Icon::ToFront, "To front: draw above everything"),
            ] {
                if widgets::button(ui, icon, false, "", tip).clicked() {
                    self.reorder(order);
                }
            }
        });
        heading(ui, "Actions");
        ui.horizontal(|ui| {
            for (across, icon, tip) in [(true, Icon::FlipH, "Mirror left to right (Shift+H)"), (false, Icon::FlipV, "Mirror top to bottom (Shift+V)")] {
                if widgets::button(ui, icon, false, "", tip).clicked() {
                    self.flip(across);
                }
            }
            if widgets::button(ui, Icon::Duplicate, false, "", "Copy the selected shapes (Ctrl+D)").clicked() {
                self.duplicate();
            }
            if widgets::button(ui, Icon::Delete, false, "", "Delete the selected shapes (Del or Backspace)").clicked() {
                self.edit(|s, d| s.delete(d));
            }
        });
    }
}
