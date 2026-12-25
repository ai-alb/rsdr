//! A Mermaid `treeView` as ordinary shapes: a line of text for each name, set in under the one
//! holding it and joined to it. Indented by spaces or drawn with box characters. All one group.

use vello_common::kurbo::Point;

use super::{sheet::Sheet, MOST_NODES};
use crate::doc::{Fill, Shape, Style};

const LETTERS: f64 = 16.0;
const ROW: f64 = 28.0;
const STEP: f64 = 24.0;
/// What may stand before a name: space, and the lines of a drawn tree.
const BRANCHES: &str = " \t│┃├└┣┗─━";

struct Item {
    name: String,
    about: String,
    highlight: bool,
    depth: usize,
    under: Option<usize>,
}

pub(super) fn shapes(text: &str, style: Style) -> Result<(Sheet, bool), &'static str> {
    let mut items: Vec<Item> = Vec::new();
    // indent and place of the names the current one is under
    let mut open: Vec<(usize, usize)> = Vec::new();
    let mut lost = false;
    for line in text.lines().skip_while(|l| !l.trim().starts_with("treeView")).skip(1) {
        let words = line.trim_start_matches(|c| BRANCHES.contains(c));
        let indent = line[..line.len() - words.len()].chars().map(|c| if c == '\t' { 4 } else { 1 }).sum::<usize>();
        let words = words.trim_end();
        if words.is_empty() || words.starts_with("%%") || words.starts_with("```") {
            continue;
        }
        let (words, about) = words.split_once("##").map_or((words, ""), |(w, a)| (w, a.trim()));
        let (mut words, mut highlight) = (words.to_owned(), false);
        // icons are not drawn
        while let Some(start) = words.find("icon(") {
            let Some(length) = words[start..].find(')') else { break };
            lost |= &words[start + 5..start + length] != "none";
            words.replace_range(start..=start + length, "");
        }
        if let Some((name, class)) = words.split_once(":::") {
            highlight = class.trim() == "highlight";
            lost |= !highlight;
            words = name.to_owned();
        }
        let name = words.trim();
        let name = name.strip_prefix('"').and_then(|n| n.strip_suffix('"')).unwrap_or(name);
        if name.is_empty() {
            continue;
        }
        if items.len() == MOST_NODES {
            return Err("there are too many names in it");
        }
        while open.last().is_some_and(|&(i, _)| i >= indent) {
            open.pop();
        }
        items.push(Item { name: name.to_owned(), about: about.to_owned(), highlight, depth: open.len(), under: open.last().map(|o| o.1) });
        open.push((indent, items.len() - 1));
    }
    if items.is_empty() {
        return Err("there are no names in it");
    }
    let mut sheet = Sheet::new(style);
    let plain = sheet.plain();
    let measure = |text: &str| crate::text::measure(text, plain.face, LETTERS);
    let place = |n: usize, depth: usize| Point::new(depth as f64 * STEP, n as f64 * ROW);
    for (n, item) in items.iter().enumerate() {
        let at = place(n, item.depth);
        let size = measure(&item.name);
        if item.highlight {
            let own = Style { fill: Fill::Solid, fill_color: super::sheet::colour(3), ..plain };
            sheet.add(Shape::Rectangle, Point::new(at.x - 4.0, at.y - ROW / 2.0 + 2.0), Point::new(at.x + size.x + 4.0, at.y + ROW / 2.0 - 2.0), own);
        }
        sheet.text(&item.name, at, (0.0, 0.5), LETTERS);
        if !item.about.is_empty() {
            sheet.text(&item.about, Point::new(at.x + size.x + 16.0, at.y), (0.0, 0.5), 14.0);
        }
        // one stem down to the last name held, a twig to each
        let held: Vec<usize> = (n + 1..items.len()).filter(|&i| items[i].under == Some(n)).collect();
        if let Some(&last) = held.last() {
            let stem = at.x + 6.0;
            sheet.add(Shape::Line, Point::new(stem, at.y + ROW / 2.0 - 2.0), Point::new(stem, place(last, 0).y), plain);
            for &i in &held {
                let child = place(i, items[i].depth);
                sheet.add(Shape::Line, Point::new(stem, child.y), Point::new(child.x - 6.0, child.y), plain);
            }
        }
    }
    Ok((sheet, lost))
}
