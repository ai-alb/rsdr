//! Where the boxes of a chart go, and the shapes made of them. A subgraph is laid out on its
//! own and then stands as one block among its neighbours, so nothing outside overlaps it.

use vello_common::kurbo::{Point, Vec2};

use super::Chart;
use super::Kind;
use crate::doc::{Bind, Dash, Element, Fill, LineShape, Shape, Style, VAlign};

/// Space between neighbours of one rank, and between ranks.
const BESIDE: f64 = 50.0;
const BETWEEN: f64 = 90.0;
/// Space between the outline of a subgraph and what it holds.
const PADDING: f64 = 24.0;

/// The rank of each item: one past the furthest item that leads to it. Arrows that close a
/// circle are left out of the count.
fn ranks(count: usize, edges: &[(usize, usize)]) -> Vec<usize> {
    let mut out: Vec<Vec<usize>> = vec![Vec::new(); count];
    for &(from, to) in edges {
        out[from].push(to);
    }
    // depth first, without recursion: the order in which items are finished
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

/// The items of each rank, ordered so that arrows cross less: each item moves towards the
/// mean place of its neighbours in the rank before.
fn rows(edges: &[(usize, usize)], rank: &[usize]) -> Vec<Vec<usize>> {
    let mut rows: Vec<Vec<usize>> = vec![Vec::new(); rank.iter().max().map_or(0, |m| m + 1)];
    for (i, &r) in rank.iter().enumerate() {
        rows[r].push(i);
    }
    let mut place = vec![0.0; rank.len()];
    for row in &mut rows {
        let mut wanted: Vec<(f64, usize)> = row
            .iter()
            .enumerate()
            .map(|(k, &item)| {
                let near: Vec<f64> = edges.iter().filter(|&&(from, to)| to == item && rank[from] < rank[item]).map(|&(from, _)| place[from]).collect();
                let mean = if near.is_empty() { k as f64 } else { near.iter().sum::<f64>() / near.len() as f64 };
                (mean, item)
            })
            .collect();
        wanted.sort_by(|a, b| a.0.total_cmp(&b.0));
        *row = wanted.into_iter().map(|(_, item)| item).collect();
        let middle = (row.len() as f64 - 1.0) / 2.0;
        for (k, &item) in row.iter().enumerate() {
            place[item] = k as f64 - middle;
        }
    }
    rows
}

/// One level: the middle of each item from the middle of them all, and the room they take.
/// `labels`: the sizes of the texts on the arrows of this level.
fn level(sizes: &[Vec2], edges: &[(usize, usize)], labels: &[Vec2], (across, backwards): (bool, bool)) -> (Vec<Point>, Vec2) {
    let rank = ranks(sizes.len(), edges);
    // along: the way the ranks run; beside: across it
    let along = |v: Vec2| if across { v.x } else { v.y };
    let beside = |v: Vec2| if across { v.y } else { v.x };
    let longest = labels.iter().map(|&v| along(v)).fold(0.0, f64::max);
    let gap = BETWEEN.max(longest + 50.0);
    // labels of arrows from one box lie side by side: the boxes stand wider apart for them
    let widest = labels.iter().map(|&v| beside(v)).fold(0.0, f64::max);
    let apart = if widest > 0.0 { BESIDE.max(widest + 70.0) } else { BESIDE };
    let mut places = vec![(0.0, 0.0); sizes.len()];
    let (mut far, mut broadest) = (0.0, 0.0_f64);
    for row in &rows(edges, &rank) {
        let deep = row.iter().map(|&i| along(sizes[i])).fold(0.0, f64::max);
        let wide = row.iter().map(|&i| beside(sizes[i])).sum::<f64>() + apart * row.len().saturating_sub(1) as f64;
        let mut at = -wide / 2.0;
        for &i in row {
            places[i] = (far + deep / 2.0, at + beside(sizes[i]) / 2.0);
            at += beside(sizes[i]) + apart;
        }
        far += deep + gap;
        broadest = broadest.max(wide);
    }
    let long = (far - gap).max(0.0);
    let centres = places
        .into_iter()
        .map(|(ahead, side)| {
            let ahead = if backwards { long / 2.0 - ahead } else { ahead - long / 2.0 };
            if across { Point::new(ahead, side) } else { Point::new(side, ahead) }
        })
        .collect();
    let room = if across { Vec2::new(long, broadest) } else { Vec2::new(broadest, long) };
    (centres, room)
}

pub(crate) fn blank(shape: Shape, from: Point, to: Point, style: Style) -> Element {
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
        wrap: None,
        force: Vec::new(),
    }
}

/// How large a box has to be for its text.
fn size_of(text: &str, kind: Kind, style: Style, across: bool) -> Vec2 {
    // the marks of a state diagram hold no words
    match kind {
        Kind::Start | Kind::End => return Vec2::new(30.0, 30.0),
        // square to the way the ranks run
        Kind::Bar => return if across { Vec2::new(14.0, 90.0) } else { Vec2::new(90.0, 14.0) },
        _ => {}
    }
    let text = crate::text::measure(text, style.face, style.size);
    let (w, h) = (text.x + 40.0, text.y + 30.0);
    match kind {
        Kind::Box | Kind::Round => Vec2::new(w.max(100.0), h),
        Kind::Circle => {
            let d = (text.x / 0.75 + 30.0).max(h * 1.4);
            Vec2::new(d, d)
        }
        Kind::Oval => Vec2::new((text.x / 0.7 + 30.0).max(120.0), h * 1.3),
        Kind::Diamond => Vec2::new((text.x / 0.55 + 30.0).max(120.0), h * 1.8),
        Kind::Start | Kind::End | Kind::Bar => Vec2::ZERO,
    }
}

/// The shapes, and whether an arrow had to be left out.
///
/// Items are numbered: the boxes first, then the subgraphs.
pub(super) fn build(chart: &Chart, style: Style) -> (Vec<Element>, bool) {
    let boxes = chart.nodes.len();
    let count = boxes + chart.groups.len();
    let mut names = vec![""; boxes];
    chart.names.iter().for_each(|(name, &i)| names[i] = name.as_str());
    // a box named like a subgraph is that subgraph
    let stands_for: Vec<usize> = (0..boxes).map(|i| chart.groups.iter().position(|g| g.id == names[i]).map_or(i, |g| boxes + g)).collect();
    let drawn = |item: usize| item >= boxes || stands_for[item] == item;
    let parent = |item: usize| if item < boxes { chart.nodes[item].group } else { chart.groups[item - boxes].parent };
    // the item and every subgraph round it, innermost first
    let chain = |item: usize| std::iter::successors(Some(item), |&i| parent(i).map(|g| boxes + g)).collect::<Vec<_>>();

    // what each level holds, in the order first written; the last level is the whole chart
    let top = chart.groups.len();
    let mut held: Vec<Vec<usize>> = vec![Vec::new(); top + 1];
    let mut first = vec![usize::MAX; count];
    for i in (0..boxes).filter(|&i| drawn(i)) {
        for item in chain(i) {
            first[item] = first[item].min(i);
        }
    }
    for item in (0..count).filter(|&i| drawn(i)) {
        held[parent(item).unwrap_or(top)].push(item);
    }
    held.iter_mut().for_each(|h| h.sort_by_key(|&i| (first[i], i)));
    let mut spot = vec![0; count];
    for h in &held {
        for (k, &item) in h.iter().enumerate() {
            spot[item] = k;
        }
    }

    // each arrow counts in the level where its two ends part
    let mut lost = false;
    let mut joins: Vec<Vec<(usize, usize)>> = vec![Vec::new(); top + 1];
    let mut labels: Vec<Vec<Vec2>> = vec![Vec::new(); top + 1];
    let mut kept = Vec::new();
    for (number, edge) in chart.edges.iter().enumerate() {
        let (from, to) = (stands_for[edge.from], stands_for[edge.to]);
        // an arrow from a box to itself would have no length
        if from == to {
            continue;
        }
        let (a, b) = (chain(from), chain(to));
        // nor can one run from a subgraph to what it holds
        if a.contains(&to) || b.contains(&from) {
            lost = true;
            continue;
        }
        kept.push((number, edge, from, to));
        let shared = a.iter().copied().find(|i| *i >= boxes && b.contains(i));
        let at = shared.map_or(top, |i| i - boxes);
        let under = |line: &[usize]| line.iter().copied().take_while(|&i| Some(i) != shared).last();
        if let (Some(x), Some(y)) = (under(&a), under(&b)) {
            joins[at].push((spot[x], spot[y]));
            if !edge.text.is_empty() {
                labels[at].push(crate::text::measure(&edge.text, style.face, style.size));
            }
        }
    }

    // a subgraph is written before those inside it: sizes from the last, places from the first
    let mut sizes: Vec<Vec2> = (0..count).map(|i| if i < boxes { size_of(&chart.nodes[i].text, chart.nodes[i].kind, style, chart.across) } else { Vec2::ZERO }).collect();
    let titles: Vec<Vec2> = chart.groups.iter().map(|g| if g.title.is_empty() { Vec2::ZERO } else { crate::text::measure(&g.title, style.face, style.size) }).collect();
    let mut flows = vec![(chart.across, chart.backwards); top + 1];
    for (g, group) in chart.groups.iter().enumerate() {
        flows[g] = group.flow.unwrap_or_else(|| flows[group.parent.unwrap_or(top)]);
    }
    let mut within: Vec<Vec<Point>> = vec![Vec::new(); top + 1];
    for at in (0..top).rev().chain([top]) {
        let own: Vec<Vec2> = held[at].iter().map(|&i| sizes[i]).collect();
        let (centres, room) = level(&own, &joins[at], &labels[at], flows[at]);
        within[at] = centres;
        if at < top {
            let title = titles[at];
            sizes[boxes + at] = Vec2::new((room.x + 2.0 * PADDING).max(title.x + 40.0).max(100.0), room.y + title.y + 2.0 * PADDING);
        }
    }
    let mut centres = vec![Point::ZERO; count];
    for at in std::iter::once(top).chain(0..top) {
        // what a subgraph holds sits below its title
        let middle = if at < top { centres[boxes + at] + Vec2::new(0.0, titles[at].y / 2.0) } else { Point::ZERO };
        for (&item, &from_middle) in held[at].iter().zip(&within[at]) {
            centres[item] = middle + from_middle.to_vec2();
        }
    }

    // subgraphs first, so that they lie behind what they hold
    let groups_of = |item: usize| chain(item).into_iter().filter(|&i| i >= boxes).map(|i| (i - boxes) as u64 + 1).collect::<Vec<u64>>();
    let mut ids = vec![0; count];
    let mut out = Vec::new();
    for item in (boxes..count).chain((0..boxes).filter(|&i| drawn(i))) {
        let (shape, text, look) = if item < boxes {
            let node = &chart.nodes[item];
            let shape = match node.kind {
                Kind::Box | Kind::Round | Kind::Bar => Shape::Rectangle,
                Kind::Circle | Kind::Oval | Kind::Start | Kind::End => Shape::Ellipse,
                Kind::Diamond => Shape::Diamond,
            };
            let mut own = Style { round: node.kind == Kind::Round, ..style };
            match node.kind {
                Kind::Start | Kind::Bar => (own.fill, own.fill_color) = (Fill::Solid, own.stroke),
                // a ring, heavier than the outlines
                Kind::End => (own.fill, own.width) = (Fill::None, (own.width * 2.0).min(1000.0)),
                _ => {}
            }
            (shape, node.text.clone(), chart.looks.node(names[item]).on(own))
        } else {
            let group = &chart.groups[item - boxes];
            let own = Style { round: false, fill: Fill::None, valign: VAlign::Top, ..style };
            (Shape::Rectangle, group.title.clone(), chart.looks.node(&group.id).on(own))
        };
        let half = sizes[item] / 2.0;
        let mut e = blank(shape, centres[item] - half, centres[item] + half, look);
        e.id = out.len() as u64 + 1;
        e.seed = e.id;
        e.text = text;
        e.groups = groups_of(item);
        ids[item] = e.id;
        out.push(e);
    }
    for &(number, edge, from, to) in &kept {
        let (a, b) = (centres[from], centres[to]);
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
        if kept.iter().any(|&(_, _, f, t)| f == to && t == from) {
            let d = b - a;
            let length = d.hypot().max(1.0);
            e.mid.push(a + d / 2.0 + Vec2::new(-d.y, d.x) * (40.0 / length));
            e.style.line = LineShape::Curved;
        }
        // in the subgraphs that hold both ends
        let other = groups_of(to);
        e.groups = groups_of(from).into_iter().filter(|g| other.contains(g)).collect();
        e.bind = [from, to].map(|item| Some(Bind { id: ids[item], fx: 0.0, fy: 0.0, inside: false, fixed: false }));
        out.push(e);
    }
    (out, lost)
}
