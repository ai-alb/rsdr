//! A Mermaid `wardley` map as ordinary shapes: two axes, a dot for each component at its
//! `[visibility, evolution]`, lines between them, dashed red arrows for what evolves. All one group.
//! Syntax: https://mermaid.js.org/syntax/wardley.html (v11.14.0+, read 2026-12-25).

use vello_common::kurbo::{Point, Vec2};

use super::label;
use super::sheet::Sheet;
use crate::doc::{Dash, Fill, Head, Shape, Style};
use crate::shapes::Rgb;

const MOST_LINES: usize = 600;
const MOST_NODES: usize = 200;
const DOT: f64 = 7.0;
const LETTERS: f64 = 15.0;
const RED: Rgb = [224, 49, 49];
const GREY: Rgb = [134, 142, 150];

struct Node {
    name: String,
    /// `[visibility, evolution]`, each 0 to 1.
    at: (f64, f64),
    anchor: bool,
    offset: Option<Vec2>,
    /// What stands in the brackets after it.
    marks: Vec<String>,
}

/// The canvas, its middle at the origin.
struct Field {
    wide: f64,
    high: f64,
}

impl Field {
    fn point(&self, visibility: f64, evolution: f64) -> Point {
        Point::new((evolution.clamp(0.0, 1.0) - 0.5) * self.wide, (0.5 - visibility.clamp(0.0, 1.0)) * self.high)
    }
}

fn number(text: &str) -> Option<f64> {
    text.trim().parse::<f64>().ok().filter(|n| n.is_finite())
}

/// `before [a, b] after`: what is before, the numbers, what is after.
fn bracketed(text: &str) -> Option<(&str, Vec<f64>, &str)> {
    let open = text.find('[')?;
    let close = open + text[open..].find(']')?;
    let numbers = text[open + 1..close].split(',').map(number).collect::<Option<Vec<_>>>()?;
    Some((text[..open].trim(), numbers, text[close + 1..].trim()))
}

fn node(rest: &str, anchor: bool) -> Option<Node> {
    let (name, at, mut after) = bracketed(rest)?;
    let [visibility, evolution] = at[..] else { return None };
    let mut offset = None;
    if let Some(tail) = after.strip_prefix("label") {
        let (_, by, left) = bracketed(tail)?;
        let [x, y] = by[..] else { return None };
        offset = Some(Vec2::new(x.clamp(-500.0, 500.0), y.clamp(-500.0, 500.0)));
        after = left;
    }
    let marks = after.split('(').filter_map(|m| m.split_once(')').map(|(m, _)| m.trim().to_owned())).collect();
    let name = label(name);
    (!name.is_empty()).then_some(Node { name, at: (visibility, evolution), anchor, offset, marks })
}

/// A link line: the two names, the heads at them, dashed, and the words on it.
fn link(line: &str) -> Option<(String, String, Head, Head, bool, String)> {
    // words in quotes on a flow: `A +'text'> B`
    if let Some(start) = line.find("+'") {
        let end = start + 2 + line[start + 2..].find('\'')?;
        let words = label(&line[start + 2..end]);
        let after = &line[end + 1..];
        let (tail, head, after) = if let Some(a) = after.strip_prefix("<>") {
            (Head::Open, Head::Open, a)
        } else if let Some(a) = after.strip_prefix('>') {
            (Head::None, Head::Open, a)
        } else {
            (Head::Open, Head::None, after.strip_prefix('<')?)
        };
        return Some((label(&line[..start]), label(after), tail, head, false, words));
    }
    let operators = [("+<>", Head::Open, Head::Open, false), ("+<", Head::Open, Head::None, false), ("+>", Head::None, Head::Open, false), ("-.->", Head::None, Head::None, true), ("-->", Head::None, Head::None, false), ("->", Head::None, Head::None, false)];
    let (operator, tail, head, dashed) = operators.into_iter().find(|o| line.contains(o.0))?;
    let (from, to) = line.split_once(operator)?;
    let (to, words) = to.split_once(';').unwrap_or((to, ""));
    Some((label(from), label(to), tail, head, dashed, label(words)))
}

/// A straight line or arrow that stops short of the dots at its ends.
fn join(sheet: &mut Sheet, from: Point, to: Point, style: Style, words: &str) {
    let way = to - from;
    let long = way.hypot();
    if long <= DOT * 2.5 {
        return;
    }
    let off = way / long * (DOT + 1.0);
    let shape = if style.tail == Head::None && style.head == Head::None { Shape::Line } else { Shape::Arrow };
    sheet.add(shape, from + off, to - off, style).text = words.to_owned();
}

/// The mark of a component: a circle, or the shape of the way it is sourced.
fn dot(sheet: &mut Sheet, at: Point, marks: &[String], style: Style) {
    let r = Vec2::new(DOT, DOT);
    let has = |mark: &str| marks.iter().any(|m| m == mark);
    if has("build") {
        // a triangle, as a closed line
        let top = at - Vec2::new(0.0, DOT + 1.0);
        let e = sheet.add(Shape::Line, top, top, style);
        e.mid = vec![at + r, at + Vec2::new(-DOT, DOT)];
    } else if has("buy") {
        sheet.add(Shape::Diamond, at - r * 1.3, at + r * 1.3, style);
    } else if has("outsource") {
        sheet.add(Shape::Rectangle, at - r, at + r, style);
    } else {
        if has("market") {
            sheet.add(Shape::Ellipse, at - r * 1.7, at + r * 1.7, style);
        }
        sheet.add(Shape::Ellipse, at - r, at + r, style);
    }
    if has("inertia") {
        let thick = Style { width: 6.0, ..style };
        sheet.add(Shape::Line, at + Vec2::new(DOT * 2.6, -DOT * 1.6), at + Vec2::new(DOT * 2.6, DOT * 1.6), thick);
    }
}

pub(super) fn shapes(text: &str, style: Style) -> Result<(Sheet, bool), &'static str> {
    let lines = text
        .lines()
        .map(str::trim)
        .skip_while(|l| !l.starts_with("wardley"))
        .skip(1)
        .filter(|l| !l.is_empty() && !l.starts_with("%%") && !l.starts_with("```"));
    let mut field = Field { wide: 1100.0, high: 600.0 };
    let mut title = String::new();
    // name and where it ends, as a share of the width
    let mut stages: Vec<(String, Option<f64>)> = ["Genesis", "Custom Built", "Product", "Commodity"].into_iter().map(|s| (s.to_owned(), None)).collect();
    let mut nodes: Vec<Node> = Vec::new();
    let mut links = Vec::new();
    let mut evolves: Vec<(String, f64)> = Vec::new();
    let mut trends: Vec<(String, f64, f64)> = Vec::new();
    // words at a place: notes and forces
    let mut notes: Vec<(String, f64, f64)> = Vec::new();
    let mut forces: Vec<(String, f64, f64, bool)> = Vec::new();
    let mut numbered: Vec<(u32, f64, f64, String)> = Vec::new();
    let mut key_at = None;
    // whether a pipeline is being read, and the pipelines
    let mut piping = false;
    let mut pipes: Vec<(String, Vec<(String, f64)>)> = Vec::new();
    let mut lost = false;
    for (count, line) in lines.enumerate() {
        if count == MOST_LINES || nodes.len() > MOST_NODES {
            return Err("there is too much in the map");
        }
        if piping {
            if line == "}" {
                piping = false;
                continue;
            }
            let child = line.strip_prefix("component ").and_then(bracketed);
            match (child, pipes.last_mut()) {
                (Some((name, at, _)), Some((_, children))) if at.len() == 1 && children.len() < MOST_NODES => children.push((label(name), at[0])),
                _ => lost = true,
            }
            continue;
        }
        let (word, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        let rest = rest.trim();
        match word {
            "title" => title = label(rest),
            "size" => match bracketed(rest) {
                Some((_, size, _)) if size.len() == 2 => field = Field { wide: size[0].clamp(400.0, 3000.0), high: size[1].clamp(300.0, 3000.0) },
                _ => lost = true,
            },
            "component" | "anchor" => match node(rest, word == "anchor") {
                Some(n) => nodes.push(n),
                None => lost = true,
            },
            "evolution" => {
                stages = rest
                    .split("->")
                    .take(12)
                    .map(|s| match s.rsplit_once('@') {
                        Some((name, end)) if number(end).is_some() => (label(name), number(end)),
                        _ => (label(s), None),
                    })
                    .collect();
            }
            "evolve" => match rest.rsplit_once(char::is_whitespace).map(|(name, to)| (label(name), number(to))) {
                Some((name, Some(to))) => evolves.push((name, to)),
                _ => lost = true,
            },
            "pipeline" => {
                let name = label(rest.trim_end_matches('{'));
                pipes.push((name, Vec::new()));
                piping = true;
            }
            "note" | "accelerator" | "deaccelerator" => match bracketed(rest) {
                Some((words, at, _)) if at.len() == 2 => {
                    if word == "note" {
                        notes.push((label(words), at[0], at[1]));
                    } else {
                        forces.push((label(words), at[0], at[1], word == "accelerator"));
                    }
                }
                _ => lost = true,
            },
            "annotations" => match bracketed(rest) {
                Some((_, at, _)) if at.len() == 2 => key_at = Some((at[0], at[1])),
                _ => lost = true,
            },
            // `annotation 1,[0.6, 0.6] "words"`
            "annotation" => match bracketed(rest) {
                Some((n, at, words)) if at.len() == 2 => match n.trim_end_matches(',').trim().parse() {
                    Ok(n) => numbered.push((n, at[0], at[1], label(words))),
                    Err(_) => lost = true,
                },
                _ => lost = true,
            },
            // a trend is given as (evolution, visibility), the other way round
            _ if line.contains("-.- (") => {
                let parts = line.split_once("-.- (").and_then(|(name, at)| {
                    let (x, y) = at.strip_suffix(')')?.split_once(',')?;
                    Some((label(name), number(x)?, number(y)?))
                });
                match parts {
                    Some(t) => trends.push(t),
                    None => lost = true,
                }
            }
            _ => match link(line) {
                Some(l) => links.push(l),
                None => lost = true,
            },
        }
        if nodes.len() + links.len() + notes.len() + numbered.len() + evolves.len() + trends.len() + forces.len() > MOST_LINES {
            return Err("there is too much in the map");
        }
    }
    if nodes.is_empty() {
        return Err("there are no components in it");
    }
    let mut sheet = Sheet::new(style);
    let plain = sheet.plain();
    let (left, top) = (-field.wide / 2.0, -field.high / 2.0);
    let (right, bottom) = (-left, -top);

    // axes, stages and their names
    let faint = Style { stroke: GREY, width: 1.0, dash: Dash::Dashed, ..plain };
    let axis = Style { head: Head::Open, ..plain };
    sheet.add(Shape::Arrow, Point::new(left, bottom), Point::new(left, top), axis);
    sheet.add(Shape::Arrow, Point::new(left, bottom), Point::new(right, bottom), axis);
    let each = 1.0 / stages.len().max(1) as f64;
    let mut start = 0.0;
    for (n, (name, end)) in stages.iter().enumerate() {
        let end = end.unwrap_or((n + 1) as f64 * each).clamp(start, 1.0);
        let (from, to) = (left + start * field.wide, left + end * field.wide);
        if n > 0 {
            sheet.add(Shape::Line, Point::new(from, top), Point::new(from, bottom), faint);
        }
        sheet.text(name, Point::new((from + to) / 2.0, bottom + 6.0), (0.5, 0.0), LETTERS);
        start = end;
    }
    sheet.text("Evolution", Point::new(right, bottom + 30.0), (1.0, 0.0), LETTERS);
    sheet.text("Value chain", Point::new(left - 18.0, 0.0), (0.5, 0.5), LETTERS);
    if let Some(e) = sheet.made.last_mut() {
        e.angle = -std::f64::consts::FRAC_PI_2;
    }
    if !title.is_empty() {
        sheet.text(&title, Point::new(0.0, top - 28.0), (0.5, 0.5), 20.0);
    }

    let spot = |name: &str| nodes.iter().find(|n| n.name == name).map(|n| field.point(n.at.0, n.at.1));
    // pipeline: a box under its component, a small square for each child
    let mut inside: Vec<(String, Point)> = Vec::new();
    for (name, children) in &pipes {
        let Some(node) = nodes.iter().find(|n| &n.name == name) else {
            lost = true;
            continue;
        };
        if children.is_empty() {
            continue;
        }
        let y = field.point(node.at.0, 0.0).y + 34.0;
        let xs: Vec<f64> = children.iter().map(|c| field.point(node.at.0, c.1).x).collect();
        let (low, high) = xs.iter().fold((f64::MAX, f64::MIN), |(l, h), &x| (l.min(x), h.max(x)));
        sheet.add(Shape::Rectangle, Point::new(low - 16.0, y - 14.0), Point::new(high + 16.0, y + 14.0), plain);
        for ((child, _), &x) in children.iter().zip(&xs) {
            let at = Point::new(x, y);
            sheet.add(Shape::Rectangle, at - Vec2::new(DOT, DOT), at + Vec2::new(DOT, DOT), plain);
            sheet.text(child, Point::new(x, y + 18.0), (0.5, 0.0), LETTERS - 2.0);
            inside.push((child.clone(), at));
        }
    }
    let find = |name: &str| spot(name).or_else(|| inside.iter().find(|c| c.0 == name).map(|c| c.1));

    for (from, to, tail, head, dashed, words) in &links {
        let (Some(a), Some(b)) = (find(from), find(to)) else {
            lost = true;
            continue;
        };
        let dash = if *dashed { Dash::Dashed } else { Dash::Solid };
        join(&mut sheet, a, b, Style { tail: *tail, head: *head, dash, width: 1.5, ..plain }, words);
    }
    let change = Style { stroke: RED, dash: Dash::Dashed, head: Head::Open, ..plain };
    for (name, to) in &evolves {
        let Some(node) = nodes.iter().find(|n| &n.name == name) else {
            lost = true;
            continue;
        };
        let (a, b) = (field.point(node.at.0, node.at.1), field.point(node.at.0, *to));
        join(&mut sheet, a, b, change, "");
        sheet.add(Shape::Ellipse, b - Vec2::new(DOT, DOT), b + Vec2::new(DOT, DOT), Style { stroke: RED, ..plain });
    }
    for (name, evolution, visibility) in &trends {
        match spot(name) {
            Some(a) => join(&mut sheet, a, field.point(*visibility, *evolution), Style { stroke: GREY, ..change }, ""),
            None => lost = true,
        }
    }
    let white = Style { fill: Fill::Solid, fill_color: [255, 255, 255], ..plain };
    for node in &nodes {
        let at = field.point(node.at.0, node.at.1);
        if node.anchor {
            sheet.text(&node.name, at + node.offset.unwrap_or(Vec2::new(0.0, -14.0)), (0.5, 0.5), LETTERS + 3.0);
            continue;
        }
        dot(&mut sheet, at, &node.marks, white);
        sheet.text(&node.name, at + node.offset.unwrap_or(Vec2::new(10.0, -12.0)), (0.0, 0.5), LETTERS);
    }
    let boxed = |sheet: &mut Sheet, words: &str, at: Point, style: Style| {
        let size = crate::text::measure(words, style.face, LETTERS);
        sheet.add(Shape::Rectangle, at - size / 2.0 - Vec2::new(8.0, 4.0), at + size / 2.0 + Vec2::new(8.0, 4.0), style).text = words.to_owned();
    };
    let words_style = Style { size: LETTERS, ..plain };
    for (words, visibility, evolution) in &notes {
        sheet.text(words, field.point(*visibility, *evolution), (0.0, 0.5), LETTERS - 1.0);
    }
    // a force: its words on a thick arrow the way it pushes
    for (words, visibility, evolution, onward) in &forces {
        let at = field.point(*visibility, *evolution);
        let half = Vec2::new(36.0, 0.0);
        let (from, to) = if *onward { (at - half, at + half) } else { (at + half, at - half) };
        sheet.add(Shape::Arrow, from, to, Style { width: 6.0, head: Head::Triangle, stroke: GREY, ..plain });
        sheet.text(words, at + Vec2::new(0.0, 16.0), (0.5, 0.5), LETTERS - 2.0);
    }
    for (n, visibility, evolution, _) in &numbered {
        let at = field.point(*visibility, *evolution);
        let r = Vec2::new(12.0, 12.0);
        sheet.add(Shape::Ellipse, at - r, at + r, Style { size: 13.0, ..white }).text = n.to_string();
    }
    if !numbered.is_empty() {
        let key = numbered.iter().map(|(n, _, _, words)| format!("{n}. {words}")).collect::<Vec<_>>().join("\n");
        let (visibility, evolution) = key_at.unwrap_or((0.1, 0.1));
        let at = field.point(visibility, evolution);
        let size = crate::text::measure(&key, words_style.face, LETTERS);
        boxed(&mut sheet, &key, at + size / 2.0, words_style);
    }
    Ok((sheet, lost))
}
