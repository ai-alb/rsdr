//! A Mermaid `sequenceDiagram` as ordinary shapes: a box above and below each lifeline, an
//! arrow for each message, a box for each note, and a dashed frame for `loop`, `alt` and the
//! like. The whole diagram is one group, so it moves as one.

use std::collections::HashMap;

use vello_common::kurbo::{Point, Vec2};

use super::layout::blank;
use super::{label, MOST_DEEP, MOST_EDGES, MOST_NODES};
use crate::doc::{Dash, Element, Fill, Head, LineShape, Shape, Style, VAlign};

/// Least space between two lifelines, and between two boxes.
const APART: f64 = 160.0;
const BESIDE: f64 = 40.0;
/// Space between a frame and what it holds, and above and below a row.
const PADDING: f64 = 20.0;
const ROW: f64 = 18.0;

/// Longest first, so that none is taken for a shorter one inside it.
const ARROWS: [(&str, Head, bool, bool); 10] = [
    // text, head, dotted, both ends
    ("<<-->>", Head::Triangle, true, true),
    ("<<->>", Head::Triangle, false, true),
    ("-->>", Head::Triangle, true, false),
    ("->>", Head::Triangle, false, false),
    ("-->", Head::None, true, false),
    ("--x", Head::Cross, true, false),
    ("--)", Head::Open, true, false),
    ("->", Head::None, false, false),
    ("-x", Head::Cross, false, false),
    ("-)", Head::Open, false, false),
];

#[derive(Clone, Copy)]
enum Side {
    Left,
    Right,
    Over,
}

enum Step {
    Message { from: usize, to: usize, text: String, head: Head, dotted: bool, both: bool },
    Note { side: Side, first: usize, last: usize, text: String },
    /// The start of a `loop`, `alt` ...; `None`: one that draws no frame.
    Open(Option<String>),
    /// `else`, `and`, `option`.
    Divide(String),
    Close,
}

#[derive(Default)]
struct Diagram {
    names: HashMap<String, usize>,
    /// The text of each one's box, and whether it is an `actor`.
    people: Vec<(String, bool)>,
    steps: Vec<Step>,
    /// Blocks still open: whether each draws a frame.
    open: Vec<bool>,
    /// The number of the next message, with `autonumber`.
    number: Option<usize>,
    lost: bool,
}

impl Diagram {
    fn person(&mut self, name: &str) -> Result<usize, &'static str> {
        if let Some(&i) = self.names.get(name) {
            return Ok(i);
        }
        if self.people.len() == MOST_NODES {
            return Err("there are too many participants in it");
        }
        self.people.push((label(name), false));
        self.names.insert(name.to_owned(), self.people.len() - 1);
        Ok(self.people.len() - 1)
    }

    fn step(&mut self, step: Step) -> Result<(), &'static str> {
        if self.steps.len() >= MOST_EDGES {
            return Err("there are too many messages in it");
        }
        self.steps.push(step);
        Ok(())
    }

    /// `participant A`, `actor A as Alice`.
    fn declare(&mut self, rest: &str, actor: bool) -> Result<(), &'static str> {
        let (name, shown) = match rest.split_once(" as ") {
            Some((name, shown)) => (name.trim(), Some(shown)),
            None => (rest, None),
        };
        if name.is_empty() {
            self.lost = true;
            return Ok(());
        }
        let i = self.person(name)?;
        if let Some(shown) = shown {
            self.people[i].0 = label(shown);
        }
        self.people[i].1 = actor;
        Ok(())
    }

    /// `over A,B: text`, `left of A: text`.
    fn note(&mut self, rest: &str) -> Result<(), &'static str> {
        let Some((place, text)) = rest.split_once(':') else {
            self.lost = true;
            return Ok(());
        };
        let place = place.trim();
        let found = [("left of ", Side::Left), ("right of ", Side::Right), ("over ", Side::Over)]
            .into_iter()
            .find_map(|(words, side)| Some((side, place.get(..words.len()).filter(|p| p.eq_ignore_ascii_case(words)).map(|_| &place[words.len()..])?)));
        let Some((side, names)) = found else {
            self.lost = true;
            return Ok(());
        };
        let mut over = Vec::new();
        for name in names.split(',').map(str::trim).filter(|n| !n.is_empty()) {
            over.push(self.person(name)?);
        }
        let (Some(&first), Some(&last)) = (over.iter().min(), over.iter().max()) else {
            self.lost = true;
            return Ok(());
        };
        self.step(Step::Note { side, first, last, text: label(text) })
    }

    /// `A->>B: text`
    fn message(&mut self, line: &str) -> Result<(), &'static str> {
        let (head_part, text) = line.split_once(':').unwrap_or((line, ""));
        let found = head_part.char_indices().find_map(|(at, _)| ARROWS.iter().find(|a| head_part[at..].starts_with(a.0)).map(|a| (at, *a)));
        let Some((at, (arrow, head, dotted, both))) = found else {
            self.lost = true;
            return Ok(());
        };
        let from = head_part[..at].trim();
        let mut to = head_part[at + arrow.len()..].trim();
        // `+` and `-` start and end an activation, which is not drawn
        if let Some(rest) = to.strip_prefix(['+', '-']) {
            to = rest.trim();
            self.lost = true;
        }
        if from.is_empty() || to.is_empty() {
            self.lost = true;
            return Ok(());
        }
        let (from, to) = (self.person(from)?, self.person(to)?);
        let mut text = label(text);
        if let Some(number) = self.number {
            text = format!("{number}. {text}");
            self.number = Some(number + 1);
        }
        self.step(Step::Message { from, to, text, head, dotted, both })
    }

    /// Start a block; `title` `None`: no frame for it.
    fn open(&mut self, title: Option<String>) -> Result<(), &'static str> {
        if self.open.len() == MOST_DEEP {
            return Err("its blocks are nested too deeply");
        }
        self.open.push(title.is_some());
        self.step(Step::Open(title))
    }

    fn line(&mut self, line: &str) -> Result<(), &'static str> {
        let (word, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        let rest = rest.trim();
        match word {
            "participant" => self.declare(rest, false),
            "actor" => self.declare(rest, true),
            "create" => {
                self.lost = true;
                match rest.strip_prefix("actor ") {
                    Some(name) => self.declare(name.trim(), true),
                    None => self.declare(rest.strip_prefix("participant ").unwrap_or(rest).trim(), false),
                }
            }
            "Note" | "note" => self.note(rest),
            "autonumber" => {
                self.number = if rest == "off" { None } else { Some(rest.split_whitespace().next().and_then(|n| n.parse().ok()).unwrap_or(1).min(1_000_000)) };
                Ok(())
            }
            "loop" | "alt" | "opt" | "par" | "critical" | "break" => self.open(Some(if rest.is_empty() { word.to_owned() } else { format!("{word}: {}", label(rest)) })),
            // a coloured area, and a group of participants: what is in them is kept
            "rect" | "box" => {
                self.lost = true;
                self.open(None)
            }
            "else" | "and" | "option" => {
                if self.open.last() == Some(&true) {
                    self.step(Step::Divide(label(rest)))
                } else {
                    self.lost = true;
                    Ok(())
                }
            }
            "end" => {
                if self.open.pop().is_some() {
                    self.step(Step::Close)
                } else {
                    self.lost = true;
                    Ok(())
                }
            }
            "activate" | "deactivate" | "destroy" | "title" | "title:" | "link" | "links" | "properties" | "details" => {
                self.lost = true;
                Ok(())
            }
            _ => self.message(line),
        }
    }
}

fn parse<'a>(lines: impl Iterator<Item = &'a str>) -> Result<Diagram, &'static str> {
    let mut diagram = Diagram::default();
    for line in lines {
        diagram.line(line)?;
    }
    // blocks left open end with the text
    while diagram.open.pop().is_some() {
        diagram.lost = true;
        diagram.step(Step::Close)?;
    }
    if diagram.people.is_empty() {
        return Err("there are no participants in it");
    }
    Ok(diagram)
}

/// How far a message from a lifeline to itself reaches out.
fn reach(text: Vec2) -> f64 {
    // out and back make the line long enough that the label does not wrap
    (text.x / 1.4 + 1.0).max(text.x / 2.0 + 15.0).max(50.0)
}

/// Where each lifeline stands: far enough apart for the boxes, the texts and the notes.
fn columns(diagram: &Diagram, boxes: &[f64], measure: &impl Fn(&str) -> Vec2) -> Vec<f64> {
    let count = boxes.len();
    let mut x = vec![0.0; count];
    for i in 1..count {
        x[i] = x[i - 1] + APART.max((boxes[i - 1] + boxes[i]) / 2.0 + BESIDE);
    }
    // move `b` and all after it until it is `least` from `a`
    let widen = |x: &mut Vec<f64>, a: usize, b: usize, least: f64| {
        let short = least - (x[b] - x[a]);
        if short > 0.0 {
            x[b..].iter_mut().for_each(|v| *v += short);
        }
    };
    for step in &diagram.steps {
        match step {
            Step::Message { from, to, text, .. } => {
                let size = measure(text);
                let (a, b) = (*from.min(to), *from.max(to));
                if a != b {
                    // a label wraps beyond 7 tenths of its line
                    widen(&mut x, a, b, size.x / 0.7 + 30.0);
                } else if a + 1 < count {
                    widen(&mut x, a, a + 1, reach(size) + size.x / 2.0 + 20.0);
                }
            }
            Step::Note { side, first, last, text } => {
                let wide = measure(text).x + 30.0;
                let (left, right) = match side {
                    Side::Left => (wide + 30.0, 0.0),
                    Side::Right => (0.0, wide + 30.0),
                    Side::Over if first == last => (wide / 2.0 + PADDING, wide / 2.0 + PADDING),
                    Side::Over => (0.0, 0.0),
                };
                if left > 0.0 && *first > 0 {
                    widen(&mut x, first - 1, *first, left);
                }
                if right > 0.0 && last + 1 < count {
                    widen(&mut x, *last, last + 1, right);
                }
            }
            _ => {}
        }
    }
    x
}

/// A block being drawn.
struct Frame {
    title: String,
    top: f64,
    left: f64,
    right: f64,
    /// Height and text of each `else`.
    parts: Vec<(f64, String)>,
}

/// Let every open frame hold `left` to `right`.
fn cover(open: &mut [Option<Frame>], left: f64, right: f64) {
    if let Some(frame) = open.iter_mut().rev().find_map(Option::as_mut) {
        frame.left = frame.left.min(left);
        frame.right = frame.right.max(right);
    }
}

fn push(out: &mut Vec<Element>, mut e: Element, text: String) {
    e.id = out.len() as u64 + 1;
    e.seed = e.id;
    e.text = text;
    e.groups = vec![1];
    out.push(e);
}

/// The shapes around the origin, and whether something in the text was left out.
pub(super) fn shapes<'a>(lines: impl Iterator<Item = &'a str>, style: Style) -> Result<(Vec<Element>, bool), &'static str> {
    let diagram = parse(lines)?;
    let measure = |text: &str| if text.is_empty() { Vec2::ZERO } else { crate::text::measure(text, style.face, style.size) };
    let names: Vec<Vec2> = diagram.people.iter().map(|p| measure(&p.0)).collect();
    let boxes: Vec<f64> = names.iter().map(|n| (n.x + 40.0).max(100.0)).collect();
    let tall = names.iter().map(|n| n.y).fold(0.0, f64::max) + 30.0;
    let x = columns(&diagram, &boxes, &measure);

    let plain = Style { fill: Fill::None, line: LineShape::Straight, tail: Head::None, head: Head::None, ..style };
    let dashed = Style { dash: Dash::Dashed, width: (style.width / 2.0).max(1.0), ..plain };
    let framed = Style { round: false, valign: VAlign::Top, ..dashed };

    let mut messages = Vec::new();
    let mut open: Vec<Option<Frame>> = Vec::new();
    let mut y = tall + PADDING;
    for step in &diagram.steps {
        match step {
            Step::Message { from, to, text, head, dotted, both } => {
                let size = measure(text);
                let half = size.y.max(20.0) / 2.0;
                y += half + ROW;
                let mut own = Style { head: *head, tail: if *both { *head } else { Head::None }, ..plain };
                if *dotted {
                    own.dash = Dash::Dashed;
                }
                let (a, b) = (x[*from], x[*to]);
                let mut e = blank(Shape::Arrow, Point::new(a, y), Point::new(b, y), own);
                if from == to {
                    let out_to = a + reach(size);
                    let down = size.y.max(30.0);
                    e.mid = vec![Point::new(out_to, y), Point::new(out_to, y + down)];
                    e.to = Point::new(a, y + down);
                    cover(&mut open, a, out_to + size.x / 2.0);
                    y += down;
                } else {
                    cover(&mut open, a.min(b), a.max(b));
                }
                messages.push((e, text.clone()));
                y += half;
            }
            Step::Note { side, first, last, text } => {
                let size = measure(text);
                let wide = size.x + 30.0;
                let high = size.y.max(20.0) + 20.0;
                let (left, right) = match side {
                    Side::Left => (x[*first] - 15.0 - wide, x[*first] - 15.0),
                    Side::Right => (x[*last] + 15.0, x[*last] + 15.0 + wide),
                    Side::Over => {
                        let middle = (x[*first] + x[*last]) / 2.0;
                        let span = (x[*last] - x[*first] + 40.0).max(wide);
                        (middle - span / 2.0, middle + span / 2.0)
                    }
                };
                y += ROW;
                let own = Style { round: false, fill: Fill::Solid, ..plain };
                messages.push((blank(Shape::Rectangle, Point::new(left, y), Point::new(right, y + high), own), text.clone()));
                cover(&mut open, left, right);
                y += high;
            }
            Step::Open(title) => {
                let frame = title.as_ref().map(|title| {
                    y += ROW;
                    let frame = Frame { title: title.clone(), top: y, left: f64::INFINITY, right: f64::NEG_INFINITY, parts: Vec::new() };
                    y += measure(title).y + 10.0;
                    frame
                });
                open.push(frame);
            }
            Step::Divide(text) => {
                if let Some(Some(frame)) = open.last_mut() {
                    y += ROW + measure(text).y / 2.0;
                    frame.parts.push((y, text.clone()));
                    y += measure(text).y / 2.0;
                }
            }
            Step::Close => {
                let Some(Some(frame)) = open.pop() else { continue };
                y += ROW;
                // nothing in it: across the whole diagram
                let (mut left, mut right) = if frame.left > frame.right { (x[0], x[x.len() - 1]) } else { (frame.left, frame.right) };
                (left, right) = (left - PADDING, right + PADDING);
                right = right.max(left + measure(&frame.title).x + 30.0);
                for (at, text) in frame.parts {
                    messages.push((blank(Shape::Line, Point::new(left, at), Point::new(right, at), dashed), text));
                }
                messages.push((blank(Shape::Rectangle, Point::new(left, frame.top), Point::new(right, y), framed), frame.title));
                cover(&mut open, left, right);
            }
        }
    }
    let foot = y + PADDING + ROW;

    // the middle of it all goes to the origin
    let by = Vec2::new(x[x.len() - 1] / 2.0, (foot + tall) / 2.0);
    let mut out = Vec::new();
    for &at in &x {
        push(&mut out, blank(Shape::Line, Point::new(at, tall), Point::new(at, foot), dashed), String::new());
    }
    for (i, (name, actor)) in diagram.people.iter().enumerate() {
        let own = Style { round: *actor, ..plain };
        let half = boxes[i] / 2.0;
        for top in [0.0, foot] {
            push(&mut out, blank(Shape::Rectangle, Point::new(x[i] - half, top), Point::new(x[i] + half, top + tall), own), name.clone());
        }
    }
    for (e, text) in messages {
        push(&mut out, e, text);
    }
    for e in &mut out {
        e.map_points(|p| p - by);
    }
    Ok((out, diagram.lost))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_small_exchange_is_read() {
        let text = "participant A as Alice\nA->>B: Hi\nB-->>A: Hello";
        let (made, lost) = shapes(text.lines(), Style::default()).unwrap();
        // two lifelines, four boxes, two arrows
        assert_eq!((made.len(), lost), (8, false));
        assert_eq!((&*made[2].text, &*made[6].text, made[6].shape), ("Alice", "Hi", Shape::Arrow));
    }

    #[test]
    fn a_block_gets_a_frame() {
        let text = "alt yes\nA->>A: think\nelse no\nNote over A,B: wait\nend";
        let (made, lost) = shapes(text.lines(), Style::default()).unwrap();
        // two lifelines, four boxes, the arrow, the note, the divider, the frame
        assert_eq!((made.len(), lost), (10, false));
        assert_eq!(&*made[9].text, "alt: yes");
    }
}
