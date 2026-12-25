//! The line under the toolbar: what keys and drags do right now. Only things that work.
//! A key is written `{Key}` and drawn in a box.
//! Once the keys in use are put in, `OPEN` and `SHUT` mark them: a key may itself be `{` or `}`.

use crate::mode::Mode;
use eframe::egui::{self, vec2, Align2};

use crate::app::App;
use crate::bindings::Act;
use crate::doc::{LineShape, Shape};
use crate::select::any_locked;
use crate::tools::Tool;

/// Below the toolbar.
const DOWN: f32 = 72.0;
/// A narrower window has the drawing tabs there.
const NARROW: f32 = 900.0;

/// Round a key to be boxed. No key is labelled with either.
const OPEN: char = '\u{1}';
const SHUT: char = '\u{2}';

/// The keys the texts below are written with, as far as they can be changed.
const WRITTEN: [(&str, Act); 16] = [
    ("{Enter}", Act::Edit), ("{Ctrl+K}", Act::Link), ("{W}", Act::Rotate), ("{Shift+O}", Act::FullSize), ("{Del}", Act::Delete), ("{Ctrl+D}", Act::Duplicate),
    ("{S}", Act::Straighten), ("{C}", Act::SwitchShape), ("{A}", Act::Arrow), ("{Ctrl+F}", Act::Find), ("{Ctrl+G}", Act::Group), ("{Ctrl+Shift+G}", Act::Ungroup), ("{Shift+3}", Act::FillChosen), ("{X}", Act::Resize), ("{Shift+P}", Act::ShareSize), ("{Shift+C}", Act::ShowWhole),
];

impl App {
    /// Each marked key replaced by the one in use now.
    fn with_own_keys(&self, text: &str) -> String {
        // one pass, so a key that reads like another mark is not replaced again
        let mut out = String::with_capacity(text.len());
        for (i, part) in text.split(['{', '}']).enumerate() {
            if i % 2 == 0 {
                out.push_str(part);
                continue;
            }
            let written = WRITTEN.iter().find(|(mark, _)| mark.trim_matches(['{', '}']) == part);
            let now = written.map(|&(_, act)| self.keymap.label(act));
            let key = match &now {
                Some(now) if now.is_empty() => "no key",
                Some(now) => now,
                None => part,
            };
            out.push(OPEN);
            out.push_str(key);
            out.push(SHUT);
        }
        out
    }

    fn hint_text(&self) -> Option<&'static str> {
        if self.draft.as_ref().is_some_and(|d| d.clicking) {
            return Some("Click to set a point; double-click, {Enter} or {Esc} to finish");
        }
        if self.typing.is_some() {
            return Some("{Esc} or {Ctrl+Enter} to finish");
        }
        if self.link_box.picking {
            return Some("Click the shape to link to; {Esc} to cancel");
        }
        if self.picking.is_some() {
            return Some("Click the canvas to take its colour; {Alt} for stroke instead of background or back; {Esc} to cancel");
        }
        match self.tool {
            Tool::Hand => Some("Drag to move the view"),
            Tool::AutoShape => Some("Draw a box, diamond, oval, triangle, star, line or arrow in one stroke; anything else stays freehand"),
            Tool::Lasso => Some("Drag a loop round shapes; hold {Shift} to add"),
            Tool::Laser => Some("Drag to point; the trail fades and is not saved"),
            Tool::Text => Some("Click to type, or drag to set the width; {Esc} to leave the tool"),
            Tool::Erase => Some("Hold {Alt} to unmark"),
            Tool::Note => Some("Click for a note or drag to size it (Shift: any shape), then type; {Esc} to finish"),
            Tool::Crop(_) => Some("Drag an edge or corner to crop, inside to move the crop; {Esc} or a click outside finishes; {Shift+C}: show the whole picture; right-click: delete the hidden parts"),
            Tool::ExportArea => Some("Drag a box round the part to export; {Esc} to go back"),
            Tool::Bucket => Some("Click inside a shape to fill it with the chosen background"),
            Tool::Draw(Shape::Pen) => Some("Drag to draw, release to finish"),
            Tool::Draw(Shape::Arrow) => Some("Drag, or click point by point; {A} again for the next arrow type; {Alt} fixes an end on its spot, {Ctrl} leaves it unattached, {X} links the text or picture itself"),
            Tool::Draw(Shape::Line) => Some("Drag, or click point by point; hold {Shift} for 15\u{b0} steps"),
            Tool::Draw(Shape::Frame) => Some("Drag round shapes; what is inside goes in the frame and moves with it; double-click its name to change it"),
            Tool::Draw(_) => Some("Drag to draw; hold {Shift} for equal sides"),
            Tool::Select => {
                if self.selection.growing() {
                    return Some("Move away from the middle to enlarge, towards it to shrink, {Shift} for 10 % steps; release {X} to finish, {Esc} to cancel");
                }
                if self.selection.keyed() {
                    return Some("Move to rotate, {Shift} for 15\u{b0} steps; release {W} to finish, {Esc} to cancel");
                }
                let mut chosen = self.selection.elements(&self.drawing);
                match (chosen.next(), chosen.next()) {
                    (Some(e), None) if e.shape == Shape::Text => Some("{Enter} or double-click to edit the text; drag a side dot to set the width; hold {W} and move to rotate; {Ctrl+K} link"),
                    (Some(e), None) if e.shape.is_box() => Some("{Enter} to add text; {Ctrl}+arrows adds a linked box, {Alt}+arrows follows links; {C} other shape; {W} rotates; {Ctrl+K} link"),
                    (Some(e), None) if e.picture.is_some() => Some("{Ctrl}+drag for the file; {Shift+O} full size, {Shift+P} 30 %; hold {X} to resize, {W} to rotate"),
                    (Some(e), None) if e.shape == Shape::Path && self.selection.editing_points(&self.drawing) => Some("Drag a point, or a small one to bend; {Shift}+click chooses more; {Del} deletes, {Ctrl+D} adds a point after; {Esc} to finish"),
                    (Some(e), None) if e.shape == Shape::Path => Some("{Enter} edits points; hold {W} and move to rotate; {Ctrl+K} link"),
                    (Some(_), None) if self.selection.editing_points(&self.drawing) => Some("Click a point, {Shift} adds; drag, {Del} deletes, {Ctrl+D} copies; {Esc} to finish"),
                    (Some(e), None) if e.shape.is_line() => Some(if e.style.line == LineShape::Elbow {
                        "Drag a piece to move it, double-click to release it or to add text"
                    } else if e.mid.is_empty() {
                        "Drag a dot to move or add a point, with {Shift} for 15\u{b0} steps; double-click the line for text, an arrow's end for its head; {Enter} edits points"
                    } else {
                        "Drag a dot to move or add a point, double-click a point to remove it, the line for text; {S} straightens, {Enter} edits points"
                    }),
                    (None, _) if any_locked(&self.drawing) => Some("{Space}+drag to move the view; right-click a locked shape to unlock it"),
                    (None, _) => Some("{Space}+drag to move the view; {Ctrl+F} finds text"),
                    _ => Some("Hold {W} and move to rotate; {Ctrl+G} group, {Ctrl+Shift+G} ungroup; {Shift+3} zooms to them"),
                }
            }
        }
    }

    pub(crate) fn hint(&self, ctx: &egui::Context) {
        // the box tool works in view mode too, and needs its line there
        let wanted = self.tool == Tool::ExportArea || (self.hints && self.mode == Mode::Edit);
        if !wanted || ctx.content_rect().width() < NARROW {
            return;
        }
        let Some(text) = self.hint_text() else { return };
        let text = self.with_own_keys(text);
        // it never takes the pointer from the canvas
        egui::Area::new(egui::Id::unique("hint")).order(egui::Order::Background).interactable(false).anchor(Align2::CENTER_TOP, vec2(0.0, DOWN)).show(ctx, |ui| {
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                // a marked key is drawn in a box
                for (i, part) in text.split([OPEN, SHUT]).enumerate() {
                    if i % 2 == 0 {
                        ui.weak(part);
                    } else {
                        let line = ui.visuals().widgets.noninteractive.bg_stroke;
                        egui::Frame::new().stroke(line).corner_radius(4.0).inner_margin(egui::Margin::symmetric(4, 1)).show(ui, |ui| ui.weak(part));
                    }
                }
            });
        });
    }
}
