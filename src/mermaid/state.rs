//! A Mermaid `stateDiagram` read into the same chart as a flowchart, which `layout` then draws:
//! states are round boxes, `[*]` a dot where it starts and a ring where it ends, a state with
//! states inside it a subgraph.

use super::{close, label, open, Chart, Edge, Kind, Node, MOST_EDGES, MOST_LABEL, MOST_NODES};
use crate::doc::Head;

/// The box called `name`, made if there is none yet.
fn node(chart: &mut Chart, name: &str, kind: Kind, text: &str) -> Result<usize, &'static str> {
    let index = match chart.names.get(name) {
        Some(&i) => i,
        None => {
            if chart.nodes.len() == MOST_NODES {
                return Err("there are too many states in it");
            }
            chart.nodes.push(Node { text: text.to_owned(), kind, group: None });
            chart.names.insert(name.to_owned(), chart.nodes.len() - 1);
            chart.nodes.len() - 1
        }
    };
    // a state belongs to the first composite state that names it
    chart.nodes[index].group = chart.nodes[index].group.or(chart.inside);
    Ok(index)
}

/// One end of a transition: `name`, `name:::class` or `[*]`, `from` which it starts or not.
fn end(chart: &mut Chart, word: &str, from: bool) -> Result<usize, &'static str> {
    let word = word.trim();
    if word == "[*]" {
        // each composite state has its own start and end
        let name = format!("[*]{from} {:?}", chart.inside);
        return node(chart, &name, if from { Kind::Start } else { Kind::End }, "");
    }
    let (name, class) = word.split_once(":::").map_or((word, None), |(n, c)| (n.trim(), Some(c.trim())));
    if let Some(class) = class {
        chart.looks.give(name, class);
    }
    node(chart, name, Kind::Round, &label(name))
}

/// `state "long name" as id`, `state id <<choice>>`, `state id {`.
fn declare(chart: &mut Chart, rest: &str) -> Result<(), &'static str> {
    let (rest, composite) = match rest.strip_suffix('{') {
        Some(r) => (r.trim(), true),
        None => (rest, false),
    };
    let (rest, kind) = [("choice", Kind::Diamond), ("fork", Kind::Bar), ("join", Kind::Bar)]
        .into_iter()
        .find_map(|(word, kind)| Some((rest.strip_suffix(&format!("<<{word}>>")).or_else(|| rest.strip_suffix(&format!("[[{word}]]")))?.trim(), Some(kind))))
        .unwrap_or((rest, None));
    let (title, id) = match rest.strip_prefix('"').and_then(|r| r.split_once('"')) {
        Some((title, after)) => (Some(label(title)), after.trim().strip_prefix("as ").map_or(title, str::trim)),
        None => (None, rest),
    };
    if id.is_empty() {
        chart.lost = true;
        return Ok(());
    }
    if composite {
        let title = title.unwrap_or_else(|| label(id));
        open(chart, &format!("{id}[{title}]"));
        return Ok(());
    }
    // a choice has no words in its diamond, a fork none on its bar
    let shown = if kind.is_some() { String::new() } else { title.clone().unwrap_or_else(|| label(id)) };
    let i = node(chart, id, kind.unwrap_or(Kind::Round), &shown)?;
    if let Some(kind) = kind {
        (chart.nodes[i].kind, chart.nodes[i].text) = (kind, shown);
    } else if title.is_some() {
        chart.nodes[i].text = shown;
    }
    Ok(())
}

/// The lines after the first one.
pub(super) fn parse<'a>(lines: impl Iterator<Item = &'a str>) -> Result<Chart, &'static str> {
    let mut chart = Chart::default();
    // inside a note written over several lines
    let mut noted = false;
    for line in lines {
        if noted {
            noted = line != "end note";
            continue;
        }
        let (word, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        let rest = rest.trim();
        if chart.looks.line(line, &mut chart.lost) {
            continue;
        }
        match word {
            // notes are not drawn
            "note" => {
                chart.lost = true;
                noted = !rest.contains(':');
            }
            "state" => declare(&mut chart, rest)?,
            "}" => close(&mut chart),
            "direction" => match super::flow(rest) {
                Some(way) => match chart.inside {
                    Some(g) => chart.groups[g].flow = Some(way),
                    None => (chart.across, chart.backwards) = way,
                },
                None => chart.lost = true,
            },
            // states side by side in one composite state
            "--" | "hide" | "scale" | "accTitle:" | "accDescr:" => chart.lost = true,
            _ => statement(&mut chart, line)?,
        }
    }
    if chart.nodes.is_empty() {
        return Err("there are no states in it");
    }
    Ok(chart)
}

/// `a --> b : text`, `a : description`, `a`.
fn statement(chart: &mut Chart, line: &str) -> Result<(), &'static str> {
    if let Some((from, after)) = line.split_once("-->") {
        // a `:` of its own, not one of `:::`
        let colon = after.char_indices().find(|&(i, c)| c == ':' && !after[i + 1..].starts_with(':') && !after[..i].ends_with(':'));
        let (to, text) = colon.map_or((after, ""), |(i, _)| (&after[..i], &after[i + 1..]));
        if from.trim().is_empty() || to.trim().is_empty() {
            chart.lost = true;
            return Ok(());
        }
        let (from, to) = (end(chart, from, true)?, end(chart, to, false)?);
        if chart.edges.len() == MOST_EDGES {
            return Err("there are too many arrows in it");
        }
        // an arrow from a state to itself is not drawn
        chart.lost |= from == to;
        chart.edges.push(Edge { from, to, text: label(text), tail: Head::None, head: Head::Open, dotted: false, thick: false });
        return Ok(());
    }
    if let Some((name, text)) = line.split_once(':').filter(|(_, t)| !t.starts_with(':')) {
        let name = name.trim();
        if name.is_empty() || name.contains(char::is_whitespace) {
            chart.lost = true;
            return Ok(());
        }
        let i = node(chart, name, Kind::Round, &label(name))?;
        let (node, text) = (&mut chart.nodes[i], label(text));
        // the first description takes the place of the name, the next ones go below
        if node.text == label(name) {
            node.text = text;
        } else if node.text.len() < MOST_LABEL * 4 {
            node.text.push('\n');
            node.text.push_str(&text);
        } else {
            chart.lost = true;
        }
        return Ok(());
    }
    if line.contains(char::is_whitespace) {
        chart.lost = true;
        return Ok(());
    }
    end(chart, line, true).map(|_| ())
}
