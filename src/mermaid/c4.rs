//! A Mermaid C4 diagram read into the same chart as a flowchart: an element is a box holding its
//! kind, name, technology and description, a boundary or deployment node a subgraph, a relation
//! an arrow.

use super::class::Body;
use super::{close, label, open, Chart, Edge, Kind, Node, MOST_EDGES, MOST_NODES};
use crate::doc::Head;

/// Letters on one line of a description.
const WIDE: usize = 32;

/// The parts between the commas of `a, "b, c", $d="e"`; the named (`$`) ones are left out.
fn parts(text: &str) -> Vec<String> {
    let (mut out, mut part, mut quoted) = (Vec::new(), String::new(), false);
    for c in text.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                part.push(c);
            }
            ',' if !quoted => out.push(std::mem::take(&mut part)),
            _ => part.push(c),
        }
    }
    out.push(part);
    out.iter().map(|p| p.trim()).filter(|p| !p.starts_with('$')).map(label).collect()
}

/// `text` over lines of at most `WIDE` letters, long words whole.
fn wrapped(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for given in text.lines() {
        let mut line = String::new();
        for word in given.split_whitespace() {
            if !line.is_empty() && line.chars().count() + word.chars().count() >= WIDE {
                out.push(std::mem::take(&mut line));
            }
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(word);
        }
        out.push(line);
    }
    out.truncate(12);
    out
}

/// The box called `name`, made if there is none.
fn node(chart: &mut Chart, name: &str) -> Result<usize, &'static str> {
    if let Some(&i) = chart.names.get(name) {
        return Ok(i);
    }
    if chart.nodes.len() == MOST_NODES {
        return Err("there are too many boxes in it");
    }
    chart.nodes.push(Node { text: name.to_owned(), kind: Kind::Box, group: None });
    chart.names.insert(name.to_owned(), chart.nodes.len() - 1);
    Ok(chart.nodes.len() - 1)
}

/// `Person`, `SystemDb_Ext` and the like: makes the box. Returns whether `word` is one.
fn element(chart: &mut Chart, word: &str, args: &[String]) -> Result<bool, &'static str> {
    let (base, outside) = word.strip_suffix("_Ext").map_or((word, false), |b| (b, true));
    let (base, stored) = match base.strip_suffix("Db").map(|b| (b, true)).or_else(|| base.strip_suffix("Queue").map(|b| (b, false))) {
        Some((base, db)) => (base, Some(if db { " database" } else { " queue" })),
        None => (base, None),
    };
    if !matches!(base, "Person" | "System" | "Container" | "Component") {
        return Ok(false);
    }
    let [name, rest @ ..] = args else {
        chart.lost = true;
        return Ok(true);
    };
    // containers and components say what they are made with before the description
    let technical = matches!(base, "Container" | "Component");
    let mut body = Body { name: rest.first().cloned().unwrap_or_else(|| name.clone()), ..Body::default() };
    let kind = format!("{}{}{}", if outside { "External " } else { "" }, base, stored.unwrap_or(""));
    body.marks.push(format!("\u{ab}{kind}\u{bb}"));
    if let Some(made_with) = rest.get(1).filter(|t| technical && !t.is_empty()) {
        body.marks.push(format!("[{made_with}]"));
    }
    if let Some(about) = rest.get(if technical { 2 } else { 1 }).filter(|t| !t.is_empty()) {
        body.members = wrapped(about);
    }
    let i = node(chart, name)?;
    chart.nodes[i].text = body.text();
    chart.nodes[i].kind = if base == "Person" || stored.is_some() { Kind::Round } else { Kind::Box };
    chart.nodes[i].group = chart.nodes[i].group.or(chart.inside);
    Ok(true)
}

/// The lines after the first one. `numbered`: relations count up, as in `C4Dynamic`.
pub(super) fn parse<'a>(lines: impl Iterator<Item = &'a str>, numbered: bool) -> Result<Chart, &'static str> {
    let mut chart = Chart::default();
    for line in lines {
        if line == "{" {
            continue;
        }
        if line == "}" {
            close(&mut chart);
            continue;
        }
        let Some((word, rest)) = line.split_once('(') else {
            // `title`, or something unknown
            chart.lost = true;
            continue;
        };
        let word = word.trim();
        let Some((inner, after)) = rest.rsplit_once(')') else {
            chart.lost = true;
            continue;
        };
        let mut args = parts(inner);
        if word.ends_with("Boundary") || word.starts_with("Deployment_Node") || matches!(word, "Node" | "Node_L" | "Node_R") {
            let Some(name) = args.first() else {
                chart.lost = true;
                continue;
            };
            let before = chart.groups.len();
            open(&mut chart, name);
            if chart.groups.len() > before {
                chart.groups[before].title = args.get(1).unwrap_or(name).clone();
            }
            // without braces there is nothing to hold
            chart.lost |= !matches!(after.trim(), "" | "{");
            continue;
        }
        if word.starts_with("Rel") || word == "BiRel" {
            // `RelIndex` has its number first
            let number = (word == "RelIndex" && !args.is_empty()).then(|| args.remove(0));
            let [from, to, rest @ ..] = args.as_slice() else {
                chart.lost = true;
                continue;
            };
            let (mut from, mut to) = (node(&mut chart, from)?, node(&mut chart, to)?);
            // `Rel_Back` points at the one written first
            if word == "Rel_Back" {
                std::mem::swap(&mut from, &mut to);
            }
            let mut text = rest.first().cloned().unwrap_or_default();
            if let Some(made_with) = rest.get(1).filter(|t| !t.is_empty()) {
                text = format!("{text}\n[{made_with}]");
            }
            if let Some(number) = number.or_else(|| numbered.then(|| (chart.edges.len() + 1).to_string())) {
                text = format!("{number}. {text}");
            }
            if chart.edges.len() == MOST_EDGES {
                return Err("there are too many relations in it");
            }
            let tail = if word == "BiRel" { Head::Open } else { Head::None };
            chart.edges.push(Edge { from, to, text, tail, head: Head::Open, dotted: false, thick: false });
            continue;
        }
        if !element(&mut chart, word, &args)? {
            // the layout is our own; colours and offsets are not shown
            chart.lost |= word != "UpdateLayoutConfig";
        }
    }
    if chart.nodes.is_empty() {
        return Err("there are no elements in it");
    }
    Ok(chart)
}
