//! A Mermaid `quadrantChart` as ordinary shapes: four filled squares with their names, the axis
//! texts outside, and each point as a dot with its name under it. All one group.

use std::f64::consts::FRAC_PI_2;

use vello_common::kurbo::Point;

use super::{label, sheet::Sheet};
use crate::doc::{Fill, Shape, Style};

const MOST_POINTS: usize = 200;
/// Half the side of the whole chart.
const HALF: f64 = 250.0;
const DOT: f64 = 6.0;

/// The low and high text of `Low --> High`; either may be missing.
fn axis(rest: &str) -> [String; 2] {
    match rest.split_once("-->") {
        Some((low, high)) => [label(low), label(high)],
        None => [label(rest), String::new()],
    }
}

/// `Name: [0.3, 0.6]`, and whether a style written with it is left out.
fn point(line: &str) -> Option<(String, f64, f64, bool)> {
    let (name, rest) = line.rsplit_once('[')?;
    let (both, after) = rest.split_once(']')?;
    let (x, y) = both.split_once(',')?;
    let (x, y): (f64, f64) = (x.trim().parse().ok()?, y.trim().parse().ok()?);
    let name = name.trim().strip_suffix(':')?;
    let (name, class) = name.split_once(":::").map_or((name, false), |(n, _)| (n, true));
    let within = (0.0..=1.0).contains(&x) && (0.0..=1.0).contains(&y);
    within.then(|| (label(name), x, y, class || !after.trim().is_empty()))
}

pub(super) fn shapes<'a>(lines: impl Iterator<Item = &'a str>, style: Style) -> Result<(Sheet, bool), &'static str> {
    let mut title = String::new();
    let (mut across, mut up) = (<[String; 2]>::default(), <[String; 2]>::default());
    // top right, top left, bottom left, bottom right
    let mut names = <[String; 4]>::default();
    let mut points = Vec::new();
    let mut lost = false;
    for line in lines {
        let (word, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        match word {
            "title" => title = label(rest),
            "x-axis" => across = axis(rest),
            "y-axis" => up = axis(rest),
            "quadrant-1" => names[0] = label(rest),
            "quadrant-2" => names[1] = label(rest),
            "quadrant-3" => names[2] = label(rest),
            "quadrant-4" => names[3] = label(rest),
            _ => match point(line) {
                Some((name, x, y, styled)) => {
                    if points.len() == MOST_POINTS {
                        return Err("there are too many points in it");
                    }
                    lost |= styled;
                    points.push((name, x, y));
                }
                None => lost = true,
            },
        }
    }
    if points.is_empty() && names.iter().all(String::is_empty) {
        return Err("there are no quadrants or points in it");
    }
    let mut sheet = Sheet::new(style);
    let plain = sheet.plain();
    let corners = [(0.0, -HALF), (-HALF, -HALF), (-HALF, 0.0), (0.0, 0.0)];
    for (n, (&(x, y), name)) in corners.iter().zip(&names).enumerate() {
        let own = Style { fill: Fill::Solid, fill_color: super::sheet::colour(n), ..plain };
        sheet.add(Shape::Rectangle, Point::new(x, y), Point::new(x + HALF, y + HALF), own);
        if !name.is_empty() {
            // out of the way of the points, when there are any
            let down = if points.is_empty() { HALF / 2.0 } else { 20.0 };
            sheet.text(name, Point::new(x + HALF / 2.0, y + down), (0.5, 0.5), 18.0);
        }
    }
    if !title.is_empty() {
        sheet.text(&title, Point::new(0.0, -HALF - 30.0), (0.5, 0.5), 20.0);
    }
    for (text, side) in across.iter().zip([-0.5, 0.5]) {
        if !text.is_empty() {
            sheet.text(text, Point::new(side * HALF, HALF + 20.0), (0.5, 0.5), 16.0);
        }
    }
    // read from the bottom upwards
    for (text, side) in up.iter().zip([0.5, -0.5]) {
        if !text.is_empty() {
            sheet.text(text, Point::new(-HALF - 20.0, side * HALF), (0.5, 0.5), 16.0);
            if let Some(last) = sheet.made.last_mut() {
                last.angle = -FRAC_PI_2;
            }
        }
    }
    let dot = Style { fill: Fill::Solid, fill_color: plain.stroke, ..plain };
    for (name, x, y) in &points {
        let at = Point::new((x - 0.5) * 2.0 * HALF, (0.5 - y) * 2.0 * HALF);
        sheet.add(Shape::Ellipse, Point::new(at.x - DOT, at.y - DOT), Point::new(at.x + DOT, at.y + DOT), dot);
        if !name.is_empty() {
            sheet.text(name, Point::new(at.x, at.y + DOT + 4.0), (0.5, 0.0), 14.0);
        }
    }
    Ok((sheet, lost))
}
