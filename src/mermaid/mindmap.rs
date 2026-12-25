//! A Mermaid `mindmap` read into the same chart as a flowchart: each indented line is a box, joined
//! by a plain line to the line it is indented under. The tree runs left to right.

use super::{label, Chart, Edge, Kind, Node, MOST_EDGES, MOST_NODES};
use crate::doc::Head;

/// The marks round a node's words. Longer ones first, so `((` is not taken for `(`.
const SHAPES: [(&str, &str, Kind); 6] = [
    ("((", "))", Kind::Circle),
    ("))", "((", Kind::Round),
    ("{{", "}}", Kind::Box),
    ("(", ")", Kind::Round),
    (")", "(", Kind::Round),
    ("[", "]", Kind::Box),
];

/// `id((words))`, `id[words]`, ... or bare words.
fn node(line: &str) -> (String, Kind) {
    let start = line.find(['(', '[', '{', ')']);
    if let Some((id, rest)) = start.map(|i| line.split_at(i)) {
        // words with a space before the mark are plain words that hold brackets
        if !id.contains(char::is_whitespace) {
            for (open, close, kind) in SHAPES {
                if let Some(words) = rest.strip_prefix(open).and_then(|r| r.strip_suffix(close)) {
                    let words = words.trim().trim_matches('"').trim_matches('`');
                    return (label(words), kind);
                }
            }
        }
    }
    (label(line), Kind::Round)
}

/// `text`: the whole diagram, with its indentation.
pub(super) fn parse(text: &str) -> Result<Chart, &'static str> {
    let mut chart = Chart { across: true, ..Chart::default() };
    // the boxes a following line may hang under: how far each is indented
    let mut above: Vec<(usize, usize)> = Vec::new();
    let lines = text.lines().skip_while(|l| l.trim() != "mindmap").skip(1);
    for line in lines {
        let words = line.trim();
        if words.is_empty() || words.starts_with("%%") || words.starts_with("```") {
            continue;
        }
        if words.starts_with("::") {
            chart.lost = true;
            continue;
        }
        let words = match words.split_once(":::") {
            Some((words, _)) => {
                chart.lost = true;
                words.trim_end()
            }
            None => words,
        };
        if chart.nodes.len() == MOST_NODES || chart.edges.len() == MOST_EDGES {
            return Err("there are too many nodes in it");
        }
        // a tab counts as four spaces
        let indent = line.chars().take_while(|c| c.is_whitespace()).map(|c| if c == '\t' { 4 } else { 1 }).sum();
        while above.last().is_some_and(|&(i, _)| i >= indent) {
            above.pop();
        }
        let (text, kind) = node(words);
        chart.nodes.push(Node { text, kind, group: None });
        let index = chart.nodes.len() - 1;
        if let Some(&(_, from)) = above.last() {
            chart.edges.push(Edge { from, to: index, text: String::new(), tail: Head::None, head: Head::None, dotted: false, thick: false });
        }
        above.push((indent, index));
    }
    if chart.nodes.is_empty() {
        return Err("there are no boxes in it");
    }
    Ok(chart)
}
