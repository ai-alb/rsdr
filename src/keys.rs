//! The keyboard: what each key does. Which key it is: `bindings.rs`.

use eframe::egui;
use vello_common::kurbo::Vec2;

use crate::app::{App, Command};
use crate::arrange::Order;
use crate::bindings::{self, Act, Chord};
use crate::doc::{LineShape, Shape};
use crate::eyedrop::Part;
use crate::files::Ask;
use crate::mode::Mode;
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
        if self.selection.editable(&self.drawing).is_some() {
            let on = !self.selection.editing_points(&self.drawing);
            self.selection.edit_points(&self.drawing, on);
        } else if self.sole().is_some_and(|e| e.shape == Shape::Path) {
            self.files.note = "Too many points in this shape to edit them".into();
        } else {
            self.type_in_selected();
        }
    }

    fn escape(&mut self) {
        if self.picking.take().is_some() {
        } else if self.drop_growing() {
        } else if self.typing.is_some() {
            self.finish_typing();
        } else if self.finish_line() {
        } else if self.draft.take().is_some() {
        } else if self.lasso.take().is_some() {
        } else if self.text_drag.take().is_some() {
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

    fn choose_tool(&mut self, tool: Tool) {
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

    /// Arrows: Ctrl adds linked boxes, Alt walks the links, alone or with Shift they nudge.
    fn arrow_key(&mut self, chord: Chord, time: f64) {
        for (key, x, y) in ARROWS {
            if chord.key != key {
                continue;
            }
            if !chord.shift && chord.ctrl != chord.alt {
                if chord.ctrl {
                    self.grow(Vec2::new(x, y));
                } else {
                    self.walk(Vec2::new(x, y));
                }
            } else if !chord.ctrl && !chord.alt {
                self.nudge(Vec2::new(x, y) * if chord.shift { 10.0 } else { 1.0 }, time);
            }
        }
    }

    /// Do what a key stands for. Returns the zoom or fit asked for.
    pub(crate) fn run(&mut self, act: Act, ctx: &egui::Context) -> Option<Command> {
        match act {
            Act::Hand => self.choose_tool(Tool::Hand),
            Act::Select => self.choose_tool(Tool::Select),
            Act::Rectangle => self.choose_tool(Tool::Draw(Shape::Rectangle)),
            Act::Diamond => self.choose_tool(Tool::Draw(Shape::Diamond)),
            Act::Ellipse => self.choose_tool(Tool::Draw(Shape::Ellipse)),
            Act::Arrow => self.choose_tool(Tool::Draw(Shape::Arrow)),
            Act::Line => self.choose_tool(Tool::Draw(Shape::Line)),
            Act::Frame => self.choose_tool(Tool::Draw(Shape::Frame)),
            Act::Pen => self.choose_tool(Tool::Draw(Shape::Pen)),
            Act::Text => self.choose_tool(Tool::Text),
            Act::Eraser => self.choose_tool(Tool::Erase),
            Act::Note => self.choose_tool(Tool::Note),
            Act::Bucket => self.choose_tool(Tool::Bucket),
            Act::Lasso => self.choose_tool(Tool::Lasso),
            Act::Laser => self.choose_tool(Tool::Laser),
            Act::EyeStroke => self.pick_colour(Part::Stroke, false),
            Act::EyeFill => self.pick_colour(Part::Background, false),
            Act::AutoShape => self.choose_tool(Tool::AutoShape),
            Act::KeepTool => self.keep_tool = !self.keep_tool,
            Act::ZoomIn => return Some(Command::ZoomIn),
            Act::ZoomOut => return Some(Command::ZoomOut),
            Act::Actual => return Some(Command::Actual),
            Act::Fit => return Some(Command::Fit),
            Act::ShowChosen => return Some(Command::Chosen(false)),
            Act::FillChosen => return Some(Command::Chosen(true)),
            Act::Grid => self.grid = !self.grid,
            Act::ViewMode => self.switch_mode(Mode::View),
            Act::ZenMode => self.switch_mode(Mode::Zen),
            Act::Stats => self.stats = !self.stats,
            Act::Cards => self.autohide = !self.autohide,
            Act::Find => self.open_search(),
            Act::Undo => self.undo(),
            Act::Redo => self.redo(),
            Act::Duplicate => self.copy_key(),
            Act::Delete => self.delete_key(),
            Act::SelectAll => self.select_all(),
            Act::CopyPicture => self.copy_as_picture(ctx),
            Act::CopyStyle => self.copy_style(),
            Act::PasteStyle => self.paste_style(),
            Act::Link => self.ask_link(),
            Act::Lock => self.lock(),
            Act::Edit => self.enter_key(),
            Act::Straighten => self.edit(|s, d| s.straighten(d)),
            Act::SwitchShape => self.edit(|s, d| s.switch_shape(d)),
            Act::FullSize => self.original_size(),
            // held while the mouse moves: `holds.rs`
            Act::ShareSize => self.window_share_size(),
            Act::ShowWhole if self.can_reset_crop() => self.reset_crop(),
            Act::ShowWhole => self.files.note = "Select a cropped picture first".into(),
            Act::Rotate | Act::Resize => {}
            Act::Lower => self.reorder(Order::Backward),
            Act::Raise => self.reorder(Order::Forward),
            Act::ToBack => self.reorder(Order::Back),
            Act::ToFront => self.reorder(Order::Front),
            Act::MirrorAcross => self.flip(true),
            Act::MirrorDown => self.flip(false),
            Act::Group => self.group(),
            Act::TextSmaller => self.step_text(false),
            Act::TextLarger => self.step_text(true),
            Act::WrapFrame => self.wrap_in_frame(),
            Act::Fonts => self.open_font_list(),
            Act::Picture => self.files.ask = Some(Ask::Picture),
            Act::Theme => self.set_dark(ctx, !self.dark),
            Act::Snap => {
                self.snap = !self.snap;
                self.files.note = if self.snap { "Snapping on" } else { "Snapping off" }.into();
            }
            Act::Ungroup => self.ungroup(),
            Act::AlignLeft => self.align(Align::Left),
            Act::AlignRight => self.align(Align::Right),
            Act::AlignTop => self.align(Align::Top),
            Act::AlignBottom => self.align(Align::Bottom),
            Act::Open => self.files.ask = Some(Ask::Import),
            Act::Save => self.files.ask = Some(Ask::Export),
            Act::Export => self.open_export(),
            Act::Palette => self.open_palette(),
            Act::Library => self.open_library(),
            Act::Help => {
                if self.typing.is_none() {
                    self.finish_gesture();
                    self.chrome.menu = false;
                    self.chrome.help = true;
                }
            }
        }
        None
    }

    /// Edit, view and tool keys. Returns the zoom or fit asked for.
    pub(crate) fn keys(&mut self, ctx: &egui::Context) -> Option<Command> {
        // `Tab` was held back from `egui` in `raw_input_hook`
        let tab = std::mem::take(&mut self.chrome.tab);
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
        // `Esc` gives up the box and brings the export window back; taken out of the input, or
        // the window would close on it at once
        if self.tool == Tool::ExportArea && !self.chrome.covered() && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            self.leave_area();
            self.reopen_export();
            return None;
        }
        // `Esc` closes the search, also after `egui` has taken the cursor out of its box
        if self.search.is_some() && self.typing.is_none() && !self.chrome.covered() && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.search = None;
            return None;
        }
        // letters and Backspace typed into a name box are not commands
        if ctx.text_edit_focused() {
            return None;
        }
        // a window over the drawing takes `Esc` itself, and nothing reaches the drawing behind it
        if self.chrome.covered() {
            return None;
        }
        // copy, cut and paste come as events of their own
        if self.mode != Mode::View {
            self.clipboard_keys(ctx);
        }
        let (mut pressed, ctrl, time) = ctx.input(|i| (bindings::pressed(&i.events), i.modifiers.command, i.time));
        if tab {
            pressed.push(Chord::new(egui::Key::Tab, false, false, false));
        }
        if !ctrl {
            self.finish_growing();
        }
        let mut command = None;
        for chord in pressed {
            if chord.key == egui::Key::Escape {
                self.escape();
            } else if let Some(act) = self.keymap.act(chord) {
                if !self.mode.allows(act) {
                    continue;
                }
                command = self.run(act, ctx).or(command);
                // the window takes the keys from here on
                if self.chrome.covered() {
                    break;
                }
            } else if matches!(chord.key, egui::Key::PageUp | egui::Key::PageDown) && !chord.ctrl && !chord.alt {
                // a screen up or down, with Shift left or right
                let by = if chord.key == egui::Key::PageUp { 1.0 } else { -1.0 };
                command = Some(if chord.shift { Command::Page(by, 0.0) } else { Command::Page(0.0, by) });
            } else if self.mode != Mode::View {
                self.arrow_key(chord, time);
            }
        }
        command
    }
}
