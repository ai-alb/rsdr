//! The line under the toolbar: what keys and drags do right now. Only things that work.

use eframe::egui::{self, vec2, Align2};

use crate::app::App;
use crate::doc::Shape;
use crate::tools::Tool;

/// Below the toolbar.
const DOWN: f32 = 72.0;
/// A narrower window has the drawing tabs there.
const NARROW: f32 = 900.0;

impl App {
    fn hint_text(&self) -> Option<&'static str> {
        if self.typing.is_some() {
            return Some("Esc or Ctrl+Enter to finish");
        }
        match self.tool {
            Tool::Hand => Some("Drag to move the view"),
            Tool::Text => Some("Click to type; with Select, double-click does the same"),
            Tool::Erase => Some("Hold Alt to unmark"),
            Tool::Draw(Shape::Pen) => Some("Drag to draw, release to finish"),
            Tool::Draw(Shape::Arrow) => Some("Drag to draw; hold Ctrl or Alt to keep the ends unattached"),
            Tool::Draw(Shape::Line) => Some("Drag to draw; hold Shift for 15\u{b0} steps"),
            Tool::Draw(_) => Some("Drag to draw; hold Shift for equal sides"),
            Tool::Select => {
                let mut chosen = self.selection.elements(&self.drawing);
                match (chosen.next(), chosen.next()) {
                    (Some(e), None) if e.shape == Shape::Text => Some("Enter or double-click to edit the text"),
                    (Some(e), None) if e.shape.is_box() => Some("Enter to add text"),
                    (Some(e), None) if e.picture.is_some() => Some("Shift+O for full size"),
                    (None, _) => Some("Space+drag to move the view"),
                    _ => None,
                }
            }
        }
    }

    pub(crate) fn hint(&self, ctx: &egui::Context) {
        if ctx.content_rect().width() < NARROW {
            return;
        }
        let Some(text) = self.hint_text() else { return };
        // it never takes the pointer from the canvas
        egui::Area::new(egui::Id::unique("hint")).order(egui::Order::Background).interactable(false).anchor(Align2::CENTER_TOP, vec2(0.0, DOWN)).show(ctx, |ui| {
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
            ui.weak(text);
        });
    }
}
