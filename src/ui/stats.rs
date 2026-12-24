//! The stats card: how much is in the drawing, and where the selection is.

use eframe::egui;

use crate::app::App;
use crate::doc::Shape;
use crate::geom;

pub(super) const WIDTH: f32 = 200.0;

fn row(ui: &mut egui::Ui, name: &str, value: String) {
    ui.horizontal(|ui| {
        ui.weak(name);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.label(value));
    });
}

impl App {
    pub(super) fn stats_card(&self, ui: &mut egui::Ui) {
        ui.set_width(WIDTH);
        ui.strong("Drawing");
        row(ui, "Shapes", self.drawing.elements.len().to_string());
        let all = geom::group(self.drawing.elements.iter()).unwrap_or_default();
        row(ui, "Width", format!("{:.0}", all.width()));
        row(ui, "Height", format!("{:.0}", all.height()));

        let mut chosen = self.selection.elements(&self.drawing);
        let Some(first) = chosen.next() else { return };
        let more = chosen.count();
        ui.separator();
        ui.strong("Selection");
        // one shape: its own box, before the turn; lines and several shapes: the box around them
        let area = if more > 0 {
            row(ui, "Shapes", (more + 1).to_string());
            geom::group(self.selection.elements(&self.drawing)).unwrap_or_default()
        } else if matches!(first.shape, Shape::Line | Shape::Arrow | Shape::Pen) {
            geom::bounds(first)
        } else {
            first.extent()
        };
        row(ui, "X", format!("{:.0}", area.x0));
        row(ui, "Y", format!("{:.0}", area.y0));
        row(ui, "Width", format!("{:.0}", area.width()));
        row(ui, "Height", format!("{:.0}", area.height()));
        if more == 0 {
            row(ui, "Angle", format!("{:.0}\u{b0}", first.angle.to_degrees().rem_euclid(360.0)));
        }
    }
}
