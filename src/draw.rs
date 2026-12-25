//! Making shapes with the drawing tools: drag one out, or, for a line or arrow, click it point
//! by point.

use std::collections::BTreeSet;
use std::sync::Arc;

use eframe::egui;
use vello_common::kurbo::Point;

use crate::app::App;
use crate::doc::{Dash, Element, Shape};
use crate::links;
use crate::snap::Targets;
use crate::tools::{Draft, Tool};

impl App {
    /// Once a frame: the left button and the drawing tool.
    pub(crate) fn draw_gesture(&mut self, ui: &egui::Ui, resp: &egui::Response, to_drawing: impl Fn(egui::Pos2) -> Point, snapping: bool) {
        let view = self.view;
        // Ctrl: an end does not attach to a shape. Alt: it is fixed on its spot
        let (free, fixed) = (self.selection.free, self.selection.fixed);
        let label = self.selection.label;
        let (space, shift, down, pressed, pressed_at, at) = ui.input(|i| {
            let p = &i.pointer;
            (i.key_down(egui::Key::Space), i.modifiers.shift, p.primary_down(), p.primary_pressed(), p.press_origin(), p.latest_pos())
        });
        let clicked = !space && resp.clicked_by(egui::PointerButton::Primary);
        // the click that starts a line must not also set its second point
        let mut started = false;

        // `Draw to shape` draws with the pen, and looks at the stroke when it ends
        let drawing = match self.tool {
            Tool::Draw(shape) => Some(shape),
            Tool::AutoShape => Some(Shape::Pen),
            _ => None,
        };
        if let Some(shape) = drawing {
            // the pen starts on the press, so that a tap leaves a dot
            let starts = if shape == Shape::Pen { pressed && resp.contains_pointer() } else { resp.drag_started_by(egui::PointerButton::Primary) };
            let clicking = shape.is_line() && clicked;
            if !space && (starts || clicking) && self.draft.is_none() {
                // a drag starts where the button went down, not where the movement was noticed
                if let Some(p) = pressed_at.or(at) {
                    self.selection.clear();
                    let mut draft = Draft::new(shape, self.style, self.next_seed, to_drawing(p));
                    draft.snapping = snapping;
                    draft.clicking = clicking;
                    draft.aim(Targets::new(&self.drawing.elements, &BTreeSet::new()), view.zoom);
                    self.draft = Some(draft);
                    self.next_seed += 1;
                    started = true;
                }
            }
        }
        if self.tool == Tool::Note && !space {
            if resp.drag_started_by(egui::PointerButton::Primary) && self.draft.is_none() && self.typing.is_none() {
                if let Some(p) = pressed_at.or(at) {
                    self.selection.clear();
                    let mut draft = Draft::note(self.style, self.next_seed, to_drawing(p));
                    draft.snapping = snapping;
                    draft.aim(Targets::new(&self.drawing.elements, &BTreeSet::new()), view.zoom);
                    self.draft = Some(draft);
                    self.next_seed += 1;
                }
            }
            // on release, so a press that closed the text box does not put down another at once
            if clicked {
                if let Some(p) = at {
                    self.put_note(to_drawing(p));
                }
            }
        }
        if let Some(draft) = &mut self.draft {
            draft.snapping = snapping;
            draft.centred = fixed;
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
            // a real pen: every movement, each with the force reported just before it
            if draft.element().shape == Shape::Pen && by_speed {
                ui.input(|i| {
                    // on the first frame, only what follows the touch itself
                    let mut live = !pressed;
                    for event in &i.events {
                        match event {
                            egui::Event::Touch { phase, force: Some(force), .. } if !matches!(phase, egui::TouchPhase::End | egui::TouchPhase::Cancel) => {
                                live |= *phase == egui::TouchPhase::Start;
                                if live {
                                    draft.press(*force);
                                }
                            }
                            egui::Event::PointerMoved(p) if live && draft.pressed() => draft.drag(to_drawing(*p), false, view.zoom),
                            _ => {}
                        }
                    }
                });
            }
            if let Some(p) = at {
                draft.drag(to_drawing(p), shift, view.zoom);
            }
            let ended = if draft.clicking {
                // a press that moved counts as a click where it is let go
                let set = clicked || (!space && resp.drag_stopped_by(egui::PointerButton::Primary));
                set && !started && draft.click(view.zoom)
            } else {
                // also ends the shape if the release itself was never seen (window lost the mouse)
                !down
            };
            if ended {
                self.finish_draft(free, fixed);
            }
        }
        // a line or arrow is shown attached while it is drawn, as it will be once let go
        let attached = self
            .draft
            .as_ref()
            .filter(|d| d.element().shape.is_line() && d.is_meant(view.zoom))
            .map(|d| links::preview(&self.drawing.elements, d.element(), view.zoom, free, fixed, label));
        let now = attached.as_ref().or_else(|| self.draft.as_ref().map(Draft::element));
        if now != self.shown_draft.as_deref() {
            self.shown_draft = now.map(|e| Arc::new(e.clone()));
            self.revision += 1;
        }
    }

    /// End a line that is being clicked, on its last set point. False if there is none.
    pub(crate) fn finish_line(&mut self) -> bool {
        let Some(draft) = self.draft.as_mut().filter(|d| d.clicking) else { return false };
        draft.end_at_last();
        let (free, fixed) = (self.selection.free, self.selection.fixed);
        self.finish_draft(free, fixed);
        self.revision += 1;
        true
    }

    /// Put the shape being made on the drawing, if it is big enough to be meant.
    fn finish_draft(&mut self, free: bool, fixed: bool) {
        let Some(draft) = self.draft.take() else { return };
        if draft.element().note.is_some() {
            self.drag_note(draft.element().clone());
        } else if draft.is_meant(self.view.zoom) {
            let mut element = draft.element().clone();
            if self.tool == Tool::AutoShape {
                element = crate::recognise::shape(&element, self.view.zoom).unwrap_or(element);
            }
            self.add_drawn(element, free, fixed);
        }
    }

    fn add_drawn(&mut self, element: Element, free: bool, fixed: bool) {
        let (id, shape) = (element.id, element.shape);
        let before = self.drawing.elements.clone();
        let from = element.from;
        self.drawing.add(element);
        let elements = std::sync::Arc::make_mut(&mut self.drawing.elements).as_mut_slice();
        if shape == crate::doc::Shape::Frame {
            crate::frames::retake(elements, id);
        } else {
            crate::frames::adopt(elements, &[id], Some(from));
        }
        if shape.is_line() {
            let elements = Arc::make_mut(&mut self.drawing.elements).as_mut_slice();
            if free {
                // an elbow arrow still needs its route
                links::update(elements);
            } else {
                links::attach(elements, id, [true, true], self.view.zoom, fixed, self.selection.label);
            }
        }
        self.history.record(before, &self.drawing.elements);
        self.revision += 1;
        // the pen stays: writing takes many strokes. So does `Draw to shape`
        if !self.keep_tool && shape != Shape::Pen && self.tool != Tool::AutoShape {
            self.tool = Tool::Select;
            self.selection.only(id);
        }
    }
}
