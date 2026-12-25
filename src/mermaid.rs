//! A Mermaid flowchart (`flowchart` / `graph`) read and laid out as ordinary shapes: boxes with
//! labels, and arrows attached to them. `sequenceDiagram`: `sequence`;
//! `stateDiagram`: `state`;
//! `classDiagram`: `class`;
//! `erDiagram`: `er`; `mindmap`: `mindmap`;
//! `pie`: `pie`; `timeline`: `timeline`; `journey`: `journey`;
//! `quadrantChart`: `quadrant`; `gantt`: `gantt`; `gitGraph`: `git`;
//! `kanban`: `kanban`; `xychart`: `xychart`;
//! `requirementDiagram`: `requirement`;
//! `packet`: `packet`; `sankey`: `sankey`; `block`: `block`;
//! `C4Context` and the other C4 ones: `c4`; `architecture`: `arch`;
//! `radar`: `radar`; `treemap`: `treemap`;
//! `ishikawa`: `ishikawa`; `treeView`: `treeview`;
//! `venn`: `venn`; `wardley`: `wardley`;
//! `eventmodeling`: `eventmodel`;
//! `cynefin-beta`: `cynefin`;
//! `usecase`: `usecase`. Other types are not read.

use std::collections::HashMap;
use std::sync::Arc;

use vello_common::kurbo::Point;

mod arch;
mod block;
mod c4;
mod class;
mod cynefin;
mod er;
mod eventmodel;
mod gantt;
mod git;
mod ishikawa;
mod journey;
mod kanban;
mod layout;
mod look;
mod mindmap;
mod packet;
mod pie;
mod quadrant;
mod radar;
mod requirement;
mod sankey;
mod sequence;
mod sheet;
mod state;
mod timeline;
mod treemap;
mod treeview;
mod usecase;
mod venn;
mod wardley;
mod xychart;

pub(crate) use layout::blank;

use crate::doc::{Element, Head, Style};

const MOST_NODES: usize = 500;
const MOST_EDGES: usize = 1000;
const MOST_LABEL: usize = 500;
const MOST_GROUPS: usize = 100;
/// Subgraphs inside one another.
const MOST_DEEP: usize = 8;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Box,
    Round,
    Circle,
    Diamond,
    /// A use case.
    Oval,
    /// Where a state diagram starts, where it ends, and a fork or join of it.
    Start,
    End,
    Bar,
}

struct Node {
    text: String,
    kind: Kind,
    /// The subgraph it is in.
    group: Option<usize>,
}

struct Group {
    id: String,
    title: String,
    parent: Option<usize>,
    /// Its own `direction`: across, backwards.
    flow: Option<(bool, bool)>,
}

struct Edge {
    from: usize,
    to: usize,
    text: String,
    tail: Head,
    head: Head,
    dotted: bool,
    thick: bool,
}

#[derive(Default)]
struct Chart {
    nodes: Vec<Node>,
    looks: look::Looks,
    names: HashMap<String, usize>,
    edges: Vec<Edge>,
    /// Each one before those inside it.
    groups: Vec<Group>,
    /// The subgraph being read, and how deep it is.
    inside: Option<usize>,
    deep: usize,
    /// Subgraphs past the limits, whose `end` is still to come.
    passed: usize,
    /// Ranks run left to right, not top to bottom.
    across: bool,
    /// Ranks run from the bottom or from the right.
    backwards: bool,
    /// Something in the text is not shown.
    lost: bool,
}

/// The shapes of a flowchart, state or sequence diagram, with ids 1, 2, ... that their arrows use, around the origin.
/// Also whether something in the text was left out. `style`: that of new shapes.
pub fn shapes(text: &str, style: Style) -> Result<(Vec<Element>, bool), &'static str> {
    let all = statements(text);
    let mut rest = all.iter().map(String::as_str).filter(|s| !s.starts_with("```"));
    let chart = match rest.next() {
        Some("sequenceDiagram") => return sequence::shapes(rest, style),
        Some("timeline") => return timeline::shapes(rest, style).map(|(sheet, lost)| (sheet.made, lost)),
        Some(first) if first == "gitGraph" || first.starts_with("gitGraph ") => return git::shapes(first, rest, style).map(|(sheet, lost)| (sheet.made, lost)),
        Some("kanban") => return kanban::shapes(text, style).map(|(sheet, lost)| (sheet.made, lost)),
        Some(first) if first.starts_with("xychart") => return xychart::shapes(first, rest, style),
        Some("packet" | "packet-beta") => return packet::shapes(rest, style).map(|(sheet, lost)| (sheet.made, lost)),
        Some("sankey" | "sankey-beta") => return sankey::shapes(rest, style).map(|(sheet, lost)| (sheet.made, lost)),
        Some("architecture" | "architecture-beta") => return arch::shapes(rest, style).map(|(sheet, lost)| (sheet.made, lost)),
        Some("radar" | "radar-beta") => return radar::shapes(rest, style),
        Some("treemap" | "treemap-beta") => return treemap::shapes(text, style).map(|(sheet, lost)| (sheet.made, lost)),
        Some("ishikawa" | "ishikawa-beta") => return ishikawa::shapes(text, style).map(|(sheet, lost)| (sheet.made, lost)),
        Some("treeView" | "treeView-beta") => return treeview::shapes(text, style).map(|(sheet, lost)| (sheet.made, lost)),
        Some("venn" | "venn-beta") => return venn::shapes(rest, style).map(|(sheet, lost)| (sheet.made, lost)),
        Some("wardley" | "wardley-beta") => return wardley::shapes(text, style).map(|(sheet, lost)| (sheet.made, lost)),
        Some("eventmodeling") => return eventmodel::shapes(text, style).map(|(sheet, lost)| (sheet.made, lost)),
        Some("cynefin" | "cynefin-beta") => return cynefin::shapes(text, style).map(|(sheet, lost)| (sheet.made, lost)),
        Some("block" | "block-beta") => return block::shapes(rest, style).map(|(sheet, lost)| (sheet.made, lost)),
        Some("gantt") => return gantt::shapes(rest, style).map(|(sheet, lost)| (sheet.made, lost)),
        Some("journey") => return journey::shapes(rest, style).map(|(sheet, lost)| (sheet.made, lost)),
        Some("quadrantChart") => return quadrant::shapes(rest, style).map(|(sheet, lost)| (sheet.made, lost)),
        Some(first) if first == "pie" || first.starts_with("pie ") => return pie::shapes(first, rest, style).map(|(sheet, lost)| (sheet.made, lost)),
        Some("stateDiagram" | "stateDiagram-v2") => state::parse(rest)?,
        Some("classDiagram" | "classDiagram-v2") => class::parse(rest)?,
        Some("erDiagram") => er::parse(rest)?,
        Some("usecase" | "usecase-beta") => usecase::parse(text)?,
        Some("requirementDiagram") => requirement::parse(rest)?,
        Some(first @ ("C4Context" | "C4Container" | "C4Component" | "C4Dynamic" | "C4Deployment")) => c4::parse(rest, first == "C4Dynamic")?,
        Some("mindmap") => mindmap::parse(text)?,
        _ => parse(text)?,
    };
    let (made, left_out) = layout::build(&chart, style);
    Ok((made, chart.lost || left_out))
}

/// The statements: lines, and pieces parted by `;` outside quotes and brackets.
fn statements(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in text.lines() {
        let (mut piece, mut quoted, mut depth) = (String::new(), false, 0_i32);
        for c in line.chars() {
            match c {
                '"' => quoted = !quoted,
                '[' | '(' | '{' if !quoted => depth += 1,
                ']' | ')' | '}' if !quoted => depth -= 1,
                ';' if !quoted && depth <= 0 => {
                    out.push(std::mem::take(&mut piece));
                    continue;
                }
                _ => {}
            }
            piece.push(c);
        }
        out.push(piece);
    }
    out.iter().map(|s| s.trim().to_owned()).filter(|s| !s.is_empty() && !s.starts_with("%%")).collect()
}

fn parse(text: &str) -> Result<Chart, &'static str> {
    let mut chart = Chart::default();
    // a fence from a Markdown file
    let mut lines = statements(text).into_iter().filter(|s| !s.starts_with("```"));
    let first = lines.next().ok_or("there is no text")?;
    let mut words = first.split_whitespace();
    if !matches!(words.next(), Some("flowchart" | "graph")) {
        return Err("only Mermaid flowcharts, state, class, entity, sequence, mind map, pie, timeline, journey, quadrant, Gantt, git, kanban, XY chart, requirement, packet, Sankey, block, C4, architecture, radar, treemap, Wardley, event modeling, Cynefin and use case diagrams can be read");
    }
    (chart.across, chart.backwards) = words.next().and_then(flow).unwrap_or_default();
    for line in lines {
        let word = line.split_whitespace().next().unwrap_or("");
        if chart.looks.line(&line, &mut chart.lost) {
            continue;
        }
        match word {
            "subgraph" => open(&mut chart, line[word.len()..].trim()),
            "end" => close(&mut chart),
            "direction" => match (chart.inside, line.split_whitespace().nth(1).and_then(flow)) {
                (Some(g), Some(way)) => chart.groups[g].flow = Some(way),
                _ => chart.lost = true,
            },
            "click" => chart.lost = true,
            _ => statement(&mut chart, &line)?,
        }
    }
    if chart.nodes.is_empty() {
        return Err("there are no boxes in it");
    }
    Ok(chart)
}

/// A direction word as across, backwards.
fn flow(word: &str) -> Option<(bool, bool)> {
    match word {
        "TB" | "TD" => Some((false, false)),
        "LR" => Some((true, false)),
        "RL" => Some((true, true)),
        "BT" => Some((false, true)),
        _ => None,
    }
}

/// `subgraph id [title]`, or `subgraph title`, which is then its id too.
fn open(chart: &mut Chart, rest: &str) {
    if chart.passed > 0 || chart.groups.len() == MOST_GROUPS || chart.deep == MOST_DEEP {
        chart.passed += 1;
        chart.lost = true;
        return;
    }
    let (id, title) = match rest.strip_suffix(']').and_then(|r| r.split_once('[')) {
        Some((id, title)) => (label(id), label(title)),
        None => (label(rest), label(rest)),
    };
    chart.groups.push(Group { id, title, parent: chart.inside, flow: None });
    chart.inside = Some(chart.groups.len() - 1);
    chart.deep += 1;
}

fn close(chart: &mut Chart) {
    if chart.passed > 0 {
        chart.passed -= 1;
    } else if let Some(g) = chart.inside {
        chart.inside = chart.groups[g].parent;
        chart.deep -= 1;
    } else {
        chart.lost = true;
    }
}

/// `A & B --> C -- text --> D`
fn statement(chart: &mut Chart, line: &str) -> Result<(), &'static str> {
    let mut rest = line;
    let mut before = nodes(chart, &mut rest)?;
    while !before.is_empty() {
        let Some(link) = link(&mut rest) else { break };
        let after = nodes(chart, &mut rest)?;
        if after.is_empty() {
            break;
        }
        for &from in &before {
            for &to in &after {
                if chart.edges.len() == MOST_EDGES {
                    return Err("there are too many arrows in it");
                }
                chart.edges.push(Edge { from, to, text: link.text.clone(), tail: link.tail, head: link.head, dotted: link.dotted, thick: link.thick });
            }
        }
        before = after;
    }
    chart.lost |= !rest.trim().is_empty();
    Ok(())
}

/// Boxes joined by `&`.
fn nodes(chart: &mut Chart, rest: &mut &str) -> Result<Vec<usize>, &'static str> {
    let mut found = Vec::new();
    loop {
        let s = rest.trim_start();
        let end = s.find(|c: char| !(c.is_alphanumeric() || c == '_')).unwrap_or(s.len());
        if end == 0 {
            return Ok(found);
        }
        let (name, mut s) = s.split_at(end);
        let shape = bracketed(&mut s);
        // a style class
        if let Some(after) = s.strip_prefix(":::") {
            s = after.trim_start_matches(|c: char| c.is_alphanumeric() || c == '_' || c == '-');
            chart.looks.give(name, &after[..after.len() - s.len()]);
        }
        let index = match chart.names.get(name) {
            Some(&i) => i,
            None => {
                if chart.nodes.len() == MOST_NODES {
                    return Err("there are too many boxes in it");
                }
                chart.nodes.push(Node { text: label(name), kind: Kind::Box, group: None });
                chart.names.insert(name.to_owned(), chart.nodes.len() - 1);
                chart.nodes.len() - 1
            }
        };
        let node = &mut chart.nodes[index];
        // a box belongs to the first subgraph that names it
        node.group = node.group.or(chart.inside);
        if let Some((text, kind)) = shape {
            (node.text, node.kind) = (text, kind);
        }
        found.push(index);
        match s.trim_start().strip_prefix('&') {
            Some(more) => *rest = more,
            None => {
                *rest = s;
                return Ok(found);
            }
        }
    }
}

/// The brackets after a name: their text, and the shape they stand for.
fn bracketed(s: &mut &str) -> Option<(String, Kind)> {
    // longest openings first
    const FORMS: [(&str, &str, Kind); 11] = [
        ("((", "))", Kind::Circle),
        ("([", "])", Kind::Round),
        ("[[", "]]", Kind::Box),
        ("[(", ")]", Kind::Round),
        ("{{", "}}", Kind::Box),
        ("[/", "/]", Kind::Box),
        ("[\\", "\\]", Kind::Box),
        ("[", "]", Kind::Box),
        ("(", ")", Kind::Round),
        ("{", "}", Kind::Diamond),
        (">", "]", Kind::Box),
    ];
    for (open, close, kind) in FORMS {
        let Some(inner) = s.strip_prefix(open) else { continue };
        // quoted text may hold the closing bracket
        let from = match inner.trim_start().strip_prefix('"') {
            Some(quoted) => inner.len() - quoted.len() + quoted.find('"')?,
            None => 0,
        };
        let end = from + inner[from..].find(close)?;
        let text = label(&inner[..end]);
        *s = &inner[end + close.len()..];
        return Some((text, kind));
    }
    None
}

fn label(text: &str) -> String {
    let text = text.trim();
    let text = text.strip_prefix('"').and_then(|t| t.strip_suffix('"')).unwrap_or(text);
    let text = text.replace("<br/>", "\n").replace("<br />", "\n").replace("<br>", "\n");
    text.chars().filter(|&c| c == '\n' || !c.is_control()).take(MOST_LABEL).collect()
}

struct Link {
    text: String,
    tail: Head,
    head: Head,
    dotted: bool,
    thick: bool,
}

/// The run of line characters at the start, and the head that ends it.
fn run(s: &str) -> (&str, Head, &str) {
    let end = s.find(|c: char| !matches!(c, '-' | '=' | '.')).unwrap_or(s.len());
    let (line, after) = s.split_at(end);
    let ends = |rest: &str| rest.is_empty() || rest.starts_with(|c: char| c.is_whitespace() || c == '|');
    if line.len() >= 2 {
        if let Some(rest) = after.strip_prefix('>') {
            return (line, Head::Open, rest);
        }
        if let Some(rest) = after.strip_prefix('o').filter(|r| ends(r)) {
            return (line, Head::HollowDot, rest);
        }
        if let Some(rest) = after.strip_prefix('x').filter(|r| ends(r)) {
            return (line, Head::Cross, rest);
        }
    }
    (line, Head::None, after)
}

fn link(rest: &mut &str) -> Option<Link> {
    let s = rest.trim_start();
    let (s, both) = match s.strip_prefix('<') {
        Some(after) => (after, true),
        None => (s, false),
    };
    let (line, mut head, mut after) = run(s);
    if line.len() < 2 {
        return None;
    }
    let mut dotted = line.contains('.');
    let thick = line.contains('=');
    let mut text = String::new();
    if head == Head::None && matches!(line, "--" | "==" | "-.") {
        // the text stands inside the line: `-- text -->`
        let close = if thick { "==" } else if dotted { ".-" } else { "--" };
        let at = after.find(close)?;
        text = label(&after[..at]);
        let (second, end, then) = run(&after[at..]);
        dotted |= second.contains('.');
        (head, after) = (end, then);
    }
    if let Some(inner) = after.trim_start().strip_prefix('|') {
        let end = inner.find('|')?;
        text = label(&inner[..end]);
        after = &inner[end + 1..];
    }
    *rest = after;
    Some(Link { text, tail: if both { head } else { Head::None }, head, dotted, thick })
}

impl crate::app::App {
    /// The diagram written on the clipboard becomes shapes around `at`.
    pub(crate) fn paste_mermaid(&mut self, at: Point) {
        if self.busy() {
            return;
        }
        let text: Result<String, _> = clipboard_win::get_clipboard(clipboard_win::formats::Unicode);
        let made = text.map_err(|_| "the clipboard holds no text").and_then(|t| {
            // reading runs on the window's thread and some kinds grow with the square of the length
            if t.len() > crate::format::MOST_TEXT {
                return Err("the text is too long");
            }
            shapes(&t, self.style)
        });
        match made {
            Ok((made, mut lost)) => {
                let count = made.len();
                // a shape that could not be read back (text too long, say) is not taken in
                let mut made: Vec<Arc<Element>> = made.into_iter().filter(crate::format::sound).map(Arc::new).collect();
                lost |= made.len() < count;
                // the ends of the arrows go from the middles to the outlines
                crate::links::update(&mut made);
                self.place_copies(made.iter().map(|e| Element::clone(e)).collect(), Some(at));
                self.files.note = if lost { "Diagram pasted; some of it was left out" } else { "Diagram pasted" }.into();
            }
            Err(why) => self.files.note = format!("Not pasted: {why}").into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::Shape;

    #[test]
    fn a_small_chart_is_read() {
        let (made, lost) = shapes("flowchart LR\n A[Start] -->|go| B{Ok?}\n B -- no --> A", Style::default()).unwrap();
        assert_eq!((made.len(), lost), (4, false));
        assert_eq!((&*made[1].text, made[1].shape), ("Ok?", Shape::Diamond));
    }

    #[test]
    fn a_state_diagram_is_read() {
        let text = "stateDiagram-v2\n [*] --> Idle\n Idle --> Busy : go\n state Busy {\n [*] --> Work\n }\n Busy --> [*]";
        let (made, lost) = shapes(text, Style::default()).unwrap();
        // Busy as a subgraph; start, Idle, inner start, Work, end; four arrows
        assert_eq!((made.len(), lost), (10, false));
    }

    #[test]
    fn a_subgraph_holds_its_boxes() {
        let (made, lost) = shapes("flowchart TD\n subgraph one [First]\n A --> B\n end\n C --> one", Style::default()).unwrap();
        // the subgraph, A, B, C and two arrows
        assert_eq!((made.len(), lost), (6, false));
        assert_eq!((&*made[0].text, made[1].groups.as_slice(), made[3].groups.is_empty()), ("First", [1].as_slice(), true));
    }
}
