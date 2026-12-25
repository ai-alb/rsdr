//! What an export takes in, and the box dragged to pick a part of the drawing for it.

use std::sync::Arc;

use eframe::egui;
use vello_common::kurbo::{Point, Rect};

use crate::app::App;
use crate::doc::Element;
use crate::mode::Mode;
use crate::pointing::Press;
use crate::sketch;
use crate::tools::Tool;

/// A box narrower or lower than this many screen points was not meant.
const LEAST: f64 = 4.0;

/// The part of the drawing an export takes in.
#[derive(Clone, Copy, Default, PartialEq)]
pub(crate) enum Area {
    #[default]
    Drawing,
    Selected,
    /// What is inside this box of the drawing, cut at its edges.
    Picked(Rect),
}

/// The elements that reach into `area`, in drawing order. A member of a frame also needs its
/// frame to reach there: it shows nowhere else.
fn within(elements: &[Arc<Element>], area: Rect) -> Vec<Arc<Element>> {
    let reaches = |e: &Element| sketch::element(e).bounds().overlaps(area);
    let framed = |id: u64| elements.iter().any(|f| f.id == id && reaches(f));
    elements.iter().filter(|e| reaches(e) && e.frame.is_none_or(framed)).cloned().collect()
}

impl App {
    /// The elements an export draws, and the box it is cut to (`None`: all of them, with a
    /// margin).
    pub(crate) fn export_parts(&self, area: Area) -> (Arc<Vec<Arc<Element>>>, Option<Rect>) {
        match area {
            Area::Drawing => (self.drawing.elements.clone(), None),
            Area::Selected => {
                let (chosen, cut) = self.selection.to_export(&self.drawing);
                (Arc::new(chosen), cut)
            }
            Area::Picked(cut) => (Arc::new(within(&self.drawing.elements, cut)), Some(cut)),
        }
    }

    /// Leave the box tool for the one the mode starts with.
    pub(crate) fn leave_area(&mut self) {
        self.set_tool(if self.mode == Mode::View { Tool::Hand } else { Tool::Select });
        // one more frame without the box
        self.revision += 1;
    }

    /// The mouse with the box tool: drag a box, let go to have the export window back with it.
    pub(crate) fn area_gesture(&mut self, press: &Press, to_drawing: &impl Fn(egui::Pos2) -> Point) {
        if self.tool != Tool::ExportArea {
            return;
        }
        if !press.space && press.pressed && self.area_drag.is_none() {
            self.area_drag = press.pressed_at.or(press.at).map(|p| {
                let p = to_drawing(p);
                (p, p)
            });
        }
        let Some((from, mut to)) = self.area_drag else { return };
        if let Some(p) = press.at {
            to = to_drawing(p);
            self.area_drag = Some((from, to));
        }
        if press.down {
            return;
        }
        self.area_drag = None;
        let area = Rect::from_points(from, to);
        if area.width().min(area.height()) * self.view.zoom >= LEAST {
            self.leave_area();
            self.files.choice.area = Area::Picked(area);
            self.reopen_export();
        }
    }
}
