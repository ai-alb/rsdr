//! A Mermaid `classDiagram` read into the same chart as a flowchart: a class is a box holding
//! its name and members, a relation an arrow, a namespace a subgraph.

use super::{close, label, open, Chart, Edge, Kind, Node, MOST_EDGES, MOST_LABEL, MOST_NODES};
use crate::doc::Head;

/// What goes in one class box.
#[derive(Default)]
pub(super) struct Body {
    pub(super) name: String,
    pub(super) marks: Vec<String>,
    pub(super) members: Vec<String>,
}

impl Body {
    pub(super) fn text(&self) -> String {
        let mut lines: Vec<&str> = self.marks.iter().map(String::as_str).collect();
        lines.push(&self.name);
        if !self.members.is_empty() {
            lines.push("\u{2500}\u{2500}\u{2500}\u{2500}");
            lines.extend(self.members.iter().map(String::as_str));
        }
        lines.join("\n").chars().take(MOST_LABEL * 4).collect()
    }
}

/// Generic types are written `List~int~`.
fn generic(text: &str) -> String {
    let mut open = false;
    label(text).chars().map(|c| if c == '~' { open = !open; if open { '<' } else { '>' } } else { c }).collect()
}

/// The class written `Name`, `Name~T~`, `Name["shown"]` or `Name:::style`.
fn class(chart: &mut Chart, bodies: &mut Vec<Body>, word: &str) -> Result<usize, &'static str> {
    let (word, style) = word.trim().split_once(":::").map_or((word.trim(), None), |(n, s)| (n.trim(), Some(s.trim())));
    let (word, shown) = match word.strip_suffix(']').and_then(|w| w.split_once('[')) {
        Some((name, shown)) => (name.trim(), Some(label(shown))),
        None => (word, None),
    };
    let name = word.split('~').next().unwrap_or(word).trim_matches('`');
    if let Some(style) = style {
        chart.looks.give(name, style);
    }
    let index = match chart.names.get(name) {
        Some(&i) => i,
        None => {
            if chart.nodes.len() == MOST_NODES {
                return Err("there are too many classes in it");
            }
            chart.nodes.push(Node { text: String::new(), kind: Kind::Box, group: None });
            bodies.push(Body { name: generic(word.trim_matches('`')), ..Body::default() });
            chart.names.insert(name.to_owned(), chart.nodes.len() - 1);
            chart.nodes.len() - 1
        }
    };
    if let Some(shown) = shown {
        bodies[index].name = shown;
    }
    chart.nodes[index].group = chart.nodes[index].group.or(chart.inside);
    Ok(index)
}

fn add(body: &mut Body, line: &str) {
    if line.starts_with("<<") {
        body.marks.push(label(line));
    } else if body.members.len() < 100 {
        body.members.push(generic(line));
    }
}

/// `A "1" <|-- "many" B : text`; `false`: no relation in this line.
fn relation(chart: &mut Chart, bodies: &mut Vec<Body>, line: &str) -> Result<bool, &'static str> {
    let (line, text) = match line.split_once(" : ") {
        Some((l, t)) => (l, label(t)),
        None => (line, String::new()),
    };
    let Some((at, dotted)) = line.find("--").map(|i| (i, false)).or_else(|| line.find("..").map(|i| (i, true))) else { return Ok(false) };
    let (mut left, mut right) = (&line[..at], &line[at + 2..]);
    let mut tail = Head::None;
    for (mark, head) in [("<|", Head::HollowTriangle), ("*", Head::Diamond), ("o", Head::HollowDiamond), ("<", Head::Open)] {
        // an `o` that ends a name is not a mark
        if let Some(rest) = left.strip_suffix(mark).filter(|r| mark != "o" || r.ends_with([' ', '"'])) {
            (left, tail) = (rest, head);
            break;
        }
    }
    let mut head = Head::None;
    for (mark, found) in [("|>", Head::HollowTriangle), ("*", Head::Diamond), ("o", Head::HollowDiamond), (">", Head::Open)] {
        if let Some(rest) = right.strip_prefix(mark).filter(|r| mark != "o" || r.starts_with([' ', '"'])) {
            (right, head) = (rest, found);
            break;
        }
    }
    // how many of each, in quotes next to the line
    let (left, first) = left.trim().strip_suffix('"').and_then(|l| l.rsplit_once('"')).unwrap_or((left, ""));
    let (second, right) = right.trim().strip_prefix('"').and_then(|r| r.split_once('"')).unwrap_or(("", right));
    if left.trim().is_empty() || right.trim().is_empty() {
        chart.lost = true;
        return Ok(true);
    }
    let (from, to) = (class(chart, bodies, left)?, class(chart, bodies, right)?);
    if chart.edges.len() == MOST_EDGES {
        return Err("there are too many relations in it");
    }
    let text = [first, &text, second].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join("  ");
    chart.lost |= from == to;
    chart.edges.push(Edge { from, to, text, tail, head, dotted, thick: false });
    Ok(true)
}

/// The lines after the first one.
pub(super) fn parse<'a>(lines: impl Iterator<Item = &'a str>) -> Result<Chart, &'static str> {
    let mut chart = Chart::default();
    let mut bodies: Vec<Body> = Vec::new();
    // the class whose `{ ... }` is being read
    let mut inside = None;
    for line in lines {
        if let Some(i) = inside {
            match line.strip_suffix('}') {
                Some(last) => {
                    if !last.trim().is_empty() {
                        add(&mut bodies[i], last.trim());
                    }
                    inside = None;
                }
                None => add(&mut bodies[i], line),
            }
            continue;
        }
        let (word, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        let rest = rest.trim();
        match word {
            "style" | "classDef" => {
                chart.looks.line(line, &mut chart.lost);
            }
            "class" => match rest.split_once('{') {
                Some((name, after)) => {
                    let i = class(&mut chart, &mut bodies, name)?;
                    match after.trim().strip_suffix('}') {
                        Some(one) if !one.trim().is_empty() => add(&mut bodies[i], one.trim()),
                        Some(_) => {}
                        None => inside = Some(i),
                    }
                }
                None => {
                    class(&mut chart, &mut bodies, rest)?;
                }
            },
            "namespace" => {
                let name = rest.trim_end_matches('{').trim();
                open(&mut chart, name);
            }
            "}" => close(&mut chart),
            "direction" => match super::flow(rest) {
                Some(way) => (chart.across, chart.backwards) = way,
                None => chart.lost = true,
            },
            "note" | "click" | "link" | "callback" | "cssClass" => chart.lost = true,
            // `<<interface>> Name`
            _ if word.starts_with("<<") => {
                let i = class(&mut chart, &mut bodies, rest)?;
                bodies[i].marks.push(label(word));
            }
            _ => {
                if relation(&mut chart, &mut bodies, line)? {
                    continue;
                }
                match line.split_once(':').filter(|(_, t)| !t.starts_with(':')) {
                    Some((name, member)) => {
                        let i = class(&mut chart, &mut bodies, name)?;
                        add(&mut bodies[i], member.trim());
                    }
                    None => chart.lost = true,
                }
            }
        }
    }
    if chart.nodes.is_empty() {
        return Err("there are no classes in it");
    }
    for (node, body) in chart.nodes.iter_mut().zip(&bodies) {
        node.text = body.text();
    }
    Ok(chart)
}
