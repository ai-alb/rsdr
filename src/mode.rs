//! Edit, view or zen: what may be done with the drawing and how much of the interface shows.

use eframe::egui;
use vello_common::kurbo::{Point, Vec2};

use crate::app::App;
use crate::bindings::Act;
use crate::pointing::Press;
use crate::tools::Tool;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Edit,
    /// Looking only: nothing on the canvas can be changed.
    View,
    /// Only the menu and the tools are shown.
    Zen,
}

impl Mode {
    /// Whether a key still does its work. In view mode, only what changes nothing.
    pub fn allows(self, act: Act) -> bool {
        use Act::*;
        self != Mode::View
            || matches!(
                act,
                Hand | Laser | ZoomIn | ZoomOut | Actual | Fit | ShowChosen | FillChosen | Grid | Cards | Find | CopyPicture | Save | Export | Help | Palette | ViewMode | ZenMode | Theme
            )
    }
}

impl App {
    /// Change the mode, ending whatever was half done.
    pub(crate) fn set_mode(&mut self, mode: Mode) {
        if mode == self.mode {
            return;
        }
        if mode == Mode::View {
            self.finish_typing();
            self.finish_gesture();
            self.drop_growing();
            self.end_link_edit();
            self.link_box.picking = false;
            self.draft = None;
            self.shown_draft = None;
            self.set_tool(Tool::Hand);
            self.selection.clear();
        } else if self.mode == Mode::View {
            self.set_tool(Tool::Select);
        }
        self.mode = mode;
        self.revision += 1;
    }

    /// The key for a mode: into it, or back to editing.
    pub(crate) fn switch_mode(&mut self, mode: Mode) {
        self.set_mode(if self.mode == mode { Mode::Edit } else { mode });
    }

    /// The mouse in view mode: drag to move the view, open links, point with the laser.
    pub(crate) fn view_pointer(&mut self, ui: &egui::Ui, resp: &egui::Response, origin: egui::Pos2, to_drawing: impl Fn(egui::Pos2) -> Point) {
        let (space, shift, down, pressed, pressed_at, at, now) = ui.input(|i| {
            let p = &i.pointer;
            (i.key_down(egui::Key::Space), i.modifiers.shift, p.primary_down(), p.primary_pressed(), p.press_origin(), p.latest_pos(), i.time)
        });
        let pressed = pressed && resp.contains_pointer();
        let laser = self.tool == Tool::Laser && !space;
        let boxing = self.tool == Tool::ExportArea && !space;
        if pressed && !space && !boxing {
            if let Some(p) = pressed_at.or(at) {
                // a press on the mark of a link opens it
                self.press_mark(p, origin);
            }
        }
        let press = Press { space, shift, down, pressed, pressed_at, at, now };
        self.area_gesture(&press, &to_drawing);
        if self.tool == Tool::Laser {
            self.point_gesture(&press, to_drawing);
        }
        let panning = resp.dragged_by(egui::PointerButton::Middle)
            || resp.dragged_by(egui::PointerButton::Secondary)
            || (!laser && !boxing && resp.dragged_by(egui::PointerButton::Primary));
        if panning {
            let d = resp.drag_delta();
            self.view.pan(Vec2::new(d.x.into(), d.y.into()));
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        } else if resp.hovered() {
            let cursor = if boxing {
                egui::CursorIcon::Crosshair
            } else if laser {
                egui::CursorIcon::None
            } else if at.is_some_and(|p| self.over_mark(p, origin)) {
                egui::CursorIcon::PointingHand
            } else {
                egui::CursorIcon::Grab
            };
            ui.ctx().set_cursor_icon(cursor);
        }
    }
}
