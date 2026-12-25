//! A Mermaid `requirementDiagram` read into the same chart as a flowchart: a requirement or
//! element is a box holding its kind, name and fields, a relation a dashed arrow with its word.

use super::class::Body;
use super::{label, Chart, Edge, Kind, Node, MOST_EDGES, MOST_NODES};
use crate::doc::Head;

/// The first word of a box, and what is written above its name.
const KINDS: [(&str, &str); 7] = [
    ("requirement", "Requirement"),
    ("functionalRequirement", "Functional Requirement"),
    ("interfaceRequirement", "Interface Requirement"),
    ("performanceRequirement", "Performance Requirement"),
    ("physicalRequirement", "Physical Requirement"),
    ("designConstraint", "Design Constraint"),
    ("element", "Element"),
];

/// The box called `name`, made if there is none.
fn node(chart: &mut Chart, bodies: &mut Vec<Body>, name: &str) -> Result<usize, &'static str> {
    let (name, style) = name.trim().split_once(":::").map_or((name.trim(), None), |(n, s)| (n.trim(), Some(s.trim())));
    let name = label(name);
    if let Some(style) = style {
        chart.looks.give(&name, style);
    }
    if let Some(&i) = chart.names.get(&name) {
        return Ok(i);
    }
    if chart.nodes.len() == MOST_NODES {
        return Err("there are too many boxes in it");
    }
    chart.nodes.push(Node { text: String::new(), kind: Kind::Box, group: None });
    bodies.push(Body { name: name.clone(), ..Body::default() });
    chart.names.insert(name, chart.nodes.len() - 1);
    Ok(chart.nodes.len() - 1)
}

/// `a - satisfies -> b` or `b <- satisfies - a`: from, word, to.
fn relation(line: &str) -> Option<(&str, &str, &str)> {
    if let Some((left, to)) = line.split_once("->") {
        let (from, word) = left.rsplit_once(" - ")?;
        return Some((from, word.trim(), to));
    }
    let (to, right) = line.split_once("<-")?;
    let (word, from) = right.split_once(" - ")?;
    Some((from, word.trim(), to))
}

/// The lines after the first one.
pub(super) fn parse<'a>(lines: impl Iterator<Item = &'a str>) -> Result<Chart, &'static str> {
    let mut chart = Chart::default();
    let mut bodies: Vec<Body> = Vec::new();
    // the box whose `{ ... }` is being read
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
        if chart.looks.line(line, &mut chart.lost) {
            continue;
        }
        let (word, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        if word == "direction" {
            match super::flow(rest.trim()) {
                Some(way) => (chart.across, chart.backwards) = way,
                None => chart.lost = true,
            }
            continue;
        }
        if let Some((_, shown)) = KINDS.iter().find(|k| k.0 == word) {
            let Some(name) = rest.trim().strip_suffix('{') else {
                chart.lost = true;
                continue;
            };
            let i = node(&mut chart, &mut bodies, name)?;
            bodies[i].marks = vec![format!("\u{ab}{shown}\u{bb}")];
            inside = Some(i);
            continue;
        }
        match relation(line) {
            Some((from, text, to)) if !from.trim().is_empty() && !to.trim().is_empty() => {
                let (from, to) = (node(&mut chart, &mut bodies, from)?, node(&mut chart, &mut bodies, to)?);
                if chart.edges.len() == MOST_EDGES {
                    return Err("there are too many relations in it");
                }
                chart.lost |= from == to;
                chart.edges.push(Edge { from, to, text: label(text), tail: Head::None, head: Head::Open, dotted: true, thick: false });
            }
            _ => chart.lost = true,
        }
    }
    if chart.nodes.is_empty() {
        return Err("there are no requirements in it");
    }
    for (node, body) in chart.nodes.iter_mut().zip(&bodies) {
        node.text = body.text();
    }
    Ok(chart)
}
