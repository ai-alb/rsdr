//! The stats card: how much is in the drawing, and where the selection is. The numbers of the
//! selection can be dragged or typed over.

use eframe::egui;
use vello_common::kurbo::Vec2;

use crate::app::App;
use crate::doc::{LineShape, Shape, TEXT_SIZES};
use crate::geom;
use crate::select::{Axis, LEAST_SIDE};

pub(super) const WIDTH: f32 = 200.0;
/// No number typed in may be further out than this.
const FAR: f64 = 1.0e6;
/// Stands for values that differ. Further out than anything that can be typed.
const MIXED: f64 = -3.0 * FAR;

fn row(ui: &mut egui::Ui, name: &str, value: String) {
    ui.horizontal(|ui| {
        ui.weak(name);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.label(value));
    });
}

/// A number that can be changed: the new one, once it differs. A typed one counts on `Enter`.
fn field(ui: &mut egui::Ui, name: &str, value: f64, least: f64) -> Option<f64> {
    let mut new = value;
    ui.horizontal(|ui| {
        ui.weak(name);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let number = egui::DragValue::new(&mut new).range(least..=FAR).clamp_existing_to_range(false).max_decimals(1).update_while_editing(false);
            ui.add(number).on_hover_text("Drag, or click, type and press Enter");
        });
    });
    // showing a number rounds it, which is no change
    (new.is_finite() && (new - value).abs() > 0.05).then_some(new)
}

/// One field for several values: the one they share, or `Mixed`, which can only be typed over.
/// Nothing is shown when there are none.
fn shared(ui: &mut egui::Ui, name: &str, values: &[f64], least: f64) -> Option<f64> {
    let &first = values.first()?;
    if values.iter().all(|v| (v - first).abs() <= 0.05) {
        return field(ui, name, first, least);
    }
    let mut new = MIXED;
    ui.horizontal(|ui| {
        ui.weak(name);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let number = egui::DragValue::new(&mut new)
                .speed(0.0)
                .range(least..=FAR)
                .clamp_existing_to_range(false)
                .max_decimals(1)
                .update_while_editing(false)
                .custom_formatter(|v, _| if v == MIXED { "Mixed".to_owned() } else { format!("{v}") });
            ui.add(number).on_hover_text("Click, type and press Enter");
        });
    });
    (new.is_finite() && new != MIXED).then_some(new)
}

/// What was asked of the selection.
enum Typed {
    Move(Vec2),
    Size(f64, f64),
    /// Turn on by this many radians.
    Turn(f64),
    /// One side of every shape or group.
    Sides(Axis, f64),
    /// The angle of every shape, in degrees.
    Angles(f64),
    Letters(f64),
}

impl App {
    pub(super) fn stats_card(&mut self, ui: &mut egui::Ui) {
        ui.set_width(WIDTH);
        ui.strong("Drawing");
        row(ui, "Shapes", self.drawing.elements.len().to_string());
        let all = geom::group(self.drawing.elements.iter()).unwrap_or_default();
        row(ui, "Width", format!("{:.0}", all.width()));
        row(ui, "Height", format!("{:.0}", all.height()));

        let mut chosen = self.selection.elements(&self.drawing);
        let Some(first) = chosen.next().cloned() else { return };
        let more = chosen.count();
        ui.separator();
        ui.strong("Selection");
        let mut typed = None;
        // a box being typed in belongs to these shapes: another selection drops it
        ui.push_id((first.id, more), |ui| {
            // one shape: its own box, before the turn; several: the box around them
            let area = if more > 0 {
                row(ui, "Shapes", (more + 1).to_string());
                geom::group(self.selection.elements(&self.drawing)).unwrap_or_default()
            } else {
                first.extent()
            };
            if let Some(x) = field(ui, "X", area.x0, -FAR) {
                typed = Some(Typed::Move(Vec2::new(x - area.x0, 0.0)));
            }
            if let Some(y) = field(ui, "Y", area.y0, -FAR) {
                typed = Some(Typed::Move(Vec2::new(0.0, y - area.y0)));
            }
            // a routed arrow finds its own shape
            let routed = first.shape.is_line() && first.style.line == LineShape::Elbow;
            if more > 0 {
                for (axis, name) in [(Axis::Width, "Width"), (Axis::Height, "Height")] {
                    let sides = self.selection.sides(&self.drawing, axis);
                    if let Some(new) = shared(ui, name, &sides, 1.0) {
                        typed = Some(Typed::Sides(axis, new));
                    }
                }
                if let Some(new) = shared(ui, "Angle\u{b0}", &self.selection.angles(&self.drawing), -FAR) {
                    typed = Some(Typed::Angles(new));
                }
            } else if routed {
                row(ui, "Width", format!("{:.0}", area.width()));
                row(ui, "Height", format!("{:.0}", area.height()));
            } else {
                let (width, height) = (area.width(), area.height());
                // pictures and letters keep their proportions
                let locked = matches!(first.shape, Shape::Image | Shape::Text) && width >= LEAST_SIDE && height >= LEAST_SIDE;
                if width < LEAST_SIDE {
                    row(ui, "Width", format!("{width:.0}"));
                } else if let Some(new) = field(ui, "Width", width, 1.0) {
                    typed = Some(Typed::Size(new, if locked { height * new / width } else { height }));
                }
                if height < LEAST_SIDE {
                    row(ui, "Height", format!("{height:.0}"));
                } else if let Some(new) = field(ui, "Height", height, 1.0) {
                    typed = Some(Typed::Size(if locked { width * new / height } else { width }, new));
                }
            }
            if more == 0 && !first.shape.is_line() {
                let angle = first.angle.to_degrees().rem_euclid(360.0);
                if let Some(new) = field(ui, "Angle\u{b0}", angle, -FAR) {
                    typed = Some(Typed::Turn((new - angle).to_radians()));
                }
            }
            if let Some(new) = shared(ui, "Font size", &self.selection.font_sizes(&self.drawing), TEXT_SIZES.0) {
                typed = Some(Typed::Letters(new));
            }
        });
        let Some(typed) = typed else { return };
        if self.busy() {
            return;
        }
        let now = ui.input(|i| i.time);
        let before = self.drawing.elements.clone();
        let changed = match typed {
            Typed::Move(by) => self.selection.nudge(&mut self.drawing, by),
            Typed::Size(width, height) => self.selection.set_size(&mut self.drawing, width, height),
            Typed::Turn(by) => self.selection.rotate(&mut self.drawing, by),
            Typed::Sides(axis, new) => self.selection.set_sides(&mut self.drawing, axis, new),
            Typed::Angles(degrees) => self.selection.set_angles(&mut self.drawing, degrees),
            Typed::Letters(size) => self.selection.set_font_sizes(&mut self.drawing, size),
        };
        if changed {
            // the steps of one drag are one undo step
            self.history.record_nudge(before, &self.drawing.elements, now);
            self.revision += 1;
        }
    }
}
