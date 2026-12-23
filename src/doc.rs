//! The drawing itself. An element is never changed in place (a change makes a new one), so a
//! clone of the document is a cheap snapshot that a worker thread can keep.
//! No `egui` here, so it can be tested on its own.

use std::sync::Arc;

use vello_common::kurbo::{Affine, Point, Rect};

use crate::shapes::Rgb;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Shape {
    Rectangle,
    Diamond,
    Ellipse,
    Line,
    Arrow,
}

impl Shape {
    /// Lines and arrows run from one point to another; the other shapes fill a box.
    pub fn is_line(self) -> bool {
        matches!(self, Shape::Line | Shape::Arrow)
    }
}

/// How the inside of a box shape is painted.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Fill {
    None,
    Hatch,
    Solid,
}

/// How the outline is broken up.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Dash {
    Solid,
    Dashed,
    Dotted,
}

/// How hand-drawn the outlines look.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Look {
    Clean,
    Sketch,
    Rough,
}

impl Look {
    /// Strength of the wobble.
    pub fn amount(self) -> f64 {
        match self {
            Look::Clean => 0.0,
            Look::Sketch => 1.0,
            Look::Rough => 2.4,
        }
    }
}

/// What an arrow carries at an end.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Head {
    None,
    Open,
    Double,
    Half,
    Triangle,
    HollowTriangle,
    Diamond,
    HollowDiamond,
    Dot,
    HollowDot,
    Bar,
    Crow,
    Cross,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Style {
    pub stroke: Rgb,
    pub fill_color: Rgb,
    pub fill: Fill,
    /// Outline width in drawing units.
    pub width: f64,
    pub look: Look,
    /// Rounded corners; rectangles only.
    pub round: bool,
    pub dash: Dash,
    /// Percent.
    pub opacity: u8,
    /// Arrows only: the head where the arrow starts (`tail`) and where it ends (`head`).
    pub tail: Head,
    pub head: Head,
}

impl Default for Style {
    fn default() -> Self {
        Self { stroke: [30, 30, 30], fill_color: [165, 216, 255], fill: Fill::None, width: 4.0, look: Look::Clean, round: false, dash: Dash::Solid, opacity: 100, tail: Head::None, head: Head::Open }
    }
}

/// One setting of the style, as chosen in the style panel.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Prop {
    Stroke(Rgb),
    Background(Rgb),
    Fill(Fill),
    Round(bool),
    Width(f64),
    Dash(Dash),
    Look(Look),
    Opacity(u8),
    Tail(Head),
    Head(Head),
}

impl Prop {
    /// Whether the setting means anything for this kind of shape.
    pub fn applies(self, shape: Shape) -> bool {
        match self {
            Prop::Background(_) | Prop::Fill(_) => !shape.is_line(),
            Prop::Round(_) => shape == Shape::Rectangle,
            Prop::Tail(_) | Prop::Head(_) => shape == Shape::Arrow,
            _ => true,
        }
    }

    pub fn apply(self, style: &mut Style) {
        match self {
            Prop::Stroke(c) => style.stroke = c,
            Prop::Background(c) => {
                style.fill_color = c;
                // a colour chosen for an unfilled shape must show
                if style.fill == Fill::None {
                    style.fill = Fill::Hatch;
                }
            }
            Prop::Fill(fill) => style.fill = fill,
            Prop::Round(round) => style.round = round,
            Prop::Width(width) => style.width = width,
            Prop::Dash(dash) => style.dash = dash,
            Prop::Look(look) => style.look = look,
            Prop::Opacity(opacity) => style.opacity = opacity,
            Prop::Tail(tail) => style.tail = tail,
            Prop::Head(head) => style.head = head,
        }
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct Element {
    /// Stays with the element through every change, so a selection survives undo.
    pub id: u64,
    pub shape: Shape,
    /// Drawing coordinates. A box shape has these as opposite corners.
    pub from: Point,
    pub to: Point,
    /// Clockwise turn of a box shape about its centre, in radians. Lines turn their points instead.
    pub angle: f64,
    pub style: Style,
    /// Fixes the wobble, so a shape looks the same every time it is drawn.
    pub seed: u64,
}

impl Element {
    pub fn rect(&self) -> Rect {
        Rect::from_points(self.from, self.to)
    }

    /// Takes a box shape from its upright form to where it is drawn.
    pub fn turn(&self) -> Affine {
        Affine::rotate_about(self.angle, self.rect().center())
    }
}

#[derive(Clone, Default)]
pub struct Document {
    /// In drawing order: the last one is on top.
    pub elements: Arc<Vec<Arc<Element>>>,
}

impl Document {
    pub fn add(&mut self, element: Element) {
        Arc::make_mut(&mut self.elements).push(Arc::new(element));
    }
}
