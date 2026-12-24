//! A Mermaid flowchart (`flowchart` / `graph`) read and laid out as ordinary shapes: boxes with
//! labels, and arrows attached to them. Other diagram types are not read yet.

use std::collections::HashMap;
use std::sync::Arc;

use vello_common::kurbo::{Point, Vec2};

mod look;

use crate::doc::{Bind, Dash, Element, Head, LineShape, Shape, Style};

const MOST_NODES: usize = 500;
const MOST_EDGES: usize = 1000;
const MOST_LABEL: usize = 500;
/// Space between neighbours of one rank, and between ranks.
const BESIDE: f64 = 50.0;
const BETWEEN: f64 = 90.0;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Box,
    Round,
    Circle,
    Diamond,
}

struct Node {
    text: String,
    kind: Kind,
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
    /// Ranks run left to right, not top to bottom.
    across: bool,
    /// Ranks run from the bottom or from the right.
    backwards: bool,
    /// Something in the text is not shown.
    lost: bool,
}

/// The shapes of a flowchart, with ids 1, 2, ... that their arrows use, around the origin.
/// Also whether something in the text was left out. `style`: that of new shapes.
pub fn shapes(text: &str, style: Style) -> Result<(Vec<Element>, bool), &'static str> {
    let chart = parse(text)?;
    Ok((build(&chart, style), chart.lost))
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
        return Err("only Mermaid flowcharts can be read");
    }
    match words.next() {
        Some("LR") => chart.across = true,
        Some("RL") => (chart.across, chart.backwards) = (true, true),
        Some("BT") => chart.backwards = true,
        _ => {}
    }
    for line in lines {
        let word = line.split_whitespace().next().unwrap_or("");
        if chart.looks.line(&line, &mut chart.lost) {
            continue;
        }
        if matches!(word, "subgraph" | "end" | "click" | "direction") {
            chart.lost = true;
            continue;
        }
        statement(&mut chart, &line)?;
    }
    if chart.nodes.is_empty() {
        return Err("there are no boxes in it");
    }
    Ok(chart)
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
                chart.nodes.push(Node { text: label(name), kind: Kind::Box });
                chart.names.insert(name.to_owned(), chart.nodes.len() - 1);
                chart.nodes.len() - 1
            }
        };
        if let Some((text, kind)) = shape {
            chart.nodes[index] = Node { text, kind };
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

/// The rank of each box: one past the furthest box that leads to it. Arrows that close a
/// circle are left out of the count.
fn ranks(chart: &Chart) -> Vec<usize> {
    let count = chart.nodes.len();
    let mut out: Vec<Vec<usize>> = vec![Vec::new(); count];
    for e in &chart.edges {
        out[e.from].push(e.to);
    }
    // depth first, without recursion: the order in which boxes are finished
    let mut state = vec![0_u8; count];
    let mut done = Vec::with_capacity(count);
    let mut forward = Vec::new();
    for start in 0..count {
        if state[start] != 0 {
            continue;
        }
        state[start] = 1;
        let mut stack = vec![(start, 0)];
        while let Some(&(at, next)) = stack.last() {
            let Some(&to) = out[at].get(next) else {
                state[at] = 2;
                done.push(at);
                stack.pop();
                continue;
            };
            let top = stack.len() - 1;
            stack[top].1 += 1;
            if state[to] != 1 {
                forward.push((at, to));
            }
            if state[to] == 0 {
                state[to] = 1;
                stack.push((to, 0));
            }
        }
    }
    let mut onward: Vec<Vec<usize>> = vec![Vec::new(); count];
    for (from, to) in forward {
        onward[from].push(to);
    }
    let mut rank = vec![0; count];
    for &at in done.iter().rev() {
        for &to in &onward[at] {
            rank[to] = rank[to].max(rank[at] + 1);
        }
    }
    rank
}

/// The boxes of each rank, ordered so that arrows cross less: each box moves towards the
/// mean place of its neighbours in the rank before.
fn rows(chart: &Chart, rank: &[usize]) -> Vec<Vec<usize>> {
    let mut rows: Vec<Vec<usize>> = vec![Vec::new(); rank.iter().max().map_or(0, |m| m + 1)];
    for (i, &r) in rank.iter().enumerate() {
        rows[r].push(i);
    }
    let mut place = vec![0.0; rank.len()];
    for row in &mut rows {
        let mut wanted: Vec<(f64, usize)> = row
            .iter()
            .enumerate()
            .map(|(k, &node)| {
                let near: Vec<f64> = chart.edges.iter().filter(|e| e.to == node && rank[e.from] < rank[node]).map(|e| place[e.from]).collect();
                let mean = if near.is_empty() { k as f64 } else { near.iter().sum::<f64>() / near.len() as f64 };
                (mean, node)
            })
            .collect();
        wanted.sort_by(|a, b| a.0.total_cmp(&b.0));
        *row = wanted.into_iter().map(|(_, node)| node).collect();
        let middle = (row.len() as f64 - 1.0) / 2.0;
        for (k, &node) in row.iter().enumerate() {
            place[node] = k as f64 - middle;
        }
    }
    rows
}

fn blank(shape: Shape, from: Point, to: Point, style: Style) -> Element {
    Element {
        id: 0,
        shape,
        from,
        to,
        mid: Vec::new(),
        angle: 0.0,
        style,
        seed: 0,
        text: String::new(),
        bind: [None; 2],
        pins: Vec::new(),
        picture: None,
        mirror: [false; 2],
        link: String::new(),
        groups: Vec::new(),
        locked: false,
        note: None,
        crop: None,
        frame: None,
        outline: None,
    }
}

/// How large a box has to be for its text.
fn size_of(node: &Node, style: Style) -> Vec2 {
    let text = crate::text::measure(&node.text, style.face, style.size);
    let (w, h) = (text.x + 40.0, text.y + 30.0);
    match node.kind {
        Kind::Box | Kind::Round => Vec2::new(w.max(100.0), h),
        Kind::Circle => {
            let d = (text.x / 0.75 + 30.0).max(h * 1.4);
            Vec2::new(d, d)
        }
        Kind::Diamond => Vec2::new((text.x / 0.55 + 30.0).max(120.0), h * 1.8),
    }
}

fn build(chart: &Chart, style: Style) -> Vec<Element> {
    let rank = ranks(chart);
    let rows = rows(chart, &rank);
    let sizes: Vec<Vec2> = chart.nodes.iter().map(|n| size_of(n, style)).collect();
    // along: the way the ranks run; beside: across it
    let along = |v: Vec2| if chart.across { v.x } else { v.y };
    let beside = |v: Vec2| if chart.across { v.y } else { v.x };
    let longest = chart.edges.iter().filter(|e| !e.text.is_empty()).map(|e| along(crate::text::measure(&e.text, style.face, style.size))).fold(0.0, f64::max);
    let gap = BETWEEN.max(longest + 50.0);
    // labels of arrows from one box lie side by side: the boxes stand wider apart for them
    let widest = chart.edges.iter().filter(|e| !e.text.is_empty()).map(|e| beside(crate::text::measure(&e.text, style.face, style.size))).fold(0.0, f64::max);
    let apart = if widest > 0.0 { BESIDE.max(widest + 70.0) } else { BESIDE };
    let mut centres = vec![Point::ZERO; chart.nodes.len()];
    let mut far = 0.0;
    for row in &rows {
        let deep = row.iter().map(|&i| along(sizes[i])).fold(0.0, f64::max);
        let wide = row.iter().map(|&i| beside(sizes[i])).sum::<f64>() + apart * row.len().saturating_sub(1) as f64;
        let mut at = -wide / 2.0;
        for &i in row {
            let side = at + beside(sizes[i]) / 2.0;
            let mut ahead = far + deep / 2.0;
            if chart.backwards {
                ahead = -ahead;
            }
            centres[i] = if chart.across { Point::new(ahead, side) } else { Point::new(side, ahead) };
            at += beside(sizes[i]) + apart;
        }
        far += deep + gap;
    }
    let mut out = Vec::new();
    let mut names = vec![""; chart.nodes.len()];
    chart.names.iter().for_each(|(name, &i)| names[i] = name.as_str());
    for (i, node) in chart.nodes.iter().enumerate() {
        let shape = match node.kind {
            Kind::Box | Kind::Round => Shape::Rectangle,
            Kind::Circle => Shape::Ellipse,
            Kind::Diamond => Shape::Diamond,
        };
        let half = sizes[i] / 2.0;
        let mut e = blank(shape, centres[i] - half, centres[i] + half, chart.looks.node(names[i]).on(Style { round: node.kind == Kind::Round, ..style }));
        e.id = i as u64 + 1;
        e.seed = e.id;
        e.text = node.text.clone();
        out.push(e);
    }
    for (number, edge) in chart.edges.iter().enumerate() {
        // an arrow from a box to itself would have no length
        if edge.from == edge.to {
            continue;
        }
        let (a, b) = (centres[edge.from], centres[edge.to]);
        let mut own = Style { tail: edge.tail, head: edge.head, line: LineShape::Straight, ..style };
        if edge.dotted {
            // as Mermaid draws it: short dashes; single dots are lost on a dark canvas
            own.dash = Dash::Dashed;
        }
        if edge.thick {
            own.width = (own.width * 2.0).min(1000.0);
        }
        let mut e = blank(Shape::Arrow, a, b, chart.looks.link(number).on(own));
        e.id = out.len() as u64 + 1;
        e.seed = e.id;
        e.text = edge.text.clone();
        // one arrow each way between two boxes: bend them apart
        if chart.edges.iter().any(|o| o.from == edge.to && o.to == edge.from) {
            let d = b - a;
            let length = d.hypot().max(1.0);
            e.mid.push(a + d / 2.0 + Vec2::new(-d.y, d.x) * (40.0 / length));
            e.style.line = LineShape::Curved;
        }
        e.bind = [edge.from, edge.to].map(|n| Some(Bind { id: n as u64 + 1, fx: 0.0, fy: 0.0, inside: false, fixed: false }));
        out.push(e);
    }
    out
}

impl crate::app::App {
    /// The flowchart written on the clipboard becomes shapes around `at`.
    pub(crate) fn paste_mermaid(&mut self, at: Point) {
        if self.busy() {
            return;
        }
        let text: Result<String, _> = clipboard_win::get_clipboard(clipboard_win::formats::Unicode);
        let made = text.map_err(|_| "the clipboard holds no text").and_then(|t| shapes(&t, self.style));
        match made {
            Ok((made, lost)) => {
                let mut made: Vec<Arc<Element>> = made.into_iter().map(Arc::new).collect();
                // the ends of the arrows go from the middles to the outlines
                crate::links::update(&mut made);
                self.place_copies(made.iter().map(|e| Element::clone(e)).collect(), Some(at));
                self.files.note = if lost { "Flowchart pasted; groups and some settings were left out" } else { "Flowchart pasted" }.into();
            }
            Err(why) => self.files.note = format!("Not pasted: {why}").into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_small_chart_is_read() {
        let (made, lost) = shapes("flowchart LR\n A[Start] -->|go| B{Ok?}\n B -- no --> A", Style::default()).unwrap();
        assert_eq!((made.len(), lost), (4, false));
        assert_eq!((&*made[1].text, made[1].shape), ("Ok?", Shape::Diamond));
    }
}
