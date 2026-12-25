//! A Mermaid `block` diagram as ordinary shapes: blocks in a grid of columns, `block ... end`
//! holding a grid of its own, arrows attached to the blocks. All one group.

use std::collections::HashMap;

use vello_common::kurbo::{Point, Rect, Vec2};

use super::look::Looks;
use super::sheet::Sheet;
use super::{bracketed, label, link, Kind, Link, MOST_DEEP, MOST_EDGES, MOST_NODES};
use crate::doc::{Bind, Dash, Fill, Head, Shape, Style, VAlign};

const LETTERS: f64 = 16.0;
const GAP: f64 = 40.0;
const PADDING: f64 = 16.0;
const LOW: f64 = 44.0;
const MOST_ACROSS: usize = 50;

/// A block, or a `block ... end` with its own grid.
struct Thing {
    name: String,
    text: String,
    kind: Kind,
    grid: Option<usize>,
}

#[derive(Default)]
struct Grid {
    columns: Option<usize>,
    /// What stands in it (`None`: a `space`) and over how many columns.
    cells: Vec<(Option<usize>, usize)>,
}

struct Diagram {
    things: Vec<Thing>,
    /// The first one is the whole diagram.
    grids: Vec<Grid>,
    names: HashMap<String, usize>,
    edges: Vec<(usize, usize, Link)>,
    looks: Looks,
    lost: bool,
}

/// The number of `:3` at the start, 1 if there is none.
fn span(s: &mut &str) -> usize {
    let Some(after) = s.strip_prefix(':') else { return 1 };
    let end = after.find(|c: char| !c.is_ascii_digit()).unwrap_or(after.len());
    let Ok(n) = after[..end].parse::<usize>() else { return 1 };
    *s = &after[end..];
    n.clamp(1, MOST_ACROSS)
}

fn word(s: &str) -> (&str, &str) {
    s.split_at(s.find(|c: char| !(c.is_alphanumeric() || c == '_')).unwrap_or(s.len()))
}

impl Diagram {
    /// The block called `name`, put into grid `at` if it is new.
    fn thing(&mut self, name: &str, at: usize) -> Result<usize, &'static str> {
        if let Some(&i) = self.names.get(name) {
            return Ok(i);
        }
        if self.things.len() == MOST_NODES {
            return Err("there are too many blocks in it");
        }
        self.things.push(Thing { name: name.to_owned(), text: label(name), kind: Kind::Box, grid: None });
        let i = self.things.len() - 1;
        self.names.insert(name.to_owned(), i);
        self.grids[at].cells.push((Some(i), 1));
        Ok(i)
    }

    /// The shape written after a name.
    fn shape(&mut self, i: usize, s: &mut &str) {
        // a block arrow: `<["text"]>(right)`, shown as a plain block
        if let Some(inner) = s.strip_prefix("<[") {
            if let Some((text, after)) = inner.split_once("]>") {
                let after = after.strip_prefix('(').and_then(|a| a.split_once(')')).map_or(after, |a| a.1);
                self.things[i].text = label(text);
                self.lost = true;
                *s = after;
                return;
            }
        }
        // slanted sides, shown as a box
        if let Some(inner) = s.strip_prefix("[/").or_else(|| s.strip_prefix("[\\")) {
            if let Some(end) = inner.find("/]").into_iter().chain(inner.find("\\]")).min() {
                self.things[i].text = label(&inner[..end]);
                *s = &inner[end + 2..];
                return;
            }
        }
        // a double circle, shown as a circle
        let double = s.starts_with("(((");
        if double {
            let whole = *s;
            *s = &whole[1..];
        }
        if let Some((text, kind)) = bracketed(s) {
            (self.things[i].text, self.things[i].kind) = (text, kind);
        }
        if double {
            *s = s.strip_prefix(')').unwrap_or(*s);
        }
    }

    /// Blocks and arrows written on one line.
    fn line(&mut self, line: &str, at: usize) -> Result<(), &'static str> {
        let mut rest = line.trim_start();
        let (mut last, mut waiting): (Option<usize>, Option<Link>) = (None, None);
        while !rest.is_empty() {
            let (name, after) = word(rest);
            if name.is_empty() {
                self.lost = true;
                break;
            }
            let mut s = after;
            if name == "space" {
                let wide = span(&mut s);
                self.grids[at].cells.push((None, wide));
                (rest, last) = (s.trim_start(), None);
                continue;
            }
            let i = self.thing(name, at)?;
            self.shape(i, &mut s);
            if let Some(classed) = s.strip_prefix(":::") {
                let end = classed.find(|c: char| !(c.is_alphanumeric() || c == '_' || c == '-')).unwrap_or(classed.len());
                self.looks.give(name, &classed[..end]);
                s = &classed[end..];
            }
            let wide = span(&mut s);
            if wide > 1 {
                if let Some(cell) = self.grids.iter_mut().flat_map(|g| &mut g.cells).find(|c| c.0 == Some(i)) {
                    cell.1 = wide;
                }
            }
            if let (Some(from), Some(arrow)) = (last, waiting.take()) {
                if self.edges.len() == MOST_EDGES {
                    return Err("there are too many arrows in it");
                }
                self.edges.push((from, i, arrow));
            }
            last = Some(i);
            waiting = link(&mut s);
            rest = s.trim_start();
        }
        self.lost |= waiting.is_some();
        Ok(())
    }

    fn across(&self, grid: usize) -> usize {
        let g = &self.grids[grid];
        g.columns.unwrap_or_else(|| g.cells.iter().map(|c| c.1).sum()).clamp(1, MOST_ACROSS)
    }

    /// The cells of a grid parted into rows.
    fn rows(&self, grid: usize) -> Vec<Vec<(Option<usize>, usize)>> {
        let across = self.across(grid);
        let mut rows = vec![Vec::new()];
        let mut used = 0;
        for &(thing, wide) in &self.grids[grid].cells {
            let wide = wide.min(across);
            if used + wide > across {
                rows.push(Vec::new());
                used = 0;
            }
            used += wide;
            if let Some(row) = rows.last_mut() {
                row.push((thing, wide));
            }
        }
        rows
    }

    /// The least size of a thing, and the width of one column inside it (`cells`) if it is a grid.
    fn size(&self, i: usize, style: Style, sizes: &[Vec2], cells: &[f64]) -> Vec2 {
        let thing = &self.things[i];
        let text = crate::text::measure(&thing.text, style.face, LETTERS);
        if let Some(grid) = thing.grid {
            let inside = self.room(grid, sizes, cells[grid]);
            return Vec2::new(inside.x + 2.0 * PADDING, inside.y + 2.0 * PADDING);
        }
        let (w, h) = ((text.x + 32.0).max(80.0), (text.y + 24.0).max(LOW));
        match thing.kind {
            Kind::Circle => Vec2::new(w.max(h), w.max(h)),
            Kind::Diamond => Vec2::new((text.x / 0.55 + 30.0).max(100.0), h * 1.6),
            _ => Vec2::new(w, h),
        }
    }

    fn high(row: &[(Option<usize>, usize)], sizes: &[Vec2]) -> f64 {
        row.iter().filter_map(|c| c.0).map(|i| sizes[i].y).fold(0.0, f64::max).max(LOW)
    }

    /// The room a grid takes with columns `cell` wide.
    fn room(&self, grid: usize, sizes: &[Vec2], cell: f64) -> Vec2 {
        let across = self.across(grid) as f64;
        let rows = self.rows(grid);
        let high: f64 = rows.iter().map(|r| Self::high(r, sizes)).sum();
        Vec2::new(across * cell + (across - 1.0) * GAP, high + GAP * (rows.len() as f64 - 1.0))
    }

    /// Draws a grid from `from`, filling at least `wide`. `placed`: the element and its place for each thing.
    fn draw(&self, grid: usize, from: Point, wide: f64, sizes: &[Vec2], cells: &[f64], sheet: &mut Sheet, placed: &mut [Option<(u64, Rect)>]) {
        let across = self.across(grid) as f64;
        let cell = cells[grid].max((wide - (across - 1.0) * GAP) / across);
        let mut y = from.y;
        for row in self.rows(grid) {
            let high = Self::high(&row, sizes);
            let mut x = from.x;
            for (thing, over) in row {
                let span = over as f64 * cell + (over as f64 - 1.0) * GAP;
                if let Some(i) = thing {
                    let thing = &self.things[i];
                    let mut at = Rect::new(x, y, x + span, y + high);
                    if thing.kind == Kind::Circle {
                        at = Rect::from_center_size(at.center(), (high.min(span), high.min(span)));
                    }
                    let plain = sheet.plain();
                    let mut own = Style { round: thing.kind == Kind::Round, ..plain };
                    let shape = match thing.kind {
                        Kind::Circle => Shape::Ellipse,
                        Kind::Diamond => Shape::Diamond,
                        _ => Shape::Rectangle,
                    };
                    if thing.grid.is_some() {
                        (own.fill, own.valign) = (Fill::None, VAlign::Top);
                    }
                    let e = sheet.add(shape, at.origin(), Point::new(at.x1, at.y1), self.looks.node(&thing.name).on(own));
                    // a `block ... end` has no words of its own
                    if thing.grid.is_none() {
                        e.text = thing.text.clone();
                    }
                    placed[i] = Some((e.id, at));
                    if let Some(inner) = thing.grid {
                        self.draw(inner, at.origin() + Vec2::new(PADDING, PADDING), span - 2.0 * PADDING, sizes, cells, sheet, placed);
                    }
                }
                x += span + GAP;
            }
            y += high + GAP;
        }
    }
}

/// The lines after the first one.
pub(super) fn shapes<'a>(lines: impl Iterator<Item = &'a str>, style: Style) -> Result<(Sheet, bool), &'static str> {
    let mut d = Diagram { things: Vec::new(), grids: vec![Grid::default()], names: HashMap::new(), edges: Vec::new(), looks: Looks::default(), lost: false };
    // the grids being read, innermost last; blocks past the depth limit still to end
    let mut open = vec![0];
    let mut passed = 0;
    for line in lines {
        if d.looks.line(line, &mut d.lost) {
            continue;
        }
        let at = open.last().copied().unwrap_or(0);
        let (first, rest) = word(line);
        match first {
            "columns" => match rest.trim() {
                "auto" => d.grids[at].columns = None,
                n => match n.parse::<usize>() {
                    Ok(n) => d.grids[at].columns = Some(n.clamp(1, MOST_ACROSS)),
                    Err(_) => d.lost = true,
                },
            },
            "end" if rest.trim().is_empty() => {
                if passed > 0 {
                    passed -= 1;
                } else if open.len() > 1 {
                    open.pop();
                } else {
                    d.lost = true;
                }
            }
            "block" if rest.is_empty() || rest.starts_with(':') => {
                if passed > 0 || open.len() > MOST_DEEP {
                    passed += 1;
                    d.lost = true;
                    continue;
                }
                let mut rest = rest;
                let (name, after) = rest.strip_prefix(':').map_or(("", rest), word);
                // `block:3` is a width, not a name
                let name = if name.parse::<usize>().is_ok() { "" } else { name };
                if !name.is_empty() {
                    rest = after;
                }
                let wide = span(&mut rest);
                if d.things.len() == MOST_NODES {
                    return Err("there are too many blocks in it");
                }
                let grid = d.grids.len();
                d.grids.push(Grid::default());
                d.things.push(Thing { name: name.to_owned(), text: String::new(), kind: Kind::Box, grid: Some(grid) });
                if !name.is_empty() {
                    d.names.insert(name.to_owned(), d.things.len() - 1);
                }
                d.grids[at].cells.push((Some(d.things.len() - 1), wide));
                open.push(grid);
            }
            _ => d.line(line, at)?,
        }
    }
    if d.things.is_empty() {
        return Err("there are no blocks in it");
    }

    // inner grids come after the ones holding them: sizes from the last
    let mut sizes = vec![Vec2::ZERO; d.things.len()];
    let mut cells = vec![0.0_f64; d.grids.len()];
    for grid in (0..d.grids.len()).rev() {
        let across = d.across(grid);
        for &(thing, wide) in &d.grids[grid].cells {
            let Some(i) = thing else { continue };
            sizes[i] = d.size(i, style, &sizes, &cells);
            let over = wide.min(across) as f64;
            cells[grid] = cells[grid].max((sizes[i].x - (over - 1.0) * GAP) / over);
        }
    }
    let mut sheet = Sheet::new(style);
    let mut placed = vec![None; d.things.len()];
    let room = d.room(0, &sizes, cells[0]);
    d.draw(0, Point::new(-room.x / 2.0, -room.y / 2.0), room.x, &sizes, &cells, &mut sheet, &mut placed);

    for (number, (from, to, arrow)) in d.edges.iter().enumerate() {
        let (Some((a, at_a)), Some((b, at_b))) = (placed[*from], placed[*to]) else {
            d.lost = true;
            continue;
        };
        // no arrow to itself, nor between a block and one holding it
        if from == to || at_a.contains(at_b.center()) || at_b.contains(at_a.center()) {
            d.lost = true;
            continue;
        }
        let plain = sheet.plain();
        let mut own = Style { tail: arrow.tail, head: arrow.head, ..plain };
        if arrow.dotted {
            own.dash = Dash::Dashed;
        }
        if arrow.thick {
            own.width *= 2.0;
        }
        let shape = if arrow.head == Head::None && arrow.tail == Head::None { Shape::Line } else { Shape::Arrow };
        let e = sheet.add(shape, at_a.center(), at_b.center(), d.looks.link(number).on(own));
        e.text = arrow.text.clone();
        e.bind = [a, b].map(|id| Some(Bind { id, fx: 0.0, fy: 0.0, inside: false, fixed: false }));
    }
    Ok((sheet, d.lost))
}
