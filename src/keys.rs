//! The keyboard: edit, view and tool keys.

use eframe::egui;
use vello_common::kurbo::Vec2;

use crate::app::{App, Command};
use crate::arrange::Order;
use crate::doc::{LineShape, Shape};
use crate::files::Ask;
use crate::select::Align;
use crate::tools::Tool;

/// The arrow keys, with the direction of each.
const ARROWS: [(egui::Key, f64, f64); 4] = [(egui::Key::ArrowLeft, -1.0, 0.0), (egui::Key::ArrowRight, 1.0, 0.0), (egui::Key::ArrowUp, 0.0, -1.0), (egui::Key::ArrowDown, 0.0, 1.0)];

impl App {
    /// Del: the chosen points in point mode, otherwise the selected shapes.
    fn delete_key(&mut self) {
        if self.selection.editing_points(&self.drawing) {
            self.edit(|s, d| s.delete_points(d));
        } else {
            self.edit(|s, d| s.delete(d));
        }
    }

    /// Ctrl+D: like `delete_key`.
    fn copy_key(&mut self) {
        if self.selection.editing_points(&self.drawing) {
            self.edit(|s, d| s.copy_points(d));
        } else {
            self.duplicate();
        }
    }

    /// Enter: type in the selected box or text; on a line, into point mode and out again.
    fn enter_key(&mut self) {
        if self.finish_line() || self.busy() {
            return;
        }
        if self.selection.editable_line(&self.drawing).is_some() {
            let on = !self.selection.editing_points(&self.drawing);
            self.selection.edit_points(&self.drawing, on);
        } else {
            self.type_in_selected();
        }
    }

    fn escape(&mut self) {
        if self.drop_growing() {
        } else if self.typing.is_some() {
            self.finish_typing();
        } else if self.finish_line() {
        } else if self.draft.take().is_some() {
        } else if let Some(eraser) = self.erasing.take() {
            // dropped without finishing: everything stays, only the fading goes
            if !eraser.is_empty() {
                self.revision += 1;
            }
        } else if self.selection.busy() {
            if self.selection.cancel(&mut self.drawing) {
                self.revision += 1;
            }
        } else if self.selection.editing_points(&self.drawing) {
            self.selection.edit_points(&self.drawing, false);
        } else if self.tool != Tool::Select {
            self.set_tool(Tool::Select);
        } else {
            self.selection.clear();
        }
    }

    /// Edit, view and tool keys. Returns the zoom or fit asked for.
    pub(crate) fn keys(&mut self, ctx: &egui::Context) -> Option<Command> {
        // `egui` has already taken the cursor out of the address: the selection must stay
        if self.link_box.editing && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.end_link_edit();
            return None;
        }
        // `Esc` only gives up choosing a shape to link to
        if self.link_box.picking && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.link_box.picking = false;
            return None;
        }
        // `Esc` closes the search, also after `egui` has taken the cursor out of its box
        if self.search.is_some() && self.typing.is_none() && self.chrome.export.is_none() && !self.chrome.help && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.search = None;
            return None;
        }
        // letters and Backspace typed into a name box are not commands
        if ctx.text_edit_focused() {
            return None;
        }
        // the export window takes `Esc` itself, and nothing reaches the drawing behind it
        if self.chrome.export.is_some() || self.chrome.help {
            return None;
        }
        if self.typing.is_none() && ctx.input(|i| i.key_pressed(egui::Key::F1) || i.key_pressed(egui::Key::Questionmark)) {
            self.finish_gesture();
            self.chrome.menu = false;
            self.chrome.help = true;
            return None;
        }
        // copy, cut and paste come as events of their own
        self.clipboard_keys(ctx);
        let mut open_export = false;
        let mut open_search = false;
        let mut picture_wanted = false;
        let command = ctx.input(|i| {
            let ctrl = i.modifiers.command;
            let shift = i.modifiers.shift;
            let alt = i.modifiers.alt;
            if !ctrl {
                self.finish_growing();
            }
            // Ctrl+arrows add linked boxes, Alt+arrows walk the links
            if !shift && ctrl != alt {
                for (key, x, y) in ARROWS {
                    if i.key_pressed(key) {
                        if ctrl {
                            self.grow(Vec2::new(x, y));
                        } else {
                            self.walk(Vec2::new(x, y));
                        }
                    }
                }
            }
            if i.key_pressed(egui::Key::Escape) {
                self.escape();
            }
            if ctrl {
                if shift && i.key_pressed(egui::Key::E) {
                    open_export = true;
                }
                if i.key_pressed(egui::Key::Z) {
                    if shift {
                        self.redo();
                    } else {
                        self.undo();
                    }
                }
                if i.key_pressed(egui::Key::Y) {
                    self.redo();
                }
                if i.key_pressed(egui::Key::G) {
                    if shift {
                        self.ungroup();
                    } else {
                        self.group();
                    }
                }
                if shift {
                    for (key, how) in [(egui::Key::ArrowLeft, Align::Left), (egui::Key::ArrowRight, Align::Right), (egui::Key::ArrowUp, Align::Top), (egui::Key::ArrowDown, Align::Bottom)] {
                        if i.key_pressed(key) {
                            self.align(how);
                        }
                    }
                }
                if i.modifiers.alt {
                    if i.key_pressed(egui::Key::C) {
                        self.copy_style();
                    }
                    if i.key_pressed(egui::Key::V) {
                        self.paste_style();
                    }
                }
                if shift && i.key_pressed(egui::Key::L) {
                    self.lock();
                }
                if i.key_pressed(egui::Key::F) {
                    open_search = true;
                }
                if i.key_pressed(egui::Key::K) {
                    self.ask_link();
                }
                if i.key_pressed(egui::Key::A) {
                    self.select_all();
                }
                if i.key_pressed(egui::Key::D) {
                    self.copy_key();
                }
                if i.key_pressed(egui::Key::O) {
                    self.files.ask = Some(Ask::Import);
                }
                if i.key_pressed(egui::Key::S) {
                    self.files.ask = Some(Ask::Export);
                }
            } else {
                if i.key_pressed(egui::Key::G) {
                    self.grid = !self.grid;
                }
                if i.key_pressed(egui::Key::Delete) || i.key_pressed(egui::Key::Backspace) {
                    self.delete_key();
                }
                if !shift && i.key_pressed(egui::Key::Enter) {
                    self.enter_key();
                }
                if !shift && i.key_pressed(egui::Key::S) {
                    self.edit(|s, d| s.straighten(d));
                }
                if i.key_pressed(egui::Key::OpenBracket) {
                    self.reorder(Order::Backward);
                }
                if i.key_pressed(egui::Key::CloseBracket) {
                    self.reorder(Order::Forward);
                }
                if shift && i.key_pressed(egui::Key::H) {
                    self.flip(true);
                }
                if shift && i.key_pressed(egui::Key::V) {
                    self.flip(false);
                }
                if shift && i.key_pressed(egui::Key::O) {
                    self.original_size();
                }
                let step = if shift { 10.0 } else { 1.0 };
                for (key, x, y) in ARROWS {
                    if !alt && i.key_pressed(key) {
                        self.nudge(Vec2::new(x, y) * step, i.time);
                    }
                }
            }
            if !ctrl && shift && alt && i.key_pressed(egui::Key::C) {
                picture_wanted = true;
            }
            if !ctrl && !shift {
                if i.key_pressed(egui::Key::Q) {
                    self.keep_tool = !self.keep_tool;
                }
                for (key, number, tool) in [
                    (egui::Key::H, None, Tool::Hand),
                    (egui::Key::V, Some(egui::Key::Num1), Tool::Select),
                    (egui::Key::R, Some(egui::Key::Num2), Tool::Draw(Shape::Rectangle)),
                    (egui::Key::D, Some(egui::Key::Num3), Tool::Draw(Shape::Diamond)),
                    (egui::Key::O, Some(egui::Key::Num4), Tool::Draw(Shape::Ellipse)),
                    (egui::Key::A, Some(egui::Key::Num5), Tool::Draw(Shape::Arrow)),
                    (egui::Key::L, Some(egui::Key::Num6), Tool::Draw(Shape::Line)),
                    (egui::Key::P, Some(egui::Key::Num7), Tool::Draw(Shape::Pen)),
                    (egui::Key::T, Some(egui::Key::Num8), Tool::Text),
                    (egui::Key::E, Some(egui::Key::Num0), Tool::Erase),
                ] {
                    if i.key_pressed(key) || number.is_some_and(|n| i.key_pressed(n)) {
                        // the arrow's key again: the next kind of line
                        if tool == Tool::Draw(Shape::Arrow) && self.tool == tool {
                            self.style.line = match self.style.line {
                                LineShape::Straight => LineShape::Curved,
                                LineShape::Curved => LineShape::Elbow,
                                LineShape::Elbow => LineShape::Straight,
                            };
                        }
                        self.set_tool(tool);
                    }
                }
            }
            if i.key_pressed(egui::Key::Minus) {
                Some(Command::ZoomOut)
            } else if i.key_pressed(egui::Key::Plus) || i.key_pressed(egui::Key::Equals) {
                Some(Command::ZoomIn)
            } else if (!ctrl && i.key_pressed(egui::Key::Z)) || (ctrl && i.key_pressed(egui::Key::Num0)) {
                Some(Command::Actual)
            } else if shift && i.key_pressed(egui::Key::Num2) {
                Some(Command::Chosen(false))
            } else if shift && i.key_pressed(egui::Key::Num3) {
                Some(Command::Chosen(true))
            } else if i.key_pressed(egui::Key::Exclamationmark) || (shift && i.key_pressed(egui::Key::Num1)) {
                Some(Command::Fit)
            } else {
                None
            }
        });
        // outside `input`: opening looks at the context again
        if open_export {
            self.open_export();
        }
        if open_search {
            self.open_search();
        }
        if picture_wanted {
            self.copy_as_picture(ctx);
        }
        command
    }
}
