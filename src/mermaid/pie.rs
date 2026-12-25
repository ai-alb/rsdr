//! A Mermaid `pie` as ordinary shapes: each slice a closed, filled line, with a key beside the
//! circle. All one group.

use std::f64::consts::{FRAC_PI_2, TAU};

use vello_common::kurbo::{Point, Vec2};

use super::{label, sheet::Sheet};
use crate::doc::{Fill, Shape, Style};

const MOST_SLICES: usize = 50;
const RADIUS: f64 = 150.0;
const SWATCH: f64 = 14.0;
const ROW: f64 = 28.0;

/// `"Dogs" : 386`
fn slice(line: &str) -> Option<(String, f64)> {
    let (name, value) = line.rsplit_once(':')?;
    let value: f64 = value.trim().parse().ok()?;
    (value > 0.0 && value <= 1e15).then(|| (label(name), value))
}

pub(super) fn shapes<'a>(first: &str, lines: impl Iterator<Item = &'a str>, style: Style) -> Result<(Sheet, bool), &'static str> {
    let (mut title, mut slices, mut data, mut lost) = (String::new(), Vec::new(), false, false);
    // `pie showData title Pets`: the rest may stand on the first line
    let mut head = first.strip_prefix("pie").unwrap_or("").trim();
    if let Some(rest) = head.strip_prefix("showData") {
        (data, head) = (true, rest.trim());
    }
    if let Some(rest) = head.strip_prefix("title ") {
        title = label(rest);
    }
    for line in lines {
        if let Some(rest) = line.strip_prefix("title ") {
            title = label(rest);
        } else if line == "showData" {
            data = true;
        } else if let Some(found) = slice(line) {
            if slices.len() == MOST_SLICES {
                return Err("there are too many slices in it");
            }
            slices.push(found);
        } else {
            lost = true;
        }
    }
    let total: f64 = slices.iter().map(|s| s.1).sum();
    if slices.is_empty() {
        return Err("there are no slices in it");
    }
    let mut sheet = Sheet::new(style);
    let plain = sheet.plain();
    if !title.is_empty() {
        sheet.text(&title, Point::new(0.0, -RADIUS - 30.0), (0.5, 0.5), 20.0);
    }
    let mut turn = -FRAC_PI_2;
    for (n, (name, value)) in slices.iter().enumerate() {
        let share = value / total;
        let own = Style { fill: Fill::Solid, fill_color: super::sheet::colour(n), ..plain };
        if slices.len() == 1 {
            sheet.add(Shape::Ellipse, Point::new(-RADIUS, -RADIUS), Point::new(RADIUS, RADIUS), own);
        } else {
            // from the middle, round the edge, and back
            let steps = (share * 90.0).ceil().max(2.0) as usize;
            let edge = (0..=steps).map(|i| {
                let a = turn + share * TAU * i as f64 / steps as f64;
                Point::ZERO + Vec2::new(a.cos(), a.sin()) * RADIUS
            });
            let wedge = sheet.add(Shape::Line, Point::ZERO, Point::ZERO, own);
            wedge.mid = edge.collect();
        }
        turn += share * TAU;
        let y = (n as f64 - (slices.len() - 1) as f64 / 2.0) * ROW;
        let x = RADIUS + 40.0;
        sheet.add(Shape::Rectangle, Point::new(x, y - SWATCH / 2.0), Point::new(x + SWATCH, y + SWATCH / 2.0), own);
        let percent = share * 100.0;
        let key = if data { format!("{name} [{value}] {percent:.1} %") } else { format!("{name} {percent:.1} %") };
        sheet.text(&key, Point::new(x + SWATCH + 10.0, y), (0.0, 0.5), 16.0);
    }
    Ok((sheet, lost))
}
