//! Mouse and keys: draw, select, move the view; and the edits they and the buttons ask for.
//! Just over 500 lines since links; a split is due as its own change.

use std::collections::BTreeSet;
use std::sync::Arc;

use eframe::egui;
use vello_common::kurbo::{Point, Vec2};

use crate::app::{App, Command};
use crate::arrange::{self, Order};
use crate::doc::{Dash, Document, LineShape, Prop, Shape};
use crate::eraser::Eraser;
use crate::files::Ask;
use crate::links;
use crate::select::{Handle, Selection};
use crate::snap::Targets;
use crate::tools::{Draft, Tool};

impl App {
    /// A shape is being drawn, dragged or erased, so no other edit may start.
    pub(crate) fn busy(&self) -> bool {
        self.draft.is_some() || self.selection.busy() || self.erasing.is_some()
    }

    pub(crate) fn set_tool(&mut self, tool: Tool) {
        self.finish_typing();
        self.finish_gesture();
        if tool != Tool::Select {
            self.selection.clear();
        }
        self.tool = tool;
    }

    /// End the drag on the selection or with the eraser, if any, as one undo step.
    pub(crate) fn finish_gesture(&mut self) {
        self.finish_drag();
        self.settle_link();
    }

    fn finish_drag(&mut self) {
        if let Some(eraser) = self.erasing.take() {
            if let Some(before) = eraser.finish(&mut self.drawing) {
                self.history.record(before, &self.drawing.elements);
                self.revision += 1;
            }
        }
        if let Some(before) = self.selection.release() {
            self.history.record(before, &self.drawing.elements);
            // one more frame without the marquee, guides and target outline
            self.revision += 1;
        }
    }

    /// Make one change to the drawing as one undo step.
    pub(crate) fn edit(&mut self, change: impl FnOnce(&mut Selection, &mut Document) -> bool) {
        if self.busy() {
            return;
        }
        let before = self.drawing.elements.clone();
        if change(&mut self.selection, &mut self.drawing) {
            self.history.record(before, &self.drawing.elements);
            self.revision += 1;
        }
    }

    /// Arrow key move at `now` seconds; quick ones are one undo step.
    fn nudge(&mut self, by: Vec2, now: f64) {
        if self.busy() {
            return;
        }
        let before = self.drawing.elements.clone();
        let moved = if self.selection.editing_points(&self.drawing) { self.selection.nudge_points(&mut self.drawing, by) } else { self.selection.nudge(&mut self.drawing, by) };
        if moved {
            self.history.record_nudge(before, &self.drawing.elements, now);
            self.revision += 1;
        }
    }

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

    pub(crate) fn duplicate(&mut self) {
        let mut next = self.next_seed;
        self.edit(|s, d| arrange::duplicate(s, d, &mut next));
        self.next_seed = next;
    }

    pub(crate) fn reorder(&mut self, order: Order) {
        self.edit(|s, d| arrange::reorder(s, d, order));
    }

    pub(crate) fn flip(&mut self, across: bool) {
        self.edit(|s, d| arrange::flip(s, d, across));
    }

    pub(crate) fn original_size(&mut self) {
        if self.busy() {
            return;
        }
        // the key must never seem dead: say what it did, or why it did nothing
        let said = if self.selection.elements(&self.drawing).any(|e| e.picture.is_some()) {
            let before = self.revision;
            let zoom = self.view.zoom;
            self.edit(|s, d| arrange::original_size(s, d, zoom));
            if self.revision == before { "Picture is already at 100 %" } else { "Picture set to 100 %" }
        } else {
            "Shift+O: select a picture first"
        };
        self.files.note = said.into();
    }

    /// Choose a style setting: for new shapes and for the selected ones. `drag`: one of a run of
    /// values from a slider or picker at `now` seconds, which make one undo step.
    pub(crate) fn set_prop(&mut self, prop: Prop, drag: Option<f64>) {
        prop.apply(&mut self.style);
        if self.busy() {
            return;
        }
        let before = self.drawing.elements.clone();
        if arrange::restyle(&self.selection, &mut self.drawing, prop) {
            match drag {
                Some(now) => self.history.record_nudge(before, &self.drawing.elements, now),
                None => self.history.record(before, &self.drawing.elements),
            }
            self.revision += 1;
        }
    }

    pub(crate) fn undo(&mut self) {
        if !self.busy() && self.history.undo(&mut self.drawing) {
            self.selection.prune(&self.drawing);
            self.revision += 1;
        }
    }

    pub(crate) fn redo(&mut self) {
        if !self.busy() && self.history.redo(&mut self.drawing) {
            self.selection.prune(&self.drawing);
            self.revision += 1;
        }
    }

    fn select_all(&mut self) {
        if !self.busy() {
            self.set_tool(Tool::Select);
            self.selection.all(&self.drawing);
        }
    }

    /// Esc: drop what is being drawn or dragged, else go to Select, else select nothing.
    /// Enter: type in the selected box or text; on a line, into point mode and out again.
    fn enter_key(&mut self) {
        if self.busy() {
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
        if self.typing.is_some() {
            self.finish_typing();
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

    /// Mouse on the canvas, whose top left corner is at `origin`: the left button draws or
    /// selects; Hand, Space, the middle or the right button move the view.
    pub(crate) fn pointer(&mut self, ui: &egui::Ui, resp: &egui::Response, origin: egui::Pos2) {
        let view = self.view;
        let to_drawing = |p: egui::Pos2| -> Point {
            let at = p - origin;
            view.affine().inverse() * Point::new(at.x.into(), at.y.into())
        };
        // Ctrl: an end drawn or dragged does not attach to a shape. Alt: it is fixed on its spot
        let (free, fixed) = ui.input(|i| (i.modifiers.command, i.modifiers.alt));
        self.selection.free = free;
        self.selection.fixed = fixed;
        // Ctrl turns snapping the other way for as long as it is held
        let snapping = self.snap != ui.input(|i| i.modifiers.command);
        self.selection.snapping = snapping;
        let (space, shift, down, pressed, pressed_at, at) = ui.input(|i| {
            let p = &i.pointer;
            (i.key_down(egui::Key::Space), i.modifiers.shift, p.primary_down(), p.primary_pressed(), p.press_origin(), p.latest_pos())
        });

        if let Tool::Draw(shape) = self.tool {
            // the pen starts on the press, so that a tap leaves a dot
            let starts = if shape == Shape::Pen { pressed && resp.contains_pointer() } else { resp.drag_started_by(egui::PointerButton::Primary) };
            if !space && starts && self.draft.is_none() {
                // the drag starts where the button went down, not where the movement was noticed
                if let Some(p) = pressed_at.or(at) {
                    self.selection.clear();
                    let mut draft = Draft::new(shape, self.style, self.next_seed, to_drawing(p));
                    draft.snapping = snapping;
                    draft.aim(Targets::new(&self.drawing.elements, &BTreeSet::new()), view.zoom);
                    self.draft = Some(draft);
                    self.next_seed += 1;
                }
            }
        }
        if let Some(draft) = &mut self.draft {
            draft.snapping = snapping;
            // every movement since the last frame, so a quick stroke keeps its bends. A stroke with
            // pressure takes one point a frame: the gap between points is its measure of speed
            let style = draft.element().style;
            let by_speed = style.pressure && style.dash == Dash::Solid;
            if draft.element().shape == Shape::Pen && !by_speed && !pressed {
                ui.input(|i| {
                    for event in &i.events {
                        if let egui::Event::PointerMoved(p) = event {
                            draft.drag(to_drawing(*p), false, view.zoom);
                        }
                    }
                });
            }
            if let Some(p) = at {
                draft.drag(to_drawing(p), shift, view.zoom);
            }
            // also ends the shape if the release itself was never seen (window lost the mouse)
            if !down {
                let made = draft.is_meant(view.zoom).then(|| draft.element().clone());
                self.draft = None;
                if let Some(element) = made {
                    let (id, shape) = (element.id, element.shape);
                    let before = self.drawing.elements.clone();
                    self.drawing.add(element);
                    if shape.is_line() {
                        let elements = Arc::make_mut(&mut self.drawing.elements).as_mut_slice();
                        if free {
                            // an elbow arrow still needs its route
                            links::update(elements);
                        } else {
                            links::attach(elements, id, [true, true], view.zoom, fixed);
                        }
                    }
                    self.history.record(before, &self.drawing.elements);
                    self.revision += 1;
                    // the pen stays: writing takes many strokes
                    if !self.keep_tool && shape != Shape::Pen {
                        self.tool = Tool::Select;
                        self.selection.only(id);
                    }
                }
            }
        }
        // a line or arrow is shown attached while it is drawn, as it will be once let go
        let attached = self
            .draft
            .as_ref()
            .filter(|d| d.element().shape.is_line() && d.is_meant(view.zoom))
            .map(|d| links::preview(&self.drawing.elements, d.element(), view.zoom, free, fixed));
        let now = attached.as_ref().or_else(|| self.draft.as_ref().map(Draft::element));
        if now != self.shown_draft.as_deref() {
            self.shown_draft = now.map(|e| Arc::new(e.clone()));
            self.revision += 1;
        }

        // W held: moving the mouse turns the selection, no button or handle needed
        let (turn_pressed, turn_down) = ui.input(|i| {
            let first = i.events.iter().any(|e| matches!(e, egui::Event::Key { key: egui::Key::W, pressed: true, repeat: false, .. }));
            (first && !i.modifiers.command && !i.modifiers.alt, i.key_down(egui::Key::W))
        });
        if turn_pressed && self.tool == Tool::Select && !self.busy() && self.typing.is_none() && !ui.ctx().text_edit_focused() && resp.contains_pointer() {
            if let Some(p) = at {
                self.selection.turn_by_key(&self.drawing, to_drawing(p), view.zoom);
            }
        }

        // a press counts even if the button is already up again in the same frame
        if self.tool == Tool::Select && !space && pressed && resp.contains_pointer() && !self.selection.busy() {
            if let Some(p) = pressed_at.or(at) {
                // the mark of a link opens it and selects nothing
                if !self.press_mark(p, origin) {
                    self.selection.press(&self.drawing, to_drawing(p), shift, view.zoom);
                }
            }
        }
        if self.selection.busy() {
            if let Some(p) = at {
                if self.selection.drag(&mut self.drawing, to_drawing(p), shift, view.zoom) {
                    self.revision += 1;
                }
            }
            if down {
                self.drag_out();
            }
            // a turn by key ends with the key, any other drag with the button
            let held = if self.selection.keyed() { turn_down } else { down };
            if !held {
                self.finish_gesture();
            }
        }

        // as above: a press counts even if the button is already up again
        if self.tool == Tool::Erase && !space && pressed && resp.contains_pointer() && self.erasing.is_none() {
            if let Some(p) = pressed_at.or(at) {
                let (eraser, changed) = Eraser::start(&self.drawing, to_drawing(p), view.zoom);
                self.erasing = Some(eraser);
                if changed {
                    self.revision += 1;
                }
            }
        }
        if let Some(eraser) = &mut self.erasing {
            if let Some(p) = at {
                let restore = ui.input(|i| i.modifiers.alt);
                if eraser.drag(&self.drawing, to_drawing(p), view.zoom, restore) {
                    self.revision += 1;
                }
                eraser.follow(to_drawing(p), ui.input(|i| i.time));
            }
            if !down {
                self.finish_gesture();
            }
        }

        // on release, so a press that closed the text box does not open another at once
        if self.tool == Tool::Text && !space && resp.clicked() {
            if let Some(p) = at {
                self.type_at(to_drawing(p), true);
            }
        }

        if self.tool == Tool::Select && !space && resp.double_clicked_by(egui::PointerButton::Primary) {
            if let Some(p) = at.filter(|&p| !self.over_mark(p, origin)) {
                let (at, zoom) = (to_drawing(p), view.zoom);
                // on text or on nothing: type. On a line: remove the point there
                // on a pinned piece of an elbow arrow: release it
                let mut released = false;
                self.edit(|s, d| {
                    released = s.release_pin(d, at, zoom);
                    released
                });
                if !released && !self.type_at(at, false) {
                    self.edit(|s, d| s.remove_node(d, at, zoom));
                }
            }
        }

        let hand = self.tool == Tool::Hand || space;
        let panning = resp.dragged_by(egui::PointerButton::Middle)
            || resp.dragged_by(egui::PointerButton::Secondary)
            || (hand && !self.busy() && resp.dragged_by(egui::PointerButton::Primary));
        if panning {
            let d = resp.drag_delta();
            self.view.pan(Vec2::new(d.x.into(), d.y.into()));
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        } else if resp.hovered() {
            let cursor = match self.tool {
                _ if self.selection.keyed() => egui::CursorIcon::Grabbing,
                _ if hand => egui::CursorIcon::Grab,
                Tool::Draw(_) => egui::CursorIcon::Crosshair,
                // the ring is painted instead
                Tool::Erase => egui::CursorIcon::None,
                Tool::Text => egui::CursorIcon::Text,
                _ if at.is_some_and(|p| self.over_mark(p, origin)) => egui::CursorIcon::PointingHand,
                _ => at.map_or(egui::CursorIcon::Default, |p| self.select_cursor(to_drawing(p))),
            };
            ui.ctx().set_cursor_icon(cursor);
        }
    }

    /// The pointer's look over `at` with the Select tool.
    fn select_cursor(&self, at: Point) -> egui::CursorIcon {
        let zoom = self.view.zoom;
        match self.selection.handle_at(&self.drawing, at, zoom) {
            Some(Handle::Turn) => egui::CursorIcon::Grab,
            Some(Handle::Node(_) | Handle::Mid(_)) => egui::CursorIcon::Move,
            Some(Handle::Corner(_)) => {
                let from_middle = self.selection.frame(&self.drawing).map_or(Vec2::ZERO, |f| at - f.rect.center());
                if from_middle.x * from_middle.y > 0.0 {
                    egui::CursorIcon::ResizeNwSe
                } else {
                    egui::CursorIcon::ResizeNeSw
                }
            }
            None if Selection::over_shape(&self.drawing, at, zoom) => egui::CursorIcon::Move,
            None => egui::CursorIcon::Default,
        }
    }

    /// Edit, view and tool keys. Returns the zoom or fit asked for.
    pub(crate) fn keys(&mut self, ctx: &egui::Context) -> Option<Command> {
        // letters and Backspace typed into a name box are not commands
        if ctx.text_edit_focused() {
            return None;
        }
        // copy, cut and paste come as events of their own
        self.clipboard_keys(ctx);
        ctx.input(|i| {
            let ctrl = i.modifiers.command;
            let shift = i.modifiers.shift;
            if i.key_pressed(egui::Key::Escape) {
                self.escape();
            }
            if ctrl {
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
                for (key, x, y) in [
                    (egui::Key::ArrowLeft, -1.0, 0.0),
                    (egui::Key::ArrowRight, 1.0, 0.0),
                    (egui::Key::ArrowUp, 0.0, -1.0),
                    (egui::Key::ArrowDown, 0.0, 1.0),
                ] {
                    if i.key_pressed(key) {
                        self.nudge(Vec2::new(x, y) * step, i.time);
                    }
                }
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
            } else if i.key_pressed(egui::Key::Exclamationmark) || (shift && i.key_pressed(egui::Key::Num1)) {
                Some(Command::Fit)
            } else {
                None
            }
        })
    }
}
