//! A Mermaid `gitGraph` as ordinary shapes: a row for each branch, the commits left to right in
//! the order written, joined to the ones they came from. One group.

use vello_common::kurbo::Point;

use super::{label, sheet::Sheet};
use crate::doc::{Dash, Fill, Shape, Style};

const MOST_COMMITS: usize = 300;
const MOST_BRANCHES: usize = 30;
const LANE: f64 = 80.0;
const LEAST_WIDE: f64 = 60.0;
const DOT: f64 = 11.0;
const LETTERS: f64 = 14.0;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Normal,
    Highlight,
    Reverse,
}

struct Commit {
    lane: usize,
    id: String,
    tag: String,
    kind: Kind,
    /// The commit before it, and the other one a merge brings in.
    parents: [Option<usize>; 2],
    picked: bool,
}

struct Branch {
    name: String,
    head: Option<usize>,
}

/// The words of a statement. A quoted text is one word; `id:` is one even with no space after.
fn words(line: &str) -> Vec<String> {
    let (mut out, mut word, mut quoted) = (Vec::new(), String::new(), false);
    for c in line.chars() {
        let ends = match c {
            '"' => {
                if quoted {
                    out.push(std::mem::take(&mut word));
                }
                quoted = !quoted;
                !quoted
            }
            ':' if !quoted => {
                word.push(c);
                true
            }
            c if c.is_whitespace() && !quoted => true,
            c => {
                word.push(c);
                false
            }
        };
        if ends && !word.is_empty() {
            out.push(std::mem::take(&mut word));
        }
    }
    if !word.is_empty() {
        out.push(word);
    }
    out
}

/// What follows `key` among the words.
fn value<'a>(words: &'a [String], key: &str) -> Option<&'a str> {
    let at = words.iter().position(|w| w == key)?;
    words.get(at + 1).map(String::as_str)
}

pub(super) fn shapes<'a>(first: &str, lines: impl Iterator<Item = &'a str>, style: Style) -> Result<(Sheet, bool), &'static str> {
    // only left to right is drawn
    let mut lost = first.contains("TB") || first.contains("BT");
    let mut branches = vec![Branch { name: "main".to_owned(), head: None }];
    let mut commits: Vec<Commit> = Vec::new();
    let mut lane = 0;
    for line in lines {
        let words = words(line);
        let Some(word) = words.first().map(String::as_str) else { continue };
        let name = words.get(1).map(String::as_str).unwrap_or("");
        let found = branches.iter().position(|b| b.name == name);
        let head = branches[lane].head;
        let mut made = Commit {
            lane,
            id: value(&words, "id:").map(label).unwrap_or_default(),
            tag: value(&words, "tag:").map(label).unwrap_or_default(),
            kind: match value(&words, "type:") {
                Some("HIGHLIGHT") => Kind::Highlight,
                Some("REVERSE") => Kind::Reverse,
                _ => Kind::Normal,
            },
            parents: [head, None],
            picked: false,
        };
        match word {
            "commit" => {}
            "branch" => {
                if name.is_empty() || found.is_some() {
                    lost = true;
                    continue;
                }
                if branches.len() == MOST_BRANCHES {
                    return Err("there are too many branches in it");
                }
                lost |= words.len() > 2;
                branches.push(Branch { name: name.to_owned(), head });
                lane = branches.len() - 1;
                continue;
            }
            "checkout" | "switch" => {
                match found {
                    Some(n) => lane = n,
                    None => lost = true,
                }
                continue;
            }
            "merge" => {
                let other = found.filter(|&n| n != lane).and_then(|n| branches[n].head);
                if other.is_none() {
                    lost = true;
                    continue;
                }
                made.parents[1] = other;
            }
            "cherry-pick" => {
                let from = commits.iter().find(|c| !made.id.is_empty() && c.id == made.id && c.lane != lane);
                if from.is_none() {
                    lost = true;
                    continue;
                }
                made.picked = true;
            }
            _ => {
                lost = true;
                continue;
            }
        }
        if commits.len() == MOST_COMMITS {
            return Err("there are too many commits in it");
        }
        branches[lane].head = Some(commits.len());
        commits.push(made);
    }
    if commits.is_empty() {
        return Err("there are no commits in it");
    }

    let mut sheet = Sheet::new(style);
    let plain = sheet.plain();
    let measure = |text: &str| crate::text::measure(text, plain.face, LETTERS).x;
    let step = commits.iter().flat_map(|c| [&c.id, &c.tag]).map(|t| measure(t) + 20.0).fold(LEAST_WIDE, f64::max);
    let names = branches.iter().map(|b| measure(&b.name) + 24.0).fold(80.0, f64::max);
    let at = |n: usize| Point::new(names + step / 2.0 + n as f64 * step, commits[n].lane as f64 * LANE);
    let end = names + commits.len() as f64 * step;
    for (n, branch) in branches.iter().enumerate() {
        let y = n as f64 * LANE;
        let own = Style { fill: Fill::Solid, fill_color: super::sheet::colour(n), ..plain };
        sheet.boxed(&branch.name, Point::new(0.0, y - 16.0), Point::new(names, y + 16.0), own);
        sheet.add(Shape::Line, Point::new(names, y), Point::new(end, y), Style { dash: Dash::Dotted, width: 1.0, ..plain });
    }
    // the joins first, so that the dots lie on them
    for (n, commit) in commits.iter().enumerate() {
        for (second, parent) in commit.parents.iter().enumerate() {
            let Some(parent) = *parent else { continue };
            let (from, to) = (at(parent), at(n));
            let turns = from.y != to.y;
            let line = sheet.add(Shape::Line, from, to, Style { width: 3.0, ..plain });
            if turns {
                // a branch leaves at once; a merge comes in at the end
                line.mid = vec![if second == 1 { Point::new(to.x, from.y) } else { Point::new(from.x, to.y) }];
            }
        }
    }
    for (n, commit) in commits.iter().enumerate() {
        let p = at(n);
        let around = |r: f64| (Point::new(p.x - r, p.y - r), Point::new(p.x + r, p.y + r));
        let dash = if commit.picked { Dash::Dashed } else { Dash::Solid };
        let own = Style { fill: Fill::Solid, fill_color: super::sheet::colour(commit.lane), dash, ..plain };
        let (a, b) = around(DOT);
        let shape = if commit.kind == Kind::Highlight { Shape::Rectangle } else { Shape::Ellipse };
        sheet.add(shape, a, b, own);
        if commit.parents[1].is_some() {
            let (a, b) = around(DOT / 2.0);
            sheet.add(Shape::Ellipse, a, b, own);
        }
        if commit.kind == Kind::Reverse {
            let (a, b) = around(DOT * 0.7);
            sheet.add(Shape::Line, a, b, plain);
            sheet.add(Shape::Line, Point::new(a.x, b.y), Point::new(b.x, a.y), plain);
        }
        if !commit.id.is_empty() {
            sheet.text(&commit.id, Point::new(p.x, p.y + DOT + 4.0), (0.5, 0.0), LETTERS);
        }
        if !commit.tag.is_empty() {
            let half = measure(&commit.tag) / 2.0 + 6.0;
            let own = Style { fill: Fill::Solid, fill_color: [255, 236, 153], size: LETTERS, ..plain };
            sheet.boxed(&commit.tag, Point::new(p.x - half, p.y - DOT - 28.0), Point::new(p.x + half, p.y - DOT - 4.0), own);
        }
    }
    Ok((sheet, lost))
}
