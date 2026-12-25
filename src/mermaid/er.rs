//! A Mermaid `erDiagram` read into the same chart as a flowchart: an entity is a box holding its
//! name and attributes, a relationship a line with crow's feet and bars.

use super::class::Body;
use super::{label, Chart, Edge, Kind, Node, MOST_EDGES, MOST_NODES};
use crate::doc::Head;

/// The entity written `NAME`, `name[Shown]`, `"a name"` or with `:::style` after it.
fn entity(chart: &mut Chart, bodies: &mut Vec<Body>, word: &str) -> Result<usize, &'static str> {
    let (word, style) = word.trim().split_once(":::").map_or((word.trim(), None), |(n, s)| (n.trim(), Some(s.trim())));
    let (name, shown) = match word.strip_suffix(']').and_then(|w| w.split_once('[')) {
        Some((name, shown)) => (name.trim(), Some(label(shown))),
        None => (word, None),
    };
    if let Some(style) = style {
        chart.looks.give(name, style);
    }
    let index = match chart.names.get(name) {
        Some(&i) => i,
        None => {
            if chart.nodes.len() == MOST_NODES {
                return Err("there are too many entities in it");
            }
            chart.nodes.push(Node { text: String::new(), kind: Kind::Box, group: None });
            bodies.push(Body { name: label(name), ..Body::default() });
            chart.names.insert(name.to_owned(), chart.nodes.len() - 1);
            chart.nodes.len() - 1
        }
    };
    if let Some(shown) = shown {
        bodies[index].name = shown;
    }
    Ok(index)
}

/// The mark at one end of the line: its head, and how many it stands for.
fn many(mark: &str) -> Option<(Head, &'static str)> {
    match mark {
        "||" => Some((Head::Bar, "1")),
        "|o" | "o|" => Some((Head::Bar, "0..1")),
        "}o" | "o{" => Some((Head::Crow, "0..*")),
        "}|" | "|{" => Some((Head::Crow, "1..*")),
        _ => None,
    }
}

/// `A ||--o{ B : text`; `false`: no relationship in this line.
fn relation(chart: &mut Chart, bodies: &mut Vec<Body>, line: &str) -> Result<bool, &'static str> {
    let (line, text) = match line.split_once(" : ") {
        Some((l, t)) => (l, label(t)),
        None => (line, String::new()),
    };
    let Some((at, dotted)) = line.find("--").map(|i| (i, false)).or_else(|| line.find("..").map(|i| (i, true))) else { return Ok(false) };
    let (left, right) = (&line[..at], &line[at + 2..]);
    // both marks are two ASCII letters; `get` refuses a cut inside another letter
    let split = left.len().checked_sub(2).and_then(|i| Some((left.get(..i)?, many(left.get(i..)?)?)));
    let (Some((a, (tail, first))), Some((head, second)), Some(b)) = (split, right.get(..2).and_then(many), right.get(2..)) else { return Ok(false) };
    if a.trim().is_empty() || b.trim().is_empty() {
        chart.lost = true;
        return Ok(true);
    }
    let (from, to) = (entity(chart, bodies, a)?, entity(chart, bodies, b)?);
    if chart.edges.len() == MOST_EDGES {
        return Err("there are too many relationships in it");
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
    // the entity whose `{ ... }` is being read
    let mut inside: Option<usize> = None;
    for line in lines {
        if let Some(i) = inside {
            if line == "}" {
                inside = None;
            } else if bodies[i].members.len() < 100 {
                bodies[i].members.push(label(line));
            }
            continue;
        }
        let (word, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        if chart.looks.line(line, &mut chart.lost) {
            continue;
        }
        if word == "direction" {
            match super::flow(rest.trim()) {
                Some(way) => (chart.across, chart.backwards) = way,
                None => chart.lost = true,
            }
            continue;
        }
        if relation(&mut chart, &mut bodies, line)? {
            continue;
        }
        match line.strip_suffix('{') {
            Some(name) => inside = Some(entity(&mut chart, &mut bodies, name)?),
            None if line.ends_with(']') || !line.contains(char::is_whitespace) => {
                entity(&mut chart, &mut bodies, line)?;
            }
            None => chart.lost = true,
        }
    }
    if chart.nodes.is_empty() {
        return Err("there are no entities in it");
    }
    for (node, body) in chart.nodes.iter_mut().zip(&bodies) {
        node.text = body.text();
    }
    Ok(chart)
}
