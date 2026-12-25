//! A little over 500 lines: everything the mouse does to the drawing is in one place.
//! Mouse: draw, select, move the view; and the edits the keys and buttons ask for.

use std::sync::Arc;

use eframe::egui;
use vello_common::kurbo::{Point, Rect, Vec2};

use crate::mode::Mode;
use crate::app::App;
use crate::bindings::Act;
use crate::arrange::{self, Order};
use crate::doc::{Document, Element, Head, Prop, Shape};
use crate::eraser::Eraser;
use crate::pointing::Press;
use crate::select::{Align, Handle, Selection};
use crate::flowchart;
use crate::geom;
use crate::tools::Tool;

/// An arrow end without a head gets one, like that of the other end if it has one; an end with
/// a head loses it. False if `at` is not on an end of the one selected arrow.
fn toggle_head(selection: &Selection, drawing: &mut Document, at: Point, zoom: f64) -> bool {
    let start = match selection.handle_at(drawing, at, zoom) {
        Some(Handle::Node(n)) => n,
        _ => return false,
    };
    // its own block: the walk over the drawing must be over before the drawing changes
    let e = {
        let mut chosen = selection.elements(drawing);
        match (chosen.next(), chosen.next()) {
            (Some(e), None) => e.clone(),
            _ => return false,
        }
    };
    if e.shape != Shape::Arrow || (start != 0 && start != e.mid.len() + 1) {
        return false;
    }
    let mut new = Element::clone(&e);
    let (end, other) = if start == 0 { (&mut new.style.tail, new.style.head) } else { (&mut new.style.head, new.style.tail) };
    *end = match (*end, other) {
        (Head::None, Head::None) => Head::Open,
        (Head::None, other) => other,
        _ => Head::None,
    };
    let Some(slot) = Arc::make_mut(&mut drawing.elements).iter_mut().find(|e| e.id == new.id) else { return false };
    *slot = Arc::new(new);
    true
}

/// Screen points kept between the window's edge and a shape brought into view.
const REVEAL_ROOM: f64 = 80.0;

impl App {
    /// A shape is being drawn, dragged or erased, so no other edit may start.
    pub(crate) fn busy(&self) -> bool {
        self.draft.is_some() || self.selection.busy() || self.erasing.is_some() || self.lasso.is_some() || self.crop_grab.is_some() || self.area_drag.is_some() || self.text_drag.is_some()
    }

    /// The mouse is in the middle of a change. Unlike `busy`, not so between the clicks of a
    /// line: the drawing is whole then, so it is saved and the hidden cards can be shown.
    pub(crate) fn dragging(&self) -> bool {
        self.draft.as_ref().is_some_and(|d| !d.clicking) || self.selection.busy() || self.erasing.is_some() || self.crop_grab.is_some() || self.area_drag.is_some() || self.text_drag.is_some()
    }

    pub(crate) fn set_tool(&mut self, tool: Tool) {
        self.finish_typing();
        self.finish_gesture();
        // the lasso adds to the selection while Shift is held, and the selection can still be
        // exported after the box tool
        if !matches!(tool, Tool::Select | Tool::Lasso | Tool::ExportArea) {
            self.selection.clear();
        }
        self.lasso = None;
        self.area_drag = None;
        self.text_drag = None;
        self.picking = None;
        self.tool = tool;
    }

    /// End the drag on the selection or with the eraser, if any, as one undo step.
    pub(crate) fn finish_gesture(&mut self) {
        self.end_crop();
        self.finish_line();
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
            crate::frames::resized(std::sync::Arc::make_mut(&mut self.drawing.elements).as_mut_slice(), &before);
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
    pub(crate) fn nudge(&mut self, by: Vec2, now: f64) {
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

    /// The one selected element, if exactly one is.
    fn one_chosen(&self) -> Option<u64> {
        let mut chosen = self.selection.elements(&self.drawing);
        match (chosen.next(), chosen.next()) {
            (Some(e), None) => Some(e.id),
            _ => None,
        }
    }

    /// Ctrl+arrow: a linked box next to the selected one, shown until Ctrl is let go. The same
    /// way again adds another beside it.
    pub(crate) fn grow(&mut self, way: Vec2) {
        if self.busy() {
            return;
        }
        let Some(source) = self.one_chosen() else { return };
        let Some(pending) = flowchart::grow(&self.drawing, source, way, self.style.head, self.grown.as_ref(), &mut self.next_seed) else { return };
        let area = pending.area();
        self.grown = Some(pending);
        self.revision += 1;
        if let Some(area) = area {
            self.bring_into_view(area);
        }
    }

    /// Ctrl was let go: the boxes shown go into the drawing and the first is selected.
    pub(crate) fn finish_growing(&mut self) {
        let Some(pending) = self.grown.take() else { return };
        self.revision += 1;
        // another drawing may be open by now, or the box deleted
        if !self.drawing.elements.iter().any(|e| e.id == pending.source) {
            return;
        }
        let first = pending.first();
        let mut added = false;
        self.edit(|_, d| {
            for e in &pending.made {
                d.add((**e).clone());
            }
            let ids: Vec<u64> = pending.made.iter().map(|e| e.id).collect();
            crate::frames::adopt(std::sync::Arc::make_mut(&mut d.elements).as_mut_slice(), &ids, None);
            added = true;
            added
        });
        if let Some(first) = first.filter(|_| added) {
            self.selection.only(first);
        }
    }

    /// `Esc` while boxes are shown: none is added.
    pub(crate) fn drop_growing(&mut self) -> bool {
        let dropped = self.grown.take().is_some();
        if dropped {
            self.revision += 1;
        }
        dropped
    }

    /// Select only the grouped shape under `at`, if more than it is selected. `false`: there is
    /// no such shape.
    fn pick_in_group(&mut self, at: Point, zoom: f64) -> bool {
        if self.busy() {
            return false;
        }
        let Some(id) = geom::pick(&self.drawing.elements, at, 8.0 / zoom) else { return false };
        let grouped = self.drawing.elements.iter().any(|e| e.id == id && !e.groups.is_empty());
        let several = self.selection.len() > 1 && self.selection.elements(&self.drawing).any(|e| e.id == id);
        if grouped && several {
            self.selection.only(id);
        }
        grouped && several
    }

    /// Alt+arrow: select the linked shape in that direction.
    pub(crate) fn walk(&mut self, way: Vec2) {
        if self.busy() {
            return;
        }
        let Some(found) = self.one_chosen().and_then(|id| flowchart::walk(&self.drawing, id, way)) else { return };
        self.selection.only(found);
        if let Some(area) = self.drawing.elements.iter().find(|e| e.id == found).map(|e| e.rect()) {
            self.bring_into_view(area);
        }
    }

    /// Move the view as little as needed to have `area` of the drawing in it.
    fn bring_into_view(&mut self, area: Rect) {
        let shown = self.view.affine().transform_rect_bbox(area);
        // past the near edge wins over past the far one, for a shape larger than the window
        let shift = |from: f64, to: f64, room: f64| {
            if from < REVEAL_ROOM {
                REVEAL_ROOM - from
            } else if to > room - REVEAL_ROOM {
                (room - REVEAL_ROOM - to).max(REVEAL_ROOM - from)
            } else {
                0.0
            }
        };
        self.view.pan(Vec2::new(shift(shown.x0, shown.x1, self.canvas_size.width), shift(shown.y0, shown.y1, self.canvas_size.height)));
    }

    pub(crate) fn duplicate(&mut self) {
        let mut next = self.next_seed;
        self.edit(|s, d| arrange::duplicate(s, d, &mut next));
        self.next_seed = next;
    }

    pub(crate) fn group(&mut self) {
        let mut next = self.next_seed;
        self.edit(|s, d| s.group(d, &mut next));
        self.next_seed = next;
    }

    pub(crate) fn ungroup(&mut self) {
        self.edit(|s, d| s.ungroup(d));
    }

    /// Letters a step larger or smaller: those selected, else those of new shapes.
    pub(crate) fn step_text(&mut self, larger: bool) {
        if self.selection.elements(&self.drawing).next().is_none() {
            self.style.size = arrange::stepped(self.style.size, larger);
            self.files.note = format!("Text size {}", self.style.size).into();
        } else {
            self.edit(|s, d| arrange::step_text(s, d, larger));
        }
    }

    /// A new frame round the selection, which is then selected.
    pub(crate) fn wrap_in_frame(&mut self) {
        let id = self.next_seed;
        let style = crate::tools::frame_style(self.style);
        let mut made = false;
        self.edit(|s, d| {
            let ids: Vec<u64> = s.elements(d).map(|e| e.id).collect();
            made = crate::frames::wrap(std::sync::Arc::make_mut(&mut d.elements), &ids, id, style);
            if made {
                s.choose([id]);
            }
            made
        });
        if made {
            self.next_seed += 1;
        }
    }

    /// Select what is in the frame; `release` also takes it out of the frame.
    pub(crate) fn frame_contents(&mut self, members: Vec<u64>, release: bool) {
        if release {
            self.edit(|s, d| {
                crate::frames::release(std::sync::Arc::make_mut(&mut d.elements).as_mut_slice(), &members);
                s.choose(members);
                true
            });
        } else if !self.busy() {
            self.selection.choose(members);
        }
    }

    pub(crate) fn lock(&mut self) {
        self.edit(|s, d| s.lock(d));
    }

    pub(crate) fn unlock_all(&mut self) {
        self.set_tool(Tool::Select);
        self.edit(|s, d| s.unlock_all(d));
    }

    pub(crate) fn align(&mut self, how: Align) {
        self.edit(|s, d| s.align(d, how));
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
            self.centre_pictures();
            if self.revision == before { "Picture is already at 100 %" } else { "Picture set to 100 %" }
        } else {
            "Shift+O: select a picture first"
        };
        self.files.note = said.into();
    }

    /// Selected pictures to at most this share of the window, at the zoom in use.
    pub(crate) fn window_share_size(&mut self) {
        const SHARE: f64 = 0.3;
        // between pictures, in screen points
        const GAP: f64 = 16.0;
        if self.busy() {
            return;
        }
        if !self.selection.elements(&self.drawing).any(|e| e.picture.is_some()) {
            self.files.note = "Select a picture first".into();
            return;
        }
        let zoom = self.view.zoom;
        let room = Vec2::new(self.canvas_size.width, self.canvas_size.height) * SHARE / zoom;
        let before = self.revision;
        self.edit(|s, d| arrange::fit_together(s, d, room, GAP / zoom));
        self.centre_pictures();
        self.files.note = if self.revision == before { "Picture is already at 30 %" } else { "Picture set to 30 % of the window" }.into();
    }

    /// Bring the selected pictures to the middle of the window: resized about their own
    /// middles, they can be out of view.
    fn centre_pictures(&mut self) {
        let pictures = self.selection.elements(&self.drawing).filter(|e| e.picture.is_some());
        if let Some(area) = pictures.map(|e| geom::bounds(e)).reduce(|a, b| a.union(b)) {
            let middle = Vec2::new(self.canvas_size.width / 2.0, self.canvas_size.height / 2.0);
            self.view.offset = middle - area.center().to_vec2() * self.view.zoom;
        }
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

    pub(crate) fn select_all(&mut self) {
        if !self.busy() {
            self.set_tool(Tool::Select);
            self.selection.all(&self.drawing);
        }
    }

    /// Esc: drop what is being drawn or dragged, else go to Select, else select nothing.
    /// Mouse on the canvas, whose top left corner is at `origin`: the left button draws or
    /// selects; Hand, Space, the middle or the right button move the view.
    pub(crate) fn pointer(&mut self, ui: &egui::Ui, resp: &egui::Response, origin: egui::Pos2) {
        let view = self.view;
        let to_drawing = |p: egui::Pos2| -> Point {
            let at = p - origin;
            view.affine().inverse() * Point::new(at.x.into(), at.y.into())
        };
        if self.mode == Mode::View {
            self.view_pointer(ui, resp, origin, to_drawing);
            return;
        }
        self.bucket_pick(ui);
        // the eyedropper has the mouse to itself
        if self.picking.is_some() {
            self.pick_gesture(ui, resp, origin);
            return;
        }
        // Ctrl: an end drawn or dragged does not attach to a shape. Alt: it is fixed on its spot
        let (free, fixed) = ui.input(|i| (i.modifiers.command, i.modifiers.alt));
        // none attaches while the menu has that off
        self.selection.free = free || !self.binding;
        self.selection.fixed = fixed;
        // the resize key (X), free while an end is drawn or dragged: the end takes a text or
        // picture itself, not the shape it lies on
        let keys = self.keymap.keys(Act::Resize);
        self.selection.label = ui.input(|i| keys.iter().flatten().any(|c| i.key_down(c.key)));
        // Ctrl turns snapping the other way for as long as it is held
        let snapping = self.snap != ui.input(|i| i.modifiers.command);
        self.selection.snapping = snapping;
        let (space, shift, down, pressed, pressed_at, at) = ui.input(|i| {
            let p = &i.pointer;
            (i.key_down(egui::Key::Space), i.modifiers.shift, p.primary_down(), p.primary_pressed(), p.press_origin(), p.latest_pos())
        });

        // another tool gives up choosing a shape to link to
        self.link_box.picking &= self.tool == Tool::Select;
        self.file_drag(ui.ctx(), down, at);
        self.context_menu(resp, to_drawing);

        // asked before a line is ended: the double-click that ends it must not also edit it
        let selecting = self.tool == Tool::Select;
        self.draw_gesture(ui, resp, to_drawing, snapping);

        let key_down = self.key_holds(ui, resp, at.map(to_drawing));

        // a press counts even if the button is already up again in the same frame
        if self.tool == Tool::Select && !space && pressed && resp.contains_pointer() && !self.selection.busy() {
            if let Some(p) = pressed_at.or(at) {
                if self.link_box.picking {
                    self.pick_link(to_drawing(p));
                } else if !self.press_mark(p, origin) && !self.press_for_file(p, to_drawing(p), free) {
                    // (the mark of a link opens it and selects nothing)
                    self.selection.press(&self.drawing, to_drawing(p), shift, view.zoom);
                }
            }
        }
        if self.selection.busy() {
            if let Some(p) = at {
                // `Alt` as the move starts: a copy is dragged
                if fixed && self.selection.drag_copies(&mut self.drawing, to_drawing(p), view.zoom, &mut self.next_seed) {
                    self.revision += 1;
                }
                if self.selection.drag(&mut self.drawing, to_drawing(p), shift, view.zoom) {
                    self.revision += 1;
                }
            }
            if down {
                self.drag_out();
            }
            // a gesture by key ends with the key, any other drag with the button
            let held = if self.selection.keyed() { key_down } else { down };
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

        let now = ui.input(|i| i.time);
        let press = Press { space, shift, down, pressed: pressed && resp.contains_pointer(), pressed_at, at, now };
        self.crop_gesture(&press, &to_drawing);
        self.area_gesture(&press, &to_drawing);
        self.point_gesture(&press, to_drawing);

        self.text_gesture(&press, resp.clicked(), &to_drawing);

        if self.tool == Tool::Bucket && !space && resp.clicked() {
            if let Some(p) = at {
                self.pour(to_drawing(p));
            }
        }

        if selecting && !space && resp.double_clicked_by(egui::PointerButton::Primary) {
            if let Some(p) = at.filter(|&p| !self.over_mark(p, origin)) {
                let (at, zoom) = (to_drawing(p), view.zoom);
                // on a shape of a selected group: that one alone
                if self.pick_in_group(at, zoom) {
                    return;
                }
                // on text, a shape, a line or nothing: type. On a point of a line: remove it
                // on a pinned piece of an elbow arrow: release it
                let mut released = false;
                self.edit(|s, d| {
                    released = s.release_pin(d, at, zoom);
                    released
                });
                // on an end of the selected arrow: put its head on or take it off
                let mut toggled = false;
                if !released {
                    self.edit(|s, d| {
                        toggled = toggle_head(s, d, at, zoom);
                        toggled
                    });
                }
                // on a point of the selected line: remove it. Elsewhere on a line: its label
                let mut removed = false;
                if !released && !toggled {
                    self.edit(|s, d| {
                        removed = s.remove_node(d, at, zoom);
                        removed
                    });
                }
                if !released && !toggled && !removed {
                    self.type_at(at, false);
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
                Tool::Draw(_) | Tool::AutoShape | Tool::Note | Tool::Bucket | Tool::Lasso | Tool::ExportArea => egui::CursorIcon::Crosshair,
                // the ring is painted instead
                Tool::Erase | Tool::Laser => egui::CursorIcon::None,
                Tool::Text => egui::CursorIcon::Text,
                Tool::Crop(id) => at.map_or(egui::CursorIcon::Default, |p| self.crop_cursor(id, to_drawing(p))),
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
            Some(Handle::Side(_)) => egui::CursorIcon::ResizeHorizontal,
            Some(Handle::Node(_) | Handle::Control(_) | Handle::Mid(_)) => egui::CursorIcon::Move,
            Some(Handle::Corner(_)) => {
                let from_middle = self.selection.frame(&self.drawing).map_or(Vec2::ZERO, |f| at - f.rect.center());
                if from_middle.x * from_middle.y > 0.0 {
                    egui::CursorIcon::ResizeNwSe
                } else {
                    egui::CursorIcon::ResizeNeSw
                }
            }
            None if Selection::over_shape(&self.drawing, at, zoom) || self.selection.in_frame(&self.drawing, at) => egui::CursorIcon::Move,
            None => egui::CursorIcon::Default,
        }
    }
}
