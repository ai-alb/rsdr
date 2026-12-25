//! A Mermaid `cynefin-beta` as ordinary shapes: the four domains as quarters, confusion in the
//! middle, items as small boxes, transitions as arrows between domains. All one group.
//! Syntax: https://mermaid.js.org/syntax/cynefin.html (v11.16.0+, read 2026-12-25).

use vello_common::kurbo::{Point, Vec2};

use super::label;
use super::sheet::{colour, Sheet};
use crate::doc::{Fill, Head, Shape, Style};

const MOST_ITEMS: usize = 40;
const MOST_MOVES: usize = 30;
const LETTERS: f64 = 15.0;
const ROW: f64 = 44.0;

/// The domains: keyword, name, how to act in it.
const DOMAINS: [(&str, &str, &str); 5] = [
    ("complex", "Complex", "Probe, sense, respond"),
    ("complicated", "Complicated", "Sense, analyse, respond"),
    ("chaotic", "Chaotic", "Act, sense, respond"),
    ("clear", "Clear", "Sense, categorise, respond"),
    ("confusion", "Confusion", ""),
];
const MIDDLE: usize = 4;

fn domain(word: &str) -> Option<usize> {
    DOMAINS.iter().position(|d| d.0 == word)
}

pub(super) fn shapes(text: &str, style: Style) -> Result<(Sheet, bool), &'static str> {
    let lines = text.lines().map(str::trim).skip_while(|l| !l.starts_with("cynefin")).skip(1).filter(|l| !l.is_empty() && !l.starts_with("%%") && !l.starts_with("```"));
    let mut title = String::new();
    let mut items: [Vec<String>; 5] = Default::default();
    let mut moves: Vec<(usize, usize, String)> = Vec::new();
    let mut open = None;
    let mut lost = false;
    for line in lines {
        if let Some(at) = domain(line) {
            open = Some(at);
        } else if let Some(rest) = line.strip_prefix("title ") {
            title = label(rest);
        } else if line.starts_with('"') {
            match open {
                Some(at) if items[at].len() < MOST_ITEMS => items[at].push(label(line)),
                _ => lost = true,
            }
        } else if let Some((from, to)) = line.split_once("-->") {
            let (to, words) = to.split_once(':').unwrap_or((to, ""));
            match (domain(from.trim()), domain(to.trim())) {
                (Some(a), Some(b)) if a != b && moves.len() < MOST_MOVES => moves.push((a, b, label(words))),
                _ => lost = true,
            }
        } else {
            lost = true;
        }
    }

    let width = |w: &str| crate::text::measure(w, style.face, LETTERS).x + 24.0;
    // half a quarter holds a column of items, the other half is for the arrows
    let column = items[..MIDDLE].iter().flatten().map(|w| width(w)).fold(190.0, f64::max);
    let wide = column * 2.0 + 30.0;
    let rows = items[..MIDDLE].iter().map(Vec::len).max().unwrap_or(0);
    let high = (90.0 + rows as f64 * ROW + 20.0).max(300.0);

    let mut sheet = Sheet::new(style);
    let plain = sheet.plain();
    // left or right, above or below the middle
    let side = |n: usize| Vec2::new(if n % 2 == 0 { -1.0 } else { 1.0 }, if n < 2 { -1.0 } else { 1.0 });
    for (n, (_, name, act)) in DOMAINS.iter().take(MIDDLE).enumerate() {
        let way = side(n);
        let corner = Point::new(way.x.min(0.0) * wide, way.y.min(0.0) * high);
        let pale = Style { fill: Fill::Solid, fill_color: colour(n), opacity: 40, ..plain };
        sheet.add(Shape::Rectangle, corner, corner + Vec2::new(wide, high), pale);
        let middle = way.x * (wide - column / 2.0 - 12.0);
        let top = corner.y + 14.0;
        sheet.text(name, Point::new(middle, top), (0.5, 0.0), 20.0);
        sheet.text(act, Point::new(middle, top + 30.0), (0.5, 0.0), LETTERS - 2.0);
        for (row, words) in items[n].iter().enumerate() {
            let from = Point::new(middle - column / 2.0, top + 62.0 + row as f64 * ROW);
            let white = Style { fill: Fill::Solid, fill_color: [255, 255, 255], size: LETTERS, ..plain };
            sheet.boxed(words, from, from + Vec2::new(column, ROW - 8.0), white);
        }
    }

    // the arrows run between points in the inner halves, one pair of ways side by side
    let spot = |n: usize| if n == MIDDLE { Point::ORIGIN } else { Point::new(side(n).x * column * 0.55, side(n).y * high * 0.55) };
    for (a, b, words) in &moves {
        let (from, to) = (spot(*a), spot(*b));
        let way = to - from;
        let way = way / way.hypot().max(1.0);
        let aside = Vec2::new(-way.y, way.x) * 16.0;
        // out of the oval in the middle
        let start = from + aside + way * if *a == MIDDLE { 90.0 } else { 0.0 };
        let end = to + aside - way * if *b == MIDDLE { 90.0 } else { 0.0 };
        sheet.add(Shape::Arrow, start, end, Style { head: Head::Triangle, ..plain }).text = words.clone();
    }

    // confusion, over the lines of the quarters
    let held = &items[MIDDLE];
    let inside = std::iter::once(DOMAINS[MIDDLE].1.to_owned()).chain(held.iter().take(3).cloned()).chain((held.len() > 3).then(|| format!("+{} more", held.len() - 3))).collect::<Vec<_>>().join("\n");
    lost |= held.len() > 3;
    let size = crate::text::measure(&inside, style.face, LETTERS);
    let half = Vec2::new((size.x * 0.75).max(80.0), (size.y * 0.75).max(50.0));
    let white = Style { fill: Fill::Solid, fill_color: [255, 255, 255], size: LETTERS, ..plain };
    sheet.add(Shape::Ellipse, Point::ORIGIN - half, Point::ORIGIN + half, white).text = inside;
    if !title.is_empty() {
        sheet.text(&title, Point::new(0.0, -high - 26.0), (0.5, 0.5), 22.0);
    }
    Ok((sheet, lost))
}
