//! The eyedropper (Excalidraw `EyeDropper.tsx`): click the canvas to take the colour there.
//! The view is drawn once on the CPU in the stored (light) colours, so what is read is the
//! colour to store, on a dark canvas too. Pictures give their true colours.

use eframe::egui;
use vello_common::kurbo::{Rect, Vec2};

use crate::app::App;
use crate::doc::Prop;
use crate::mode::Mode;
use crate::png;
use crate::shapes::Rgb;
use crate::theme::{self, Role};
use crate::tools::Tool;

/// What a picked colour is for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Part {
    Stroke,
    Background,
    Text,
}

impl Part {
    /// `Alt` at the click: the stroke for the background and the other way round.
    fn other(self) -> Self {
        match self {
            Part::Stroke => Part::Background,
            Part::Background => Part::Stroke,
            Part::Text => Part::Text,
        }
    }

    fn prop(self, colour: Rgb) -> Prop {
        match self {
            Part::Stroke => Prop::Stroke(colour),
            Part::Background => Prop::Background(colour),
            Part::Text => Prop::Ink(Some(colour)),
        }
    }
}

/// The view as drawn for reading colours, and what it was drawn from.
struct Shot {
    zoom: f64,
    offset: Vec2,
    revision: usize,
    width: u16,
    height: u16,
    rgba: Vec<u8>,
}

pub struct Picking {
    part: Part,
    /// Started by holding `Alt` with the bucket; ends when it is let go.
    held: bool,
    /// Not yet seen by the mouse: the press that chose the eyedropper is not one that gives up.
    fresh: bool,
    shot: Option<Shot>,
    /// Pictures decoded for `shot`: a pan draws it again without decoding them again.
    decoded: png::Decoded,
    /// The pointer on the canvas and the colour under it.
    under: Option<(egui::Pos2, Rgb)>,
}

impl App {
    /// Start picking a colour for `part`.
    pub(crate) fn pick_colour(&mut self, part: Part, held: bool) {
        if self.mode == Mode::View {
            return;
        }
        self.finish_typing();
        self.finish_gesture();
        self.draft = None;
        self.shown_draft = None;
        self.lasso = None;
        self.link_box.picking = false;
        self.picking = Some(Picking { part, held, fresh: true, shot: None, decoded: png::Decoded::new(), under: None });
    }

    /// The mouse while picking. `origin`: the top left corner of the canvas.
    pub(crate) fn pick_gesture(&mut self, ui: &egui::Ui, resp: &egui::Response, origin: egui::Pos2) {
        let (alt, pressed, at) = ui.input(|i| (i.modifiers.alt, i.pointer.primary_pressed() || i.pointer.secondary_clicked(), i.pointer.latest_pos()));
        let Some(mut picking) = self.picking.take() else { return };
        // `Alt` let go, or a press somewhere else: given up
        if (picking.held && !alt) || (pressed && !picking.fresh && !resp.contains_pointer()) || resp.secondary_clicked() {
            return;
        }
        picking.fresh = false;
        // the view can still be moved
        if resp.dragged_by(egui::PointerButton::Middle) || resp.dragged_by(egui::PointerButton::Secondary) {
            let d = resp.drag_delta();
            self.view.pan(Vec2::new(d.x.into(), d.y.into()));
        }
        picking.under = None;
        if let Some(p) = at.filter(|_| resp.contains_pointer()) {
            let (view, revision) = (self.view, self.revision);
            let side = |v: f64| v.ceil().clamp(1.0, 8192.0) as u16;
            let (width, height) = (side(self.canvas_size.width), side(self.canvas_size.height));
            let stale = picking.shot.as_ref().is_none_or(|s| s.zoom != view.zoom || s.offset != view.offset || s.revision != revision || (s.width, s.height) != (width, height));
            if stale {
                let area = view.affine().inverse().transform_rect_bbox(Rect::new(0.0, 0.0, f64::from(width), f64::from(height)));
                // another zoom asks for other sizes: none of the old ones would be used
                if picking.shot.as_ref().is_some_and(|s| s.zoom != view.zoom) {
                    picking.decoded.clear();
                }
                match png::snapshot(&self.drawing.elements, area, view.zoom, width, height, &mut picking.decoded) {
                    Ok(rgba) => picking.shot = Some(Shot { zoom: view.zoom, offset: view.offset, revision, width, height, rgba }),
                    Err(e) => {
                        self.files.note = format!("No colour could be picked: {e}");
                        return;
                    }
                }
            }
            if let Some(shot) = &picking.shot {
                let inside = p - origin;
                let side = |v: f32, most: u16| (v.max(0.0) as usize).min(usize::from(most) - 1);
                let first = (side(inside.y, shot.height) * usize::from(shot.width) + side(inside.x, shot.width)) * 4;
                if let Some(&[r, g, b, _]) = shot.rgba.get(first..first + 4) {
                    picking.under = Some((p, [r, g, b]));
                }
            }
            ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
        }
        // on release, as Excalidraw does, and after a drag too
        let chosen = resp.clicked_by(egui::PointerButton::Primary) || resp.drag_stopped_by(egui::PointerButton::Primary);
        if let Some((_, colour)) = picking.under.filter(|_| chosen) {
            let part = if alt && !picking.held { picking.part.other() } else { picking.part };
            self.set_prop(part.prop(colour), None);
            if !picking.held {
                // one more frame without the sample
                ui.ctx().request_repaint();
                return;
            }
        }
        self.picking = Some(picking);
    }

    /// `Alt` held with the bucket picks the colour to pour.
    pub(crate) fn bucket_pick(&mut self, ui: &egui::Ui) {
        if self.tool == Tool::Bucket && self.picking.is_none() && !self.busy() && ui.input(|i| i.modifiers.alt) {
            self.pick_colour(Part::Background, true);
        }
    }

    /// The colour under the pointer, in a square beside it, as the canvas will show it.
    pub(crate) fn pick_sample(&self, painter: &egui::Painter) {
        let Some(picking) = &self.picking else { return };
        let Some((at, colour)) = picking.under else { return };
        let role = if picking.part == Part::Background { Role::Fill } else { Role::Stroke };
        let [r, g, b] = theme::shown(colour, role, self.dark);
        let square = egui::Rect::from_min_size(at + egui::vec2(16.0, 16.0), egui::Vec2::splat(34.0));
        painter.rect_filled(square, 6.0, egui::Color32::from_rgb(r, g, b));
        let edge = if self.dark { egui::Color32::WHITE } else { egui::Color32::BLACK };
        painter.rect_stroke(square, 6.0, egui::Stroke::new(1.5, edge), egui::StrokeKind::Outside);
    }
}
