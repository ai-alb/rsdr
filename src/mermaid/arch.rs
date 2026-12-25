//! A Mermaid `architecture` diagram as ordinary shapes. The sides an edge names say where its
//! services stand on a grid; a group is a rectangle round what it holds. All one group.

use std::collections::{HashMap, HashSet, VecDeque};

use vello_common::kurbo::{Point, Rect, Vec2};

use super::sheet::Sheet;
use super::{label, MOST_DEEP, MOST_EDGES, MOST_GROUPS, MOST_NODES};
use crate::doc::{Bind, Fill, Head, Shape, Style, VAlign};

const LETTERS: f64 = 16.0;
/// Between neighbours: room for the outlines of the groups round them.
const GAP: f64 = 110.0;
const PADDING: f64 = 24.0;
const DOT: f64 = 12.0;

struct Node {
    text: String,
    round: bool,
    junction: bool,
    group: Option<usize>,
}

struct Group {
    title: String,
    parent: Option<usize>,
}

/// One end of an edge: the service, the side it leaves by, whether at its group's outline.
#[derive(Clone, Copy)]
struct End {
    node: usize,
    side: (i32, i32),
    group: bool,
    head: bool,
}

/// `id(icon)[Title] in parent`: id, icon, title, parent.
fn declared(text: &str) -> (&str, &str, Option<String>, &str) {
    let text = text.trim();
    let end = text.find(|c: char| matches!(c, '(' | '[') || c.is_whitespace()).unwrap_or(text.len());
    let (id, mut rest) = text.split_at(end);
    let mut icon = "";
    if let Some((inside, after)) = rest.strip_prefix('(').and_then(|r| r.split_once(')')) {
        (icon, rest) = (inside.trim(), after);
    }
    let mut title = None;
    if let Some((inside, after)) = rest.strip_prefix('[').and_then(|r| r.rsplit_once(']')) {
        (title, rest) = (Some(label(inside)), after);
    }
    let parent = rest.trim().strip_prefix("in ").map_or("", str::trim);
    (id, icon, title, parent)
}

fn side(letter: &str) -> Option<(i32, i32)> {
    match letter.trim() {
        "L" => Some((-1, 0)),
        "R" => Some((1, 0)),
        "T" => Some((0, -1)),
        "B" => Some((0, 1)),
        _ => None,
    }
}

/// `id{group}`: the service, and whether the edge is at its group.
fn end(names: &HashMap<String, usize>, text: &str, letter: &str, head: bool) -> Option<End> {
    let text = text.trim();
    let (name, group) = text.strip_suffix("{group}").map_or((text, false), |n| (n.trim(), true));
    Some(End { node: *names.get(name)?, side: side(letter)?, group, head })
}

/// `a:R <--> L:b`
fn edge(names: &HashMap<String, usize>, line: &str) -> Option<(End, End)> {
    let (left, right) = line.split_once("--")?;
    let left = left.trim();
    let (left, tail) = left.strip_suffix('<').map_or((left, false), |l| (l, true));
    let right = right.trim();
    let (right, head) = right.strip_prefix('>').map_or((right, false), |r| (r, true));
    let (name, letter) = left.rsplit_once(':')?;
    let from = end(names, name, letter, tail)?;
    let (letter, name) = right.split_once(':')?;
    Some((from, end(names, name, letter, head)?))
}

/// The grid place of each service: a walk along the edges, each step the way their sides face.
fn places(count: usize, edges: &[(End, End)]) -> Vec<(i32, i32)> {
    let mut near: Vec<Vec<(usize, (i32, i32))>> = vec![Vec::new(); count];
    for (a, b) in edges {
        // opposite sides: straight on; sides at a corner: diagonally; the same side: that way
        let mut way = ((a.side.0 - b.side.0).signum(), (a.side.1 - b.side.1).signum());
        if way == (0, 0) {
            way = a.side;
        }
        near[a.node].push((b.node, way));
        near[b.node].push((a.node, (-way.0, -way.1)));
    }
    let mut at: Vec<Option<(i32, i32)>> = vec![None; count];
    let mut taken = HashSet::new();
    let mut right = 0;
    for start in 0..count {
        if at[start].is_some() {
            continue;
        }
        // what nothing joins to the others goes to the right of them
        at[start] = Some((right, 0));
        taken.insert((right, 0));
        let mut queue = VecDeque::from([start]);
        while let Some(from) = queue.pop_front() {
            let here = at[from].unwrap_or_default();
            for &(to, way) in &near[from] {
                if at[to].is_some() {
                    continue;
                }
                let mut spot = (here.0 + way.0, here.1 + way.1);
                while taken.contains(&spot) {
                    spot = (spot.0 + way.0, spot.1 + way.1);
                }
                at[to] = Some(spot);
                taken.insert(spot);
                queue.push_back(to);
            }
        }
        right = taken.iter().map(|p| p.0).max().unwrap_or(0) + 1;
    }
    at.into_iter().map(Option::unwrap_or_default).collect()
}

/// The lines after the first one.
pub(super) fn shapes<'a>(lines: impl Iterator<Item = &'a str>, style: Style) -> Result<(Sheet, bool), &'static str> {
    let (mut nodes, mut groups, mut edges) = (Vec::<Node>::new(), Vec::<Group>::new(), Vec::<(End, End)>::new());
    let (mut names, mut group_names) = (HashMap::<String, usize>::new(), HashMap::<String, usize>::new());
    let mut lost = false;
    for line in lines {
        let (word, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        match word {
            "group" => {
                let (id, _, title, parent) = declared(rest);
                if groups.len() == MOST_GROUPS {
                    return Err("there are too many groups in it");
                }
                let parent = group_names.get(parent).copied();
                group_names.insert(id.to_owned(), groups.len());
                groups.push(Group { title: title.unwrap_or_else(|| id.to_owned()), parent });
            }
            "service" | "junction" => {
                let (id, icon, title, parent) = declared(rest);
                if nodes.len() == MOST_NODES {
                    return Err("there are too many services in it");
                }
                let junction = word == "junction";
                let mut text = if junction { String::new() } else { title.unwrap_or_else(|| id.to_owned()) };
                // the icons are not drawn: their names stand above the titles
                if !icon.is_empty() {
                    text = format!("\u{ab}{}\u{bb}\n{text}", label(icon));
                }
                names.insert(id.to_owned(), nodes.len());
                nodes.push(Node { text, round: matches!(icon, "database" | "disk"), junction, group: group_names.get(parent).copied() });
            }
            // `title`, `align`
            _ => match edge(&names, line) {
                Some(_) if edges.len() == MOST_EDGES => return Err("there are too many edges in it"),
                Some(found) => edges.push(found),
                None => lost = true,
            },
        }
    }
    if nodes.is_empty() {
        return Err("there are no services in it");
    }

    let mut sheet = Sheet::new(style);
    let plain = sheet.plain();
    let measure = |text: &str| crate::text::measure(text, plain.face, LETTERS);
    let sizes: Vec<Vec2> = nodes.iter().map(|n| if n.junction { Vec2::new(DOT, DOT) } else { let t = measure(&n.text); Vec2::new((t.x + 32.0).max(100.0), (t.y + 24.0).max(56.0)) }).collect();
    let cell = sizes.iter().fold(Vec2::ZERO, |m, s| Vec2::new(m.x.max(s.x), m.y.max(s.y))) + Vec2::new(GAP, GAP);
    let boxes: Vec<Rect> = places(nodes.len(), &edges)
        .into_iter()
        .zip(&sizes)
        .map(|((x, y), size)| Rect::from_center_size(Point::new(f64::from(x) * cell.x, f64::from(y) * cell.y), (size.x, size.y)))
        .collect();

    // a group is written before those inside it: rectangles from the last
    let mut rounds: Vec<Option<Rect>> = vec![None; groups.len()];
    for g in (0..groups.len()).rev() {
        let own = nodes.iter().zip(&boxes).filter(|(n, _)| n.group == Some(g)).map(|(_, b)| *b);
        let inner = groups.iter().zip(&rounds).filter(|(c, _)| c.parent == Some(g)).filter_map(|(_, r)| *r);
        let held = own.chain(inner).reduce(|a, b| a.union(b));
        rounds[g] = held.map(|r| {
            let title = measure(&groups[g].title);
            let wide = r.width().max(title.x) + 2.0 * PADDING;
            Rect::new(r.center().x - wide / 2.0, r.y0 - PADDING - title.y, r.center().x + wide / 2.0, r.y1 + PADDING)
        });
    }
    // how deep a group lies, to stop at a sensible depth
    lost |= (0..groups.len()).any(|g| std::iter::successors(groups[g].parent, |&p| groups[p].parent).nth(MOST_DEEP).is_some());
    let mut frames = vec![0; groups.len()];
    for (g, round) in rounds.iter().enumerate() {
        let Some(r) = round else { continue };
        let own = Style { fill: Fill::None, valign: VAlign::Top, ..plain };
        let e = sheet.add(Shape::Rectangle, r.origin(), Point::new(r.x1, r.y1), own);
        e.text = groups[g].title.clone();
        frames[g] = e.id;
    }
    let mut ids = Vec::with_capacity(nodes.len());
    for (node, at) in nodes.iter().zip(&boxes) {
        let mut own = Style { round: node.round, ..plain };
        if node.junction {
            (own.fill, own.fill_color) = (Fill::Solid, own.stroke);
        }
        let shape = if node.junction { Shape::Ellipse } else { Shape::Rectangle };
        let e = sheet.add(shape, at.origin(), Point::new(at.x1, at.y1), own);
        e.text = node.text.clone();
        ids.push(e.id);
    }
    for (a, b) in &edges {
        if a.node == b.node {
            lost = true;
            continue;
        }
        // the middle of the side it names, of the service or of the group round it
        let spot = |end: &End| {
            let (id, rect) = match nodes[end.node].group.and_then(|g| rounds[g].map(|r| (frames[g], r))) {
                Some(found) if end.group => found,
                _ => (ids[end.node], boxes[end.node]),
            };
            let (fx, fy) = (f64::from(end.side.0), f64::from(end.side.1));
            let at = rect.center() + Vec2::new(fx * rect.width() / 2.0, fy * rect.height() / 2.0);
            (at, Bind { id, fx, fy, inside: true, fixed: true })
        };
        let ((from, tail), (to, head)) = (spot(a), spot(b));
        let kind = |end: &End| if end.head { Head::Open } else { Head::None };
        let own = Style { tail: kind(a), head: kind(b), ..plain };
        let shape = if a.head || b.head { Shape::Arrow } else { Shape::Line };
        sheet.add(shape, from, to, own).bind = [Some(tail), Some(head)];
    }
    Ok((sheet, lost))
}
