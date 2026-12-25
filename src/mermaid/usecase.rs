//! A Mermaid `usecase` diagram read into the same chart as a flowchart: a use case is an oval
//! (`[..]`: a box), an actor a box marked as one, a system boundary a subgraph.
//! Syntax: https://mermaid.js.org/syntax/usecase.html (v12.0.0+, read 2026-12-25).

use super::{close, label, open, Chart, Edge, Kind, Node, MOST_EDGES, MOST_NODES};
use crate::doc::Head;

fn word_end(text: &str) -> usize {
    text.find(|c: char| !(c.is_alphanumeric() || c == '_')).unwrap_or(text.len())
}

/// The box called `name`, made as an oval if there is none.
fn node(chart: &mut Chart, name: &str) -> Result<usize, &'static str> {
    if let Some(&i) = chart.names.get(name) {
        return Ok(i);
    }
    if chart.nodes.len() == MOST_NODES {
        return Err("there are too many boxes in it");
    }
    chart.nodes.push(Node { text: name.to_owned(), kind: Kind::Oval, group: None });
    chart.names.insert(name.to_owned(), chart.nodes.len() - 1);
    Ok(chart.nodes.len() - 1)
}

/// The words of a label: plain, quoted, or quoted Markdown.
fn words(text: &str) -> String {
    label(label(text).trim_matches('`'))
}

/// What a declaration says after the name.
#[derive(Default)]
struct Said {
    /// The label and whether it is in square brackets.
    label: Option<(String, bool)>,
    stereotype: Option<String>,
    class: Option<String>,
}

/// `("label")@{ .. } <<stereotype>>:::class`, each part optional. `None`: something else.
fn said(mut rest: &str) -> Option<Said> {
    let mut said = Said::default();
    rest = rest.trim_start();
    let close = match rest.chars().next() {
        Some('(') => Some((')', false)),
        Some('[') => Some((']', true)),
        _ => None,
    };
    if let Some((close, square)) = close {
        let inner = &rest[1..];
        // a quoted label may hold the closing bracket
        let past = inner.strip_prefix('"').and_then(|q| q.find('"')).map_or(0, |at| at + 2);
        let end = past + inner[past..].find(close)?;
        said.label = Some((words(&inner[..end]), square));
        rest = inner[end + 1..].trim_start();
    }
    if let Some(data) = rest.strip_prefix("@{") {
        rest = data[data.find('}')? + 1..].trim_start();
    }
    if let Some(mark) = rest.strip_prefix("<<") {
        let end = mark.find(">>")?;
        said.stereotype = Some(label(&mark[..end]));
        rest = mark[end + 2..].trim_start();
    }
    if let Some(class) = rest.strip_prefix(":::") {
        said.class = Some(class.trim().to_owned());
        rest = "";
    }
    rest.is_empty().then_some(said)
}

fn declare(chart: &mut Chart, name: &str, said: Said, actor: bool) -> Result<(), &'static str> {
    let i = node(chart, name)?;
    let text = said.label.as_ref().map_or_else(|| name.to_owned(), |l| l.0.clone());
    let square = said.label.as_ref().is_some_and(|l| l.1);
    let mark = said.stereotype.or_else(|| actor.then(|| "actor".to_owned()));
    let node = &mut chart.nodes[i];
    node.text = match mark {
        Some(mark) => format!("\u{ab}{mark}\u{bb}\n{text}"),
        None => text,
    };
    node.kind = if actor || square { Kind::Box } else { Kind::Oval };
    node.group = node.group.or(chart.inside);
    if let Some(class) = said.class {
        for class in class.split(',') {
            chart.looks.give(name, class.trim());
        }
    }
    Ok(())
}

/// The ends and the line of `text`, which is what follows the first name. `None`: no line.
fn line(text: &str) -> Option<(Head, Head, bool, String, &str)> {
    let mut text = text.trim_start();
    // an id of the line itself: `name@-->`
    let id = word_end(text);
    if id > 0 && text[id..].starts_with('@') && !text[id..].starts_with("@{") {
        text = &text[id + 1..];
    }
    if let Some(rest) = text.strip_prefix("..>") {
        let rest = rest.trim_start().strip_prefix(':')?.trim_start();
        let (kind, rest) = rest.split_at(word_end(rest));
        return matches!(kind, "include" | "extend").then(|| (Head::None, Head::Open, true, format!("\u{ab}{kind}\u{bb}"), rest));
    }
    if let Some(rest) = text.strip_prefix("--|>") {
        return Some((Head::None, Head::HollowTriangle, false, String::new(), rest));
    }
    let (tail, rest) = if let Some(r) = text.strip_prefix("<--") {
        (Head::Open, r)
    } else if let Some(r) = text.strip_prefix("o--") {
        (Head::HollowDot, r)
    } else if let Some(r) = text.strip_prefix("x--") {
        (Head::Cross, r)
    } else {
        (Head::None, text.strip_prefix("--")?)
    };
    let rest = rest.trim_start_matches('-');
    let end = |r: &str| r.starts_with(char::is_whitespace);
    if let Some(r) = rest.strip_prefix('>') {
        return Some((tail, Head::Open, false, String::new(), r));
    }
    if let Some(r) = rest.strip_prefix('o').filter(|r| end(r)) {
        return Some((tail, Head::HollowDot, false, String::new(), r));
    }
    if let Some(r) = rest.strip_prefix('x').filter(|r| end(r)) {
        return Some((tail, Head::Cross, false, String::new(), r));
    }
    // `-- words -->`
    if let Some(at) = rest.find("--") {
        let said = words(&rest[..at]);
        let after = rest[at..].trim_start_matches('-');
        let (head, after) = match after.strip_prefix('>') {
            Some(r) => (Head::Open, r),
            None => (Head::None, after),
        };
        return Some((tail, head, false, said, after));
    }
    Some((tail, Head::None, false, String::new(), rest))
}

fn edge(chart: &mut Chart, edge: Edge) -> Result<(), &'static str> {
    if chart.edges.len() == MOST_EDGES {
        return Err("there are too many relations in it");
    }
    chart.edges.push(edge);
    Ok(())
}

/// The text after the header. Markdown strings can run over several lines.
pub(super) fn parse(text: &str) -> Result<Chart, &'static str> {
    let mut chart = Chart { across: true, ..Chart::default() };
    let mut statements: Vec<String> = Vec::new();
    let mut open_quote = false;
    for given in text.lines().skip_while(|l| !l.trim().starts_with("usecase")).skip(1) {
        match statements.last_mut() {
            Some(last) if open_quote => {
                last.push('\n');
                last.push_str(given.trim());
            }
            _ => statements.push(given.trim().to_owned()),
        }
        open_quote ^= given.matches('"').count() % 2 == 1;
    }
    let mut statements = statements.iter().map(String::as_str).filter(|s| !s.is_empty() && !s.starts_with("%%") && !s.starts_with("```"));
    let mut notes = 0;
    while let Some(statement) = statements.next() {
        let (word, rest) = statement.split_once(char::is_whitespace).unwrap_or((statement, ""));
        let rest = rest.trim();
        match word {
            "direction" => match super::flow(rest) {
                Some(way) => (chart.across, chart.backwards) = way,
                None => chart.lost = true,
            },
            "end" => close(&mut chart),
            "style" | "classDef" | "class" => {
                chart.looks.line(statement, &mut chart.lost);
            }
            // words for those who cannot see the diagram
            "accTitle:" | "accTitle" | "accDescr:" => {}
            "accDescr" => {
                if rest.starts_with('{') && !rest.ends_with('}') {
                    let _ = statements.by_ref().find(|s| s.ends_with('}'));
                }
            }
            "actor" => {
                let (name, rest) = rest.split_at(word_end(rest));
                match said(rest) {
                    Some(said) if !name.is_empty() => declare(&mut chart, name, said, true)?,
                    _ => chart.lost = true,
                }
            }
            // `systemBoundary id["title"]` or `systemBoundary "title"`
            "systemBoundary" => {
                let (name, title) = if rest.starts_with('"') {
                    let title = label(rest[1..].split('"').next().unwrap_or_default().trim_matches('`'));
                    (title.replace(|c: char| !c.is_alphanumeric(), "_"), title)
                } else {
                    let (name, after) = rest.split_at(word_end(rest));
                    let title = said(after).and_then(|s| s.label).map_or_else(|| name.to_owned(), |l| l.0);
                    (name.to_owned(), title)
                };
                let before = chart.groups.len();
                open(&mut chart, &name);
                if chart.groups.len() > before {
                    chart.groups[before].title = title;
                }
            }
            // `note for X "words"`: a box joined by a dotted line
            "note" => {
                let target = rest.strip_prefix("for ").map(|r| r.trim_start().split_at(word_end(r.trim_start())));
                match target {
                    Some((name, said)) if !name.is_empty() => {
                        let to = node(&mut chart, name)?;
                        notes += 1;
                        let note = node(&mut chart, &format!("note {notes}"))?;
                        chart.nodes[note].text = words(said);
                        chart.nodes[note].kind = Kind::Box;
                        edge(&mut chart, Edge { from: note, to, text: String::new(), tail: Head::None, head: Head::None, dotted: true, thick: false })?;
                    }
                    _ => chart.lost = true,
                }
            }
            // a table of JSON is not shown
            "json" => {
                chart.lost = true;
                let depth = |s: &str| s.matches('{').count() as i64 - s.matches('}').count() as i64;
                let mut open = depth(statement);
                while open > 0 {
                    let Some(next) = statements.next() else { break };
                    open += depth(next);
                }
            }
            _ if statement.starts_with('"') => {
                let said = words(statement);
                let name = said.replace(|c: char| !c.is_alphanumeric(), "_");
                declare(&mut chart, &name, Said { label: Some((said, false)), ..Said::default() }, false)?;
            }
            _ => {
                let (name, after) = statement.split_at(word_end(statement));
                if name.is_empty() {
                    chart.lost = true;
                } else if let Some((tail, head, dotted, text, to)) = line(after) {
                    let to = to.trim_start();
                    let to = &to[..word_end(to)];
                    if to.is_empty() {
                        chart.lost = true;
                        continue;
                    }
                    let (from, to) = (node(&mut chart, name)?, node(&mut chart, to)?);
                    edge(&mut chart, Edge { from, to, text, tail, head, dotted, thick: false })?;
                } else if after.trim_start().starts_with("@{") {
                    // settings of a line or a boundary, which only change how it moves or looks
                } else {
                    match said(after) {
                        // an actor may have been declared already
                        Some(said) if said.label.is_some() || said.stereotype.is_some() || !chart.names.contains_key(name) => declare(&mut chart, name, said, false)?,
                        Some(_) => {
                            let i = node(&mut chart, name)?;
                            chart.nodes[i].group = chart.nodes[i].group.or(chart.inside);
                        }
                        None => chart.lost = true,
                    }
                }
            }
        }
    }
    if chart.nodes.is_empty() {
        return Err("there are no actors or use cases in it");
    }
    Ok(chart)
}
