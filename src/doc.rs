//! The drawing itself. An element is never changed in place (a change makes a new one), so a
//! clone of the document is a cheap snapshot that a worker thread can keep.
//! No `egui` here, so it can be tested on its own.

use std::sync::Arc;

use vello_common::kurbo::{Affine, BezPath, CubicBez, Point, Rect, Shape as _, Vec2};

use crate::picture::Picture;
use crate::shapes::Rgb;
use crate::theme::Role;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Shape {
    Rectangle,
    Diamond,
    Ellipse,
    Line,
    Arrow,
    /// A freehand stroke. Its points are `from`, `mid`, `to`; it turns like a box.
    Pen,
    /// Typed text. `from` and `to` are opposite corners of the box its letters take.
    Text,
    /// A picture filling the box from `from` to `to`.
    Image,
    /// A named area; moving it moves what is in it. `text` is its name.
    Frame,
    /// One painted path from an SVG, filling the box from `from` to `to`.
    Path,
}

impl Shape {
    /// Lines and arrows run from one point to another; the other shapes fill a box.
    pub fn is_line(self) -> bool {
        matches!(self, Shape::Line | Shape::Arrow)
    }

    /// Shapes with an inside that can be filled.
    pub fn is_box(self) -> bool {
        matches!(self, Shape::Rectangle | Shape::Diamond | Shape::Ellipse | Shape::Frame)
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

/// The kind of font text is set in.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Face {
    Hand,
    Sans,
    Serif,
    Code,
    /// A font of this computer, picked by name: the key `fonts` keeps for it.
    Named(&'static str),
}

/// The smallest and largest text size.
pub const TEXT_SIZES: (f64, f64) = (6.0, 400.0);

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

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LineShape {
    /// Straight pieces from point to point.
    Straight,
    /// A smooth curve through the points.
    Curved,
    /// Level and upright pieces only, routed round attached shapes.
    Elbow,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Style {
    pub stroke: Rgb,
    /// Labels only: the colour of the letters; `None`: that of the outline.
    pub ink: Option<Rgb>,
    pub fill_color: Rgb,
    pub fill: Fill,
    /// Outline width in drawing units.
    pub width: f64,
    pub look: Look,
    /// Rounded corners; rectangles and diamonds.
    pub round: bool,
    pub dash: Dash,
    /// Percent.
    pub opacity: u8,
    /// Lines and arrows only: how the line runs between its ends.
    pub line: LineShape,
    /// Arrows only: the head where the arrow starts (`tail`) and where it ends (`head`).
    pub tail: Head,
    pub head: Head,
    /// Pen only: the width follows the speed of the hand.
    pub pressure: bool,
    /// Text only.
    pub face: Face,
    /// Text only: the height of the letters in drawing units.
    pub size: f64,
    /// Where the lines of text stand side to side.
    pub align: TextAlign,
    /// Labels only: where in the shape they stand, top to bottom.
    pub valign: VAlign,
    /// Sticky notes only: the font and letter height of the date.
    pub date_face: Face,
    pub date_size: f64,
    pub date_form: crate::note::DateForm,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TextAlign {
    /// Left for a text, centred for a label.
    Auto,
    Left,
    Centre,
    Right,
}

impl TextAlign {
    /// What `Auto` comes to for this kind of shape.
    pub fn on(self, shape: Shape) -> Self {
        match self {
            Self::Auto if shape == Shape::Text => Self::Left,
            Self::Auto => Self::Centre,
            chosen => chosen,
        }
    }

    /// The part of the free room that lies left of a line.
    pub fn part(self, shape: Shape) -> f64 {
        match self.on(shape) {
            Self::Right => 1.0,
            Self::Centre => 0.5,
            _ => 0.0,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum VAlign {
    Top,
    Middle,
    Bottom,
}

impl Default for Style {
    fn default() -> Self {
        Self { stroke: [30, 30, 30], ink: None, fill_color: [165, 216, 255], fill: Fill::None, width: 4.0, look: Look::Clean, round: false, pressure: true, dash: Dash::Solid, opacity: 100, tail: Head::None, head: Head::Open, line: LineShape::Straight, face: Face::Hand, size: 36.0, align: TextAlign::Auto, valign: VAlign::Middle, date_face: Face::Sans, date_size: crate::note::DATE, date_form: crate::note::DateForm::Short }
    }
}

/// One setting of the style, as chosen in the style panel.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Prop {
    Stroke(Rgb),
    /// The colour of a label; `None`: follow the outline.
    Ink(Option<Rgb>),
    Background(Rgb),
    Fill(Fill),
    Round(bool),
    Pressure(bool),
    Width(f64),
    Dash(Dash),
    Look(Look),
    Opacity(u8),
    /// The heads at the start and at the end.
    Heads(Head, Head),
    Line(LineShape),
    Face(Face),
    Size(f64),
    Align(TextAlign),
    VAlign(VAlign),
    DateFace(Face),
    DateSize(f64),
    DateForm(crate::note::DateForm),
}

impl Prop {
    /// Whether the setting means anything for this kind of shape.
    pub fn applies(self, shape: Shape) -> bool {
        match self {
            // a picture has nothing but its opacity to set
            _ if shape == Shape::Image => matches!(self, Prop::Opacity(_)),
            // a text's colour is its stroke
            Prop::Ink(_) => shape.is_box() || shape.is_line(),
            Prop::Background(_) | Prop::Fill(_) => shape.is_box() || matches!(shape, Shape::Path | Shape::Line | Shape::Pen),
            // a freehand stroke is hand-drawn already
            Prop::Look(_) => !matches!(shape, Shape::Pen | Shape::Text | Shape::Path),
            Prop::Round(_) => matches!(shape, Shape::Rectangle | Shape::Diamond),
            Prop::Heads(..) => shape == Shape::Arrow,
            Prop::Line(_) => shape.is_line(),
            Prop::Pressure(_) => shape == Shape::Pen,
            // a box shape has these for its label
            Prop::Face(_) | Prop::Size(_) => shape == Shape::Text || shape.is_box() || shape.is_line(),
            Prop::Align(_) => shape == Shape::Text || shape.is_box() || shape.is_line(),
            Prop::VAlign(_) => shape.is_box(),
            // a note is a rectangle; the others have no date to show it on
            Prop::DateFace(_) | Prop::DateSize(_) | Prop::DateForm(_) => shape == Shape::Rectangle,
            Prop::Width(_) | Prop::Dash(_) => shape != Shape::Text,
            _ => true,
        }
    }

    pub fn apply(self, style: &mut Style) {
        match self {
            Prop::Stroke(c) => style.stroke = c,
            Prop::Ink(c) => style.ink = c,
            Prop::Background(c) => {
                style.fill_color = c;
                // a colour chosen for an unfilled shape must show
                if style.fill == Fill::None {
                    style.fill = Fill::Hatch;
                }
            }
            Prop::Fill(fill) => style.fill = fill,
            Prop::Round(round) => style.round = round,
            Prop::Pressure(pressure) => style.pressure = pressure,
            Prop::Width(width) => style.width = width,
            Prop::Dash(dash) => style.dash = dash,
            Prop::Look(look) => style.look = look,
            Prop::Opacity(opacity) => style.opacity = opacity,
            Prop::Heads(tail, head) => (style.tail, style.head) = (tail, head),
            Prop::Line(line) => style.line = line,
            Prop::Face(face) => style.face = face,
            Prop::Size(size) => style.size = size.clamp(TEXT_SIZES.0, TEXT_SIZES.1),
            Prop::Align(align) => style.align = align,
            Prop::VAlign(valign) => style.valign = valign,
            Prop::DateFace(face) => style.date_face = face,
            Prop::DateForm(form) => style.date_form = form,
            Prop::DateSize(size) => style.date_size = size.clamp(crate::note::DATE_SIZES.0, crate::note::DATE_SIZES.1),
        }
    }
}

/// The shape an end of a line or arrow is attached to.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Bind {
    pub id: u64,
    /// The spot aimed at: its offset from the middle of the shape, as a share of half the
    /// width and half the height, before the shape's turn.
    pub fx: f64,
    pub fy: f64,
    /// The end lies on that spot itself; otherwise it stops at the outline, aiming at the spot.
    pub inside: bool,
    /// Put there with Alt: the end stays on the spot, however near the outline it is.
    pub fixed: bool,
}

/// Most points of a line or stroke between its ends.
pub const MOST_BENDS: usize = 100_000;

#[derive(Clone, PartialEq, Debug)]
pub struct Element {
    /// Stays with the element through every change, so a selection survives undo.
    pub id: u64,
    pub shape: Shape,
    /// Drawing coordinates. A box shape has these as opposite corners.
    pub from: Point,
    pub to: Point,
    /// Lines and arrows only: the points they bend through between `from` and `to`.
    pub mid: Vec<Point>,
    /// Clockwise turn of a box shape about its centre, in radians. Lines turn their points instead.
    pub angle: f64,
    pub style: Style,
    /// Fixes the wobble, so a shape looks the same every time it is drawn.
    pub seed: u64,
    /// What was typed, lines ended by `\n`: a text element's letters, or a box shape's label.
    pub text: String,
    /// Lines and arrows only: what the start and the end are attached to.
    pub bind: [Option<Bind>; 2],
    /// Elbow arrows only: the pieces of the route held where they were dragged to, each by its
    /// two ends, in route order.
    pub pins: Vec<[Point; 2]>,
    /// Image elements only: the picture, shared by every copy of the element.
    pub picture: Option<Arc<Picture>>,
    /// Image elements only: the picture is shown mirrored left to right, and top to bottom,
    /// within its own box, before the turn.
    pub mirror: [bool; 2],
    /// A web or mail address opened from the mark at the shape's corner; empty: none.
    pub link: String,
    /// The groups it is in, innermost first.
    pub groups: Vec<u64>,
    /// Left where it is: cannot be picked, marked or erased.
    pub locked: bool,
    /// A box shape that is a sticky note.
    pub note: Option<crate::note::Note>,
    /// Image elements only: the part of the picture shown; `None`: all of it.
    pub crop: Option<crate::crop::Window>,
    /// The frame it is in: that element's id. See `frames`.
    pub frame: Option<u64>,
    /// Path elements only: the curves, across the unit square.
    pub outline: Option<Arc<crate::vector::Outline>>,
    /// Text elements only: the width its lines wrap to; `None`: as wide as the longest line.
    pub wrap: Option<f64>,
    /// Freehand strokes drawn with a pen: how hard it pressed at each of `points`, 0 to 255.
    /// Empty, or not one for each: the width follows the speed.
    pub force: Vec<u8>,
}

/// Most groups one element can be in.
pub const MOST_GROUPS: usize = 100;
/// Most pinned pieces of one elbow arrow.
pub const MOST_PINS: usize = 1000;

impl Element {
    /// Give a text element the box its letters take now, keeping its top left corner where it
    /// is. Other shapes are left alone.
    pub fn fit(&mut self) {
        crate::note::fit(self);
        if self.shape == Shape::Text {
            let at = self.rect().origin();
            self.from = at;
            let (face, size) = (self.style.face, self.style.size);
            self.to = at + match self.wrap {
                Some(width) => Vec2::new(width, crate::text::wrapped_height(&self.text, face, size, width)),
                None => crate::text::measure(&self.text, face, size),
            };
        }
    }

    /// The colour of its letters.
    pub fn ink(&self) -> Rgb {
        match self.shape {
            Shape::Text => self.style.stroke,
            _ => self.style.ink.unwrap_or(self.style.stroke),
        }
    }

    /// How a dark canvas is to map the colour of its letters.
    pub fn ink_role(&self) -> Role {
        match self.under_letters() {
            Some(under) => Role::Label(under),
            None => Role::Stroke,
        }
    }

    /// The solid fill its letters lie on, if it has one. A note has its own colours.
    pub fn under_letters(&self) -> Option<Rgb> {
        (self.shape.is_box() && self.note.is_none() && self.style.fill == Fill::Solid).then_some(self.style.fill_color)
    }

    pub fn rect(&self) -> Rect {
        Rect::from_points(self.from, self.to)
    }

    /// The points of a line: `from`, the bends, `to`.
    pub fn points(&self) -> Vec<Point> {
        std::iter::once(self.from).chain(self.mid.iter().copied()).chain(std::iter::once(self.to)).collect()
    }

    /// A line or freehand stroke whose ends meet, so that it can be filled (as Excalidraw).
    pub fn loops(&self) -> bool {
        matches!(self.shape, Shape::Line | Shape::Pen) && !self.mid.is_empty() && self.from.distance(self.to) <= 8.0
    }

    /// The line through the points as `points` gives them, without any wobble.
    pub fn line_path(&self) -> BezPath {
        let points = self.points();
        let mut path = BezPath::new();
        path.move_to(points[0]);
        if self.style.line == LineShape::Curved && points.len() > 2 {
            for c in curves(&points) {
                path.curve_to(c.p1, c.p2, c.p3);
            }
        } else {
            points[1..].iter().for_each(|&p| path.line_to(p));
        }
        path
    }

    /// How far the outline reaches past the geometry. Pictures and text are drawn without one.
    pub fn margin(&self) -> f64 {
        if matches!(self.shape, Shape::Image | Shape::Text) { 0.0 } else { self.style.width / 2.0 }
    }

    /// The box around the geometry before any turn, line width not included.
    pub fn extent(&self) -> Rect {
        if self.shape == Shape::Pen {
            self.mid.iter().fold(self.rect(), |all, &p| all.union_pt(p))
        } else if self.shape.is_line() && !self.mid.is_empty() {
            self.line_path().bounding_box()
        } else {
            self.rect()
        }
    }

    /// Change every point of the element.
    pub fn map_points(&mut self, change: impl Fn(Point) -> Point) {
        self.from = change(self.from);
        self.to = change(self.to);
        self.mid.iter_mut().for_each(|p| *p = change(*p));
        self.pins.iter_mut().flatten().for_each(|p| *p = change(*p));
    }

    /// Takes a box shape from its upright form to where it is drawn.
    pub fn turn(&self) -> Affine {
        Affine::rotate_about(self.angle, self.extent().center())
    }
}

/// The smooth curve through `points` (Catmull-Rom), one piece for each pair of neighbours.
pub fn curves(points: &[Point]) -> Vec<CubicBez> {
    let last = points.len().saturating_sub(1);
    (0..last)
        .map(|i| {
            let (p0, p1, p2, p3) = (points[i.saturating_sub(1)], points[i], points[i + 1], points[(i + 2).min(last)]);
            CubicBez::new(p1, p1 + (p2 - p0) / 6.0, p2 - (p3 - p1) / 6.0, p2)
        })
        .collect()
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
