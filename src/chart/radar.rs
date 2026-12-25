//! The radar chart: a spoke for each label, a closed line for each series.

use std::f64::consts::{FRAC_PI_2, TAU};

use vello_common::kurbo::{Point, Vec2};

use super::{Made, Table, COLOURS, GAP, LETTERS};
use crate::doc::{Fill, Shape, Style};

const RADIUS: f64 = 128.0;
const RINGS: usize = 4;
/// Least number of spokes that makes an area.
const FEWEST: usize = 3;
/// One series spread wider than this is drawn on a log scale, so the small values show.
const SPREAD: f64 = 100.0;
/// A label longer than this is broken at a space.
const LINE_LETTERS: usize = 18;

fn wrap(text: &str) -> String {
    let mut out = String::new();
    let mut line = 0;
    for word in text.split_whitespace() {
        let long = word.chars().count();
        if line > 0 && line + 1 + long > LINE_LETTERS {
            out.push('\n');
            line = 0;
        } else if line > 0 {
            out.push(' ');
            line += 1;
        }
        out.push_str(word);
        line += long;
    }
    out
}

/// A closed line through `points`.
fn ring(out: &mut Made, points: &[Point], style: Style) {
    if let Some(&first) = points.first() {
        out.add(Shape::Line, first, first, style).mid = points[1..].to_vec();
    }
}

/// Adds the chart, centred on the origin; true when it is on a log scale.
pub(super) fn draw(out: &mut Made, table: &Table, plain: Style, faint: Style) -> Result<bool, &'static str> {
    let spokes = table.labels.len();
    if spokes < FEWEST {
        return Err("a radar chart needs at least three values");
    }
    let values = || table.series.iter().flat_map(|s| s.1.iter().copied()).filter(|&v| v > 0.0);
    let most = values().fold(0.0, f64::max);
    let least = values().fold(most, f64::min);
    let log = table.series.len() == 1 && least > 0.0 && most / least >= SPREAD;
    let share = |v: f64| {
        let v = v.max(0.0);
        if most <= 0.0 {
            0.0
        } else if log {
            v.ln_1p() / most.ln_1p()
        } else {
            v / most
        }
    };
    let way = |i: usize| {
        let (sin, cos) = (TAU * i as f64 / spokes as f64 - FRAC_PI_2).sin_cos();
        Vec2::new(cos, sin)
    };

    for level in 1..=RINGS {
        let far = RADIUS * level as f64 / RINGS as f64;
        let points: Vec<Point> = (0..spokes).map(|i| (way(i) * far).to_point()).collect();
        ring(out, &points, faint);
    }
    let (mut top, mut bottom) = (-RADIUS, RADIUS);
    for (i, label) in table.labels.iter().enumerate() {
        let way = way(i);
        out.add(Shape::Line, Point::ZERO, (way * RADIUS).to_point(), faint);
        let label = wrap(label);
        if label.is_empty() {
            continue;
        }
        // beside the chart the text starts or ends at the spoke, above and below it is centred
        let across = if way.x > 0.35 {
            0.0
        } else if way.x < -0.35 {
            1.0
        } else {
            0.5
        };
        let down = 0.5 - way.y * 0.5;
        let e = out.text(&label, (way * (RADIUS + GAP)).to_point(), (across, down), plain);
        top = top.min(e.from.y);
        bottom = bottom.max(e.to.y);
    }

    for (s, (_, values)) in table.series.iter().enumerate() {
        let colour = COLOURS[s % COLOURS.len()];
        let points: Vec<Point> = values.iter().enumerate().map(|(i, &v)| (way(i) * (share(v) * RADIUS)).to_point()).collect();
        ring(out, &points, Style { stroke: colour, fill: Fill::None, width: 2.0, ..plain });
    }

    if !table.title.is_empty() {
        out.text(&wrap(&table.title), Point::new(0.0, top - GAP), (0.5, 1.0), Style { size: 20.0, ..plain });
    }
    if table.series.len() > 1 {
        out.legend(table, 0.0, bottom + GAP * 2.0, LETTERS, plain);
    }
    Ok(log)
}
