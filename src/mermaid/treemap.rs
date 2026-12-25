//! A Mermaid `treemap` as ordinary shapes: a rectangle for each name, as large as its value,
//! a section holding those indented under it. All one group.

use vello_common::kurbo::{Point, Rect};

use super::look::Looks;
use super::sheet::{colour, Sheet};
use super::{label, MOST_DEEP, MOST_NODES};
use crate::doc::{Fill, Shape, Style, VAlign};

const WIDE: f64 = 960.0;
const HIGH: f64 = 600.0;
const LETTERS: f64 = 16.0;
/// Room for the name of a section, and the space round what it holds.
const HEAD: f64 = 28.0;
const PADDING: f64 = 6.0;

struct Item {
    name: String,
    class: String,
    /// What is written, none for a section.
    value: Option<f64>,
    /// Its own value, or that of all it holds.
    total: f64,
    held: Vec<usize>,
}

/// `"name": 12:::class`
fn item(line: &str) -> Option<(String, Option<f64>, String)> {
    let (name, rest) = line.strip_prefix('"')?.split_once('"')?;
    let (rest, class) = rest.split_once(":::").unwrap_or((rest, ""));
    let rest = rest.trim();
    let value = match rest.strip_prefix(':').or_else(|| rest.strip_prefix(',')) {
        Some(number) => Some(number.trim().replace([',', '_'], "").parse::<f64>().ok().filter(|v| (0.0..=1e15).contains(v))?),
        None if rest.is_empty() => None,
        None => return None,
    };
    Some((label(name), value, class.trim().to_owned()))
}

/// The worst shape in a row of these areas laid along a side this long: 1 is square.
fn worst(areas: &[f64], side: f64) -> f64 {
    let sum: f64 = areas.iter().sum();
    let most = areas.iter().copied().fold(0.0, f64::max);
    let least = areas.iter().copied().fold(f64::MAX, f64::min);
    (side * side * most / (sum * sum)).max(sum * sum / (side * side * least))
}

/// `room` parted into areas in proportion to `values` (all above zero, largest first), each
/// as near to square as may be.
fn squares(values: &[f64], mut room: Rect) -> Vec<Rect> {
    let total: f64 = values.iter().sum();
    let areas: Vec<f64> = values.iter().map(|v| v / total * room.width() * room.height()).collect();
    let mut out = Vec::with_capacity(areas.len());
    let mut from = 0;
    while from < areas.len() {
        let side = room.width().min(room.height()).max(1e-9);
        let mut to = from + 1;
        while to < areas.len() && worst(&areas[from..=to], side) <= worst(&areas[from..to], side) {
            to += 1;
        }
        let deep = areas[from..to].iter().sum::<f64>() / side;
        let upright = room.width() >= room.height();
        let mut at = if upright { room.y0 } else { room.x0 };
        for area in &areas[from..to] {
            let long = area / deep.max(1e-9);
            out.push(if upright { Rect::new(room.x0, at, room.x0 + deep, at + long) } else { Rect::new(at, room.y0, at + long, room.y0 + deep) });
            at += long;
        }
        if upright {
            room.x0 += deep;
        } else {
            room.y0 += deep;
        }
        from = to;
    }
    out
}

struct Map {
    items: Vec<Item>,
    looks: Looks,
    lost: bool,
}

impl Map {
    /// Draws the items `held` into `room`; `tint`: the colour of the section they are in.
    fn draw(&mut self, held: &[usize], room: Rect, tint: Option<usize>, sheet: &mut Sheet) {
        let mut order: Vec<usize> = held.iter().copied().filter(|&i| self.items[i].total > 0.0).collect();
        self.lost |= order.len() != held.len();
        order.sort_by(|&a, &b| self.items[b].total.total_cmp(&self.items[a].total));
        let values: Vec<f64> = order.iter().map(|&i| self.items[i].total).collect();
        for (n, (i, at)) in order.into_iter().zip(squares(&values, room)).enumerate() {
            let tint_here = tint.unwrap_or(n);
            let at = at.inset(-2.0);
            if at.width() <= 4.0 || at.height() <= 4.0 {
                self.lost = true;
                continue;
            }
            let item = &self.items[i];
            let section = item.value.is_none();
            let plain = sheet.plain();
            let own = if section { Style { fill: Fill::None, valign: VAlign::Top, ..plain } } else { Style { fill: Fill::Solid, fill_color: colour(tint_here), ..plain } };
            let fits = |text: &str| {
                let size = crate::text::measure(text, plain.face, LETTERS);
                size.x + 8.0 <= at.width() && size.y + 4.0 <= at.height()
            };
            let text = if section {
                Some(item.name.clone()).filter(|t| fits(t))
            } else {
                let both = format!("{}\n{}", item.name, item.value.unwrap_or_default());
                [both, item.name.clone()].into_iter().find(|t| fits(t))
            };
            let look = if item.class.is_empty() { own } else { self.looks.node(&item.name).on(own) };
            let e = sheet.add(Shape::Rectangle, at.origin(), Point::new(at.x1, at.y1), look);
            self.lost |= text.is_none();
            e.text = text.unwrap_or_default();
            if section {
                let inside = Rect::new(at.x0 + PADDING, at.y0 + HEAD, at.x1 - PADDING, at.y1 - PADDING);
                if inside.width() > 4.0 && inside.height() > 4.0 {
                    let held = item.held.clone();
                    self.draw(&held, inside, Some(tint_here), sheet);
                } else {
                    self.lost = true;
                }
            }
        }
    }
}

pub(super) fn shapes(text: &str, style: Style) -> Result<(Sheet, bool), &'static str> {
    let mut map = Map { items: Vec::new(), looks: Looks::default(), lost: false };
    let mut top = Vec::new();
    // the sections a line may belong to: indent and item
    let mut open: Vec<(usize, usize)> = Vec::new();
    let lines = text.lines().skip_while(|l| !l.trim().starts_with("treemap")).skip(1);
    for line in lines {
        let words = line.trim();
        if words.is_empty() || words.starts_with("%%") || words.starts_with("```") || map.looks.line(words, &mut map.lost) {
            continue;
        }
        let Some((name, value, class)) = item(words) else {
            map.lost = true;
            continue;
        };
        let indent = line.chars().take_while(|c| c.is_whitespace()).count();
        while open.last().is_some_and(|o| o.0 >= indent) {
            open.pop();
        }
        if map.items.len() == MOST_NODES {
            return Err("there are too many names in it");
        }
        if open.len() == MOST_DEEP {
            return Err("its sections go too deep");
        }
        let i = map.items.len();
        if !class.is_empty() {
            map.looks.give(&name, &class);
        }
        map.items.push(Item { name, class, value, total: value.unwrap_or(0.0), held: Vec::new() });
        match open.last() {
            Some(&(_, parent)) => map.items[parent].held.push(i),
            None => top.push(i),
        }
        if value.is_none() {
            open.push((indent, i));
        }
    }
    // what a section holds comes after it: totals from the last
    for i in (0..map.items.len()).rev() {
        if map.items[i].value.is_none() {
            map.items[i].total = map.items[i].held.iter().map(|&h| map.items[h].total).sum();
        }
    }
    if !map.items.iter().any(|i| i.total > 0.0) {
        return Err("there are no values in it");
    }
    let mut sheet = Sheet::new(style);
    map.draw(&top, Rect::new(-WIDE / 2.0, -HIGH / 2.0, WIDE / 2.0, HIGH / 2.0), None, &mut sheet);
    Ok((sheet, map.lost))
}
