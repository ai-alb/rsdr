//! The interface's own icons, drawn as lines so no icon font or picture file is needed.
//! Coordinates are on a 20 x 20 grid. Only `egui`, so it compiles on its own.

use eframe::egui::{self, pos2, Color32, Pos2, Rect, Shape, Stroke};

use super::tool_icons;
use super::symbols::Symbol;
use vello_common::kurbo::Affine;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Icon {
    Hand,
    Select,
    Rectangle,
    Diamond,
    Ellipse,
    Arrow,
    Line,
    Pen,
    Text,
    Eraser,
    Note,
    Bucket,
    Lasso,
    Laser,
    AutoShape,
    Frame,
    /// Path data from `symbols.rs`.
    Drawn(Symbol),
    Menu,
    Map,
    Plus,
    Minus,
    Close,
    AllDrawings,
    Undo,
    Redo,
    FillNone,
    FillHatch,
    FillSolid,
    Thin,
    Medium,
    Bold,
    Solid,
    Dashed,
    Dotted,
    Clean,
    Sketch,
    Rough,
    Sharp,
    Round,
    Straight,
    Curved,
    Elbow,
    ToBack,
    Backward,
    Forward,
    ToFront,
    Duplicate,
    CopyStyle,
    PasteStyle,
    Delete,
    FontHand,
    FontSans,
    FontSerif,
    FontCode,
    TextLeft,
    TextCentre,
    TextRight,
    LabelTop,
    LabelMiddle,
    LabelBottom,
    FlipH,
    FlipV,
    Fit,
    Link,
    Pressure,
    Even,
    /// The end of a line with this head; `true`: it is the start, so it points left.
    Head(HeadShape, bool),
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum HeadShape {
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

type Line = &'static [(f32, f32)];

/// The open and closed lines of an icon. A closed line repeats its first point.
fn lines(icon: Icon) -> &'static [Line] {
    match icon {
        // path data: `tool_icons.rs`
        Icon::Note | Icon::Bucket | Icon::Lasso | Icon::Laser | Icon::AutoShape | Icon::Drawn(_) => &[],
        Icon::Frame => &[&[(3.0, 6.0), (17.0, 6.0)], &[(3.0, 14.0), (17.0, 14.0)], &[(6.0, 3.0), (6.0, 17.0)], &[(14.0, 3.0), (14.0, 17.0)]],
        Icon::Hand => &[&[(6.0, 11.0), (6.0, 5.0)], &[(8.7, 10.0), (8.7, 3.5)], &[(11.4, 10.0), (11.4, 4.0)], &[(14.1, 11.0), (14.1, 6.0)], &[(14.1, 9.0), (14.1, 13.0), (12.5, 16.5), (10.0, 18.0), (7.5, 17.0), (3.0, 11.0), (4.0, 10.0), (6.0, 11.5)]],
        Icon::Select => &[&[(5.0, 3.0), (16.0, 11.0), (11.0, 11.6), (14.0, 17.0), (11.6, 18.2), (8.8, 12.7), (5.0, 16.0), (5.0, 3.0)]],
        Icon::Rectangle => &[&[(3.0, 5.0), (17.0, 5.0), (17.0, 15.0), (3.0, 15.0), (3.0, 5.0)]],
        Icon::Diamond => &[&[(10.0, 2.0), (18.0, 10.0), (10.0, 18.0), (2.0, 10.0), (10.0, 2.0)]],
        Icon::Ellipse => &[&[(18.0, 10.0), (17.0, 13.5), (14.0, 16.1), (10.0, 17.0), (6.0, 16.1), (3.0, 13.5), (2.0, 10.0), (3.0, 6.5), (6.0, 3.9), (10.0, 3.0), (14.0, 3.9), (17.0, 6.5), (18.0, 10.0)]],
        Icon::Arrow => &[&[(3.0, 17.0), (17.0, 3.0)], &[(9.0, 3.0), (17.0, 3.0), (17.0, 11.0)]],
        Icon::Line => &[&[(3.0, 17.0), (17.0, 3.0)]],
        Icon::Pen => &[&[(3.0, 17.0), (4.0, 13.0), (14.0, 3.0), (17.0, 6.0), (7.0, 16.0), (3.0, 17.0)], &[(12.0, 5.0), (15.0, 8.0)]],
        Icon::Text => &[&[(4.0, 6.0), (4.0, 3.0), (16.0, 3.0), (16.0, 6.0)], &[(10.0, 3.0), (10.0, 17.0)], &[(7.0, 17.0), (13.0, 17.0)]],
        Icon::Eraser => &[&[(8.0, 17.0), (3.0, 12.0), (12.0, 3.0), (18.0, 9.0), (10.0, 17.0), (8.0, 17.0)], &[(7.0, 8.0), (13.0, 14.0)], &[(10.0, 17.0), (18.0, 17.0)]],
        Icon::Map => &[&[(2.0, 4.0), (18.0, 4.0), (18.0, 16.0), (2.0, 16.0), (2.0, 4.0)], &[(10.0, 9.0), (15.0, 9.0), (15.0, 13.0), (10.0, 13.0), (10.0, 9.0)]],
        Icon::Menu => &[&[(3.0, 5.0), (17.0, 5.0)], &[(3.0, 10.0), (17.0, 10.0)], &[(3.0, 15.0), (17.0, 15.0)]],
        Icon::Plus => &[&[(10.0, 4.0), (10.0, 16.0)], &[(4.0, 10.0), (16.0, 10.0)]],
        Icon::Minus => &[&[(4.0, 10.0), (16.0, 10.0)]],
        Icon::Close => &[&[(6.0, 6.0), (14.0, 14.0)], &[(14.0, 6.0), (6.0, 14.0)]],
        Icon::AllDrawings => &[&[(7.0, 6.0), (17.0, 6.0), (17.0, 17.0), (7.0, 17.0), (7.0, 6.0)], &[(13.0, 6.0), (13.0, 3.0), (3.0, 3.0), (3.0, 14.0), (7.0, 14.0)]],
        Icon::Undo => &[&[(7.0, 4.0), (3.0, 7.5), (7.0, 11.0)], &[(3.0, 7.5), (12.0, 7.5), (15.0, 9.0), (16.5, 12.0), (15.0, 15.0), (12.0, 16.5), (8.0, 16.5)]],
        Icon::Redo => &[&[(13.0, 4.0), (17.0, 7.5), (13.0, 11.0)], &[(17.0, 7.5), (8.0, 7.5), (5.0, 9.0), (3.5, 12.0), (5.0, 15.0), (8.0, 16.5), (12.0, 16.5)]],
        Icon::FillNone => &[&[(4.0, 4.0), (16.0, 4.0), (16.0, 16.0), (4.0, 16.0), (4.0, 4.0)]],
        Icon::FillHatch => &[&[(4.0, 4.0), (16.0, 4.0), (16.0, 16.0), (4.0, 16.0), (4.0, 4.0)], &[(4.0, 10.0), (10.0, 4.0)], &[(4.0, 16.0), (16.0, 4.0)], &[(10.0, 16.0), (16.0, 10.0)]],
        Icon::FillSolid => &[&[(4.0, 4.0), (16.0, 4.0), (16.0, 16.0), (4.0, 16.0), (4.0, 4.0)], &[(6.7, 6.7), (13.3, 6.7)], &[(6.7, 10.0), (13.3, 10.0)], &[(6.7, 13.3), (13.3, 13.3)]],
        Icon::Thin | Icon::Medium | Icon::Bold | Icon::Solid => &[&[(3.0, 10.0), (17.0, 10.0)]],
        Icon::Dashed => &[&[(3.0, 10.0), (7.0, 10.0)], &[(10.0, 10.0), (14.0, 10.0)], &[(16.5, 10.0), (18.0, 10.0)]],
        Icon::Dotted => &[&[(3.0, 10.0), (4.0, 10.0)], &[(7.3, 10.0), (8.3, 10.0)], &[(11.6, 10.0), (12.6, 10.0)], &[(16.0, 10.0), (17.0, 10.0)]],
        Icon::Clean => &[&[(3.0, 14.0), (17.0, 6.0)]],
        Icon::Sketch => &[&[(3.0, 14.0), (6.0, 11.0), (9.0, 12.0), (12.0, 8.0), (14.0, 9.0), (17.0, 5.0)]],
        Icon::Rough => &[&[(3.0, 14.0), (6.0, 7.0), (8.0, 14.0), (11.0, 6.0), (13.0, 12.0), (15.0, 7.0), (17.0, 8.0)]],
        Icon::Sharp => &[&[(5.0, 16.0), (5.0, 5.0), (16.0, 5.0)]],
        Icon::Round => &[&[(5.0, 16.0), (5.0, 10.0), (6.5, 6.5), (10.0, 5.0), (16.0, 5.0)]],
        Icon::Straight => &[&[(3.0, 15.0), (10.0, 6.0), (17.0, 13.0)]],
        Icon::Elbow => &[&[(3.0, 15.0), (10.0, 15.0), (10.0, 5.0), (17.0, 5.0)]],
        Icon::Curved => &[&[(3.0, 15.0), (5.0, 9.0), (8.0, 6.0), (11.0, 7.0), (14.0, 11.0), (17.0, 13.0)]],
        Icon::ToBack => &[&[(4.0, 17.0), (16.0, 17.0)], &[(10.0, 3.0), (10.0, 13.0)], &[(6.0, 9.0), (10.0, 13.0), (14.0, 9.0)]],
        Icon::Backward => &[&[(10.0, 4.0), (10.0, 16.0)], &[(6.0, 12.0), (10.0, 16.0), (14.0, 12.0)]],
        Icon::Forward => &[&[(10.0, 16.0), (10.0, 4.0)], &[(6.0, 8.0), (10.0, 4.0), (14.0, 8.0)]],
        Icon::ToFront => &[&[(4.0, 3.0), (16.0, 3.0)], &[(10.0, 17.0), (10.0, 7.0)], &[(6.0, 11.0), (10.0, 7.0), (14.0, 11.0)]],
        Icon::Duplicate => &[&[(7.0, 7.0), (17.0, 7.0), (17.0, 17.0), (7.0, 17.0), (7.0, 7.0)], &[(13.0, 7.0), (13.0, 3.0), (3.0, 3.0), (3.0, 13.0), (7.0, 13.0)]],
        // two pages, unlike the squares of `Duplicate`
        Icon::CopyStyle => &[&[(7.0, 6.0), (13.0, 6.0), (16.0, 9.0), (16.0, 17.5), (7.0, 17.5), (7.0, 6.0)], &[(13.0, 6.0), (13.0, 9.0), (16.0, 9.0)], &[(7.0, 14.0), (4.0, 14.0), (4.0, 2.5), (12.0, 2.5), (12.0, 6.0)]],
        // a clipboard
        Icon::PasteStyle => &[&[(7.0, 4.0), (4.0, 4.0), (4.0, 17.5), (16.0, 17.5), (16.0, 4.0), (13.0, 4.0)], &[(7.0, 2.5), (13.0, 2.5), (13.0, 6.0), (7.0, 6.0), (7.0, 2.5)], &[(7.0, 10.0), (13.0, 10.0)], &[(7.0, 13.5), (13.0, 13.5)]],
        Icon::FontHand => &[&[(3.0, 17.0), (4.0, 13.0), (14.0, 3.0), (17.0, 6.0), (7.0, 16.0), (3.0, 17.0)], &[(12.0, 5.0), (15.0, 8.0)]],
        Icon::FontSans => &[&[(4.0, 17.0), (10.0, 3.0), (16.0, 17.0)], &[(6.4, 12.0), (13.6, 12.0)]],
        Icon::FontSerif => &[&[(5.0, 17.0), (10.0, 3.0), (15.0, 17.0)], &[(7.0, 12.0), (13.0, 12.0)], &[(3.0, 17.0), (7.0, 17.0)], &[(13.0, 17.0), (17.0, 17.0)], &[(8.5, 3.0), (10.0, 3.0)]],
        Icon::FontCode => &[&[(6.0, 6.0), (2.0, 10.0), (6.0, 14.0)], &[(14.0, 6.0), (18.0, 10.0), (14.0, 14.0)], &[(11.5, 4.0), (8.5, 16.0)]],
        Icon::TextLeft => &[&[(3.0, 5.0), (17.0, 5.0)], &[(3.0, 10.0), (12.0, 10.0)], &[(3.0, 15.0), (15.0, 15.0)]],
        Icon::TextCentre => &[&[(3.0, 5.0), (17.0, 5.0)], &[(5.5, 10.0), (14.5, 10.0)], &[(4.0, 15.0), (16.0, 15.0)]],
        Icon::TextRight => &[&[(3.0, 5.0), (17.0, 5.0)], &[(8.0, 10.0), (17.0, 10.0)], &[(5.0, 15.0), (17.0, 15.0)]],
        Icon::LabelTop => &[&[(3.0, 3.0), (17.0, 3.0)], &[(10.0, 17.0), (10.0, 7.0)], &[(6.5, 10.5), (10.0, 7.0), (13.5, 10.5)]],
        Icon::LabelMiddle => &[&[(3.0, 10.0), (17.0, 10.0)], &[(10.0, 2.0), (10.0, 7.0)], &[(7.5, 4.5), (10.0, 7.0), (12.5, 4.5)], &[(10.0, 18.0), (10.0, 13.0)], &[(7.5, 15.5), (10.0, 13.0), (12.5, 15.5)]],
        Icon::LabelBottom => &[&[(3.0, 17.0), (17.0, 17.0)], &[(10.0, 3.0), (10.0, 13.0)], &[(6.5, 9.5), (10.0, 13.0), (13.5, 9.5)]],
        Icon::Delete => &[&[(4.0, 6.0), (16.0, 6.0)], &[(8.0, 6.0), (8.0, 4.0), (12.0, 4.0), (12.0, 6.0)], &[(6.0, 6.0), (7.0, 17.0), (13.0, 17.0), (14.0, 6.0)]],
        Icon::FlipH => &[&[(10.0, 3.0), (10.0, 17.0)], &[(7.0, 6.0), (3.0, 10.0), (7.0, 14.0), (7.0, 6.0)], &[(13.0, 6.0), (17.0, 10.0), (13.0, 14.0), (13.0, 6.0)]],
        Icon::FlipV => &[&[(3.0, 10.0), (17.0, 10.0)], &[(6.0, 7.0), (10.0, 3.0), (14.0, 7.0), (6.0, 7.0)], &[(6.0, 13.0), (10.0, 17.0), (14.0, 13.0), (6.0, 13.0)]],
        Icon::Link => &[&[(7.5, 12.5), (12.5, 7.5)], &[(9.2, 5.0), (11.0, 3.6), (13.5, 3.2), (15.8, 4.2), (16.8, 6.5), (16.4, 9.0), (15.0, 10.8)], &[(10.8, 15.0), (9.0, 16.4), (6.5, 16.8), (4.2, 15.8), (3.2, 13.5), (3.6, 11.0), (5.0, 9.2)]],
        Icon::Pressure => &[&[(2.0, 11.0), (7.0, 7.0), (11.0, 7.5), (18.0, 10.0), (11.0, 11.5), (7.0, 13.0), (2.0, 11.0)]],
        Icon::Even => &[&[(3.0, 10.0), (17.0, 10.0)]],
        // drawn from `head_lines`
        Icon::Head(..) => &[],
        Icon::Fit => &[&[(3.3, 7.5), (3.3, 3.3), (7.5, 3.3)], &[(12.5, 3.3), (16.7, 3.3), (16.7, 7.5)], &[(16.7, 12.5), (16.7, 16.7), (12.5, 16.7)], &[(7.5, 16.7), (3.3, 16.7), (3.3, 12.5)]],
    }
}

/// A head pointing right. A closed outline, when there is one, comes first.
fn head_lines(head: HeadShape) -> &'static [Line] {
    const SHAFT: Line = &[(2.0, 10.0), (17.0, 10.0)];
    const VEE: Line = &[(11.0, 5.0), (17.0, 10.0), (11.0, 15.0)];
    const TRIANGLE: Line = &[(17.0, 10.0), (9.0, 5.5), (9.0, 14.5), (17.0, 10.0)];
    const DIAMOND: Line = &[(18.0, 10.0), (13.5, 5.5), (9.0, 10.0), (13.5, 14.5), (18.0, 10.0)];
    const DOT: Line = &[(18.0, 10.0), (17.4, 12.0), (16.0, 13.5), (14.0, 14.0), (12.0, 13.5), (10.5, 12.0), (10.0, 10.0), (10.5, 8.0), (12.0, 6.5), (14.0, 6.0), (16.0, 6.5), (17.4, 8.0), (18.0, 10.0)];
    match head {
        HeadShape::None => &[SHAFT],
        HeadShape::Open => &[SHAFT, VEE],
        HeadShape::Double => &[SHAFT, VEE, &[(6.0, 5.0), (12.0, 10.0), (6.0, 15.0)]],
        HeadShape::Half => &[SHAFT, &[(11.0, 5.0), (17.0, 10.0)]],
        HeadShape::Triangle | HeadShape::HollowTriangle => &[TRIANGLE, &[(2.0, 10.0), (9.0, 10.0)]],
        HeadShape::Diamond | HeadShape::HollowDiamond => &[DIAMOND, &[(2.0, 10.0), (9.0, 10.0)]],
        HeadShape::Dot | HeadShape::HollowDot => &[DOT, &[(2.0, 10.0), (10.0, 10.0)]],
        HeadShape::Bar => &[SHAFT, &[(17.0, 4.5), (17.0, 15.5)]],
        HeadShape::Crow => &[SHAFT, &[(17.0, 5.0), (10.0, 10.0), (17.0, 15.0)]],
        HeadShape::Cross => &[SHAFT, &[(10.0, 6.0), (16.0, 14.0)], &[(16.0, 6.0), (10.0, 14.0)]],
    }
}

/// Where the grid point `(x, y)` lands in `rect`.
fn at(rect: Rect, (x, y): (f32, f32)) -> Pos2 {
    rect.min + egui::vec2(x, y) * (rect.width() / 20.0)
}

pub fn paint(painter: &egui::Painter, rect: Rect, icon: Icon, color: Color32) {
    match icon {
        Icon::Note => return tool_icons::paint(painter, rect, tool_icons::NOTE, color),
        Icon::Bucket => return tool_icons::paint(painter, rect, tool_icons::BUCKET, color),
        Icon::Lasso => return tool_icons::paint(painter, rect, tool_icons::LASSO, color),
        Icon::Laser => return tool_icons::paint_laser(painter, rect, color),
        Icon::AutoShape => return tool_icons::paint(painter, rect, tool_icons::AUTO_SHAPE, color),
        Icon::Drawn(symbol) => return tool_icons::paint_on(painter, rect, symbol.paths, color, f32::from(symbol.grid), Affine::IDENTITY),
        _ => {}
    }
    let width = match icon {
        Icon::Thin => 1.0,
        Icon::Medium => 2.5,
        Icon::Bold => 4.5,
        Icon::Solid | Icon::Dashed | Icon::Dotted | Icon::Even => 2.0,
        _ => 1.4,
    };
    let (all, left) = match icon {
        Icon::Head(head, left) => (head_lines(head), left),
        _ => (lines(icon), false),
    };
    let solid = matches!(icon, Icon::Pressure | Icon::Head(HeadShape::Triangle | HeadShape::Diamond | HeadShape::Dot, _));
    for (i, line) in all.iter().enumerate() {
        let points: Vec<Pos2> = line.iter().map(|&(x, y)| at(rect, (if left { 20.0 - x } else { x }, y))).collect();
        if solid && i == 0 {
            // without the point that closes the outline
            painter.add(Shape::convex_polygon(points[..points.len() - 1].to_vec(), color, Stroke::NONE));
        }
        painter.add(Shape::line(points, Stroke::new(width, color)));
    }
}

/// A square of `side` points in the middle of `rect`, for an icon.
pub fn square(rect: Rect, side: f32) -> Rect {
    Rect::from_center_size(pos2(rect.center().x, rect.center().y), egui::Vec2::splat(side))
}
