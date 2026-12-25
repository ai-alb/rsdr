//! A Mermaid `sankey` / `sankey-beta` as ordinary shapes: a bar for each name, placed in columns
//! by how far it is from a start, and a band as wide as its value for each flow. One group.

use std::collections::HashMap;

use vello_common::kurbo::Point;

use super::{label, sheet::Sheet};
use crate::doc::{Fill, Shape, Style};

const MOST_NODES: usize = 100;
const MOST_FLOWS: usize = 300;
const HIGH: f64 = 420.0;
const COLUMN: f64 = 220.0;
const BAR: f64 = 16.0;
const GAP: f64 = 16.0;
const STEPS: usize = 24;

/// The three cells of `from,to,value`; a quoted one may hold commas and doubled quotes.
fn cells(line: &str) -> Vec<String> {
    let (mut out, mut cell, mut quoted) = (Vec::new(), String::new(), false);
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                cell.push('"');
                chars.next();
            }
            '"' => quoted = !quoted,
            ',' if !quoted => out.push(std::mem::take(&mut cell)),
            _ => cell.push(c),
        }
    }
    out.push(cell);
    out
}

pub(super) fn shapes<'a>(lines: impl Iterator<Item = &'a str>, style: Style) -> Result<(Sheet, bool), &'static str> {
    let mut names: Vec<String> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    let mut flows: Vec<(usize, usize, f64)> = Vec::new();
    let mut lost = false;
    for line in lines {
        let parts = cells(line);
        let [from, to, value] = parts.as_slice() else {
            lost = true;
            continue;
        };
        let value = value.trim().parse::<f64>().ok().filter(|&v| v > 0.0 && v <= 1e15);
        let (from, to) = (label(from), label(to));
        let Some(value) = value.filter(|_| !from.is_empty() && !to.is_empty() && from != to) else {
            lost = true;
            continue;
        };
        if flows.len() == MOST_FLOWS {
            return Err("there are too many flows in it");
        }
        let mut at = |name: String| {
            *index.entry(name.clone()).or_insert_with(|| {
                names.push(name);
                names.len() - 1
            })
        };
        let pair = (at(from), at(to));
        if names.len() > MOST_NODES {
            return Err("there are too many names in it");
        }
        flows.push((pair.0, pair.1, value));
    }
    if flows.is_empty() {
        return Err("there are no flows in it");
    }
    // each name one column past the furthest that flows into it
    let mut column = vec![0_usize; names.len()];
    for round in 0..=names.len() {
        let mut moved = false;
        for &(from, to, _) in &flows {
            if column[to] <= column[from] {
                column[to] = column[from] + 1;
                moved = true;
            }
        }
        if !moved {
            break;
        }
        if round == names.len() {
            return Err("its flows run in a circle");
        }
    }
    let mut into = vec![0.0; names.len()];
    let mut out = vec![0.0; names.len()];
    for &(from, to, value) in &flows {
        out[from] += value;
        into[to] += value;
    }
    let size: Vec<f64> = into.iter().zip(&out).map(|(&a, &b): (&f64, &f64)| a.max(b)).collect();
    let columns = column.iter().copied().max().unwrap_or(0) + 1;
    let members: Vec<Vec<usize>> = (0..columns).map(|c| (0..names.len()).filter(|&n| column[n] == c).collect()).collect();
    // one scale for all, so that the fullest column just fits
    let scale = members.iter().map(|m| {
        let total: f64 = m.iter().map(|&n| size[n]).sum();
        (HIGH - GAP * m.len().saturating_sub(1) as f64).max(HIGH / 4.0) / total
    }).fold(f64::MAX, f64::min);
    let mut corner = vec![Point::ZERO; names.len()];
    for (c, mine) in members.iter().enumerate() {
        let tall: f64 = mine.iter().map(|&n| size[n] * scale + GAP).sum::<f64>() - GAP;
        let mut y = -tall / 2.0;
        for &n in mine {
            corner[n] = Point::new(c as f64 * (COLUMN + BAR), y);
            y += size[n] * scale + GAP;
        }
    }
    let mut sheet = Sheet::new(style);
    let plain = sheet.plain();
    // bands leave and arrive in the order of the other ends, so that fewer of them cross
    let mut order: Vec<usize> = (0..flows.len()).collect();
    order.sort_by(|&a, &b| corner[flows[a].1].y.total_cmp(&corner[flows[b].1].y).then(corner[flows[a].0].y.total_cmp(&corner[flows[b].0].y)));
    let mut used_out = vec![0.0; names.len()];
    let mut used_in = vec![0.0; names.len()];
    for f in order {
        let (from, to, value) = flows[f];
        let wide = value * scale;
        let (x0, x1) = (corner[from].x + BAR, corner[to].x);
        let (y0, y1) = (corner[from].y + used_out[from], corner[to].y + used_in[to]);
        used_out[from] += wide;
        used_in[to] += wide;
        // level at both ends
        let curve = |a: f64, b: f64, t: f64| Point::new(x0 + (x1 - x0) * t, a + (b - a) * t * t * (3.0 - 2.0 * t));
        let top = (0..=STEPS).map(|i| curve(y0, y1, i as f64 / STEPS as f64));
        let under = (0..=STEPS).rev().map(|i| curve(y0 + wide, y1 + wide, i as f64 / STEPS as f64));
        let points: Vec<Point> = top.chain(under).collect();
        let colour = super::sheet::colour(from);
        let own = Style { fill: Fill::Solid, fill_color: colour, stroke: colour, width: 1.0, opacity: style.opacity / 2, ..plain };
        let band = sheet.add(Shape::Line, Point::new(x0, y0), Point::new(x0, y0), own);
        band.mid = points;
    }
    for (n, name) in names.iter().enumerate() {
        let own = Style { fill: Fill::Solid, fill_color: super::sheet::colour(n), ..plain };
        let p = corner[n];
        let tall = (size[n] * scale).max(2.0);
        sheet.add(Shape::Rectangle, p, Point::new(p.x + BAR, p.y + tall), own);
        let words = format!("{name} {}", size[n]);
        let middle = p.y + tall / 2.0;
        if column[n] + 1 == columns {
            sheet.text(&words, Point::new(p.x - 6.0, middle), (1.0, 0.5), 14.0);
        } else {
            sheet.text(&words, Point::new(p.x + BAR + 6.0, middle), (0.0, 0.5), 14.0);
        }
    }
    Ok((sheet, lost))
}
