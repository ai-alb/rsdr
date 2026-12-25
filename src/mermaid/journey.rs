//! A Mermaid `journey` as ordinary shapes: the tasks left to right with who does them, each with
//! its score hung below (higher is better), and a band over the tasks of each section. One group.

use vello_common::kurbo::Point;

use super::{label, sheet::Sheet};
use crate::doc::{Dash, Fill, Shape, Style};

const MOST_TASKS: usize = 100;
const LETTERS: f64 = 16.0;
const LEAST_WIDE: f64 = 120.0;
const GAP: f64 = 16.0;
/// Between one score and the next.
const STEP: f64 = 40.0;
const MARK: f64 = 32.0;

struct Task {
    words: String,
    score: u8,
    section: Option<usize>,
}

/// `Make tea: 5: Me, Cat`
fn task(line: &str) -> Option<(String, u8)> {
    let mut parts = line.splitn(3, ':');
    let name = label(parts.next()?);
    let score: u8 = parts.next()?.trim().parse().ok()?;
    if name.is_empty() || !(1..=5).contains(&score) {
        return None;
    }
    let who = label(parts.next().unwrap_or(""));
    Some((if who.is_empty() { name } else { format!("{name}\n({who})") }, score))
}

pub(super) fn shapes<'a>(lines: impl Iterator<Item = &'a str>, style: Style) -> Result<(Sheet, bool), &'static str> {
    let mut title = String::new();
    let mut sections: Vec<String> = Vec::new();
    let mut tasks: Vec<Task> = Vec::new();
    let mut lost = false;
    for line in lines {
        if let Some(rest) = line.strip_prefix("title ") {
            title = label(rest);
        } else if let Some(rest) = line.strip_prefix("section ") {
            if sections.len() == MOST_TASKS {
                return Err("there are too many sections in it");
            }
            sections.push(label(rest));
        } else if let Some((words, score)) = task(line) {
            if tasks.len() == MOST_TASKS {
                return Err("there are too many tasks in it");
            }
            tasks.push(Task { words, score, section: sections.len().checked_sub(1) });
        } else {
            lost = true;
        }
    }
    if tasks.is_empty() {
        return Err("there are no tasks in it");
    }
    let mut sheet = Sheet::new(style);
    let plain = sheet.plain();
    let measure = |text: &str| crate::text::measure(text, plain.face, LETTERS);
    // each column as wide as its words, and each section's name fits over its columns
    let mut wide: Vec<f64> = tasks.iter().map(|t| (measure(&t.words).x + 32.0).max(LEAST_WIDE)).collect();
    for (n, section) in sections.iter().enumerate() {
        let mine: Vec<usize> = (0..tasks.len()).filter(|&i| tasks[i].section == Some(n)).collect();
        if let Some(&last) = mine.last() {
            let have: f64 = mine.iter().map(|&i| wide[i] + GAP).sum::<f64>() - GAP;
            wide[last] += (measure(section).x + 32.0 - have).max(0.0);
        }
    }
    let high = tasks.iter().map(|t| measure(&t.words).y + 20.0).fold(0.0, f64::max);
    let left: Vec<f64> = wide.iter().scan(0.0, |x, w| {
        let at = *x;
        *x += w + GAP;
        Some(at)
    }).collect();
    let end = left.last().copied().unwrap_or(0.0) + wide.last().copied().unwrap_or(0.0);
    let band = sections.iter().map(|s| measure(s).y + 20.0).fold(0.0, f64::max);
    let top = if band > 0.0 { band + GAP } else { 0.0 };
    if !title.is_empty() {
        sheet.text(&title, Point::new(end / 2.0, -30.0), (0.5, 0.5), 20.0);
    }
    let filled = |n: usize| Style { fill: Fill::Solid, fill_color: super::sheet::colour(n), ..plain };
    for (n, section) in sections.iter().enumerate() {
        let mine: Vec<usize> = (0..tasks.len()).filter(|&i| tasks[i].section == Some(n)).collect();
        if let (Some(&first), Some(&last)) = (mine.first(), mine.last()) {
            sheet.boxed(section, Point::new(left[first], 0.0), Point::new(left[last] + wide[last], band), filled(n));
        }
    }
    // the middle of a score of 5
    let best = top + high + GAP + MARK / 2.0;
    for (i, t) in tasks.iter().enumerate() {
        let own = filled(t.section.unwrap_or(sections.len()));
        let (x0, x1) = (left[i], left[i] + wide[i]);
        sheet.boxed(&t.words, Point::new(x0, top), Point::new(x1, top + high), own);
        let x = (x0 + x1) / 2.0;
        let y = best + f64::from(5 - t.score) * STEP;
        sheet.add(Shape::Line, Point::new(x, top + high), Point::new(x, y - MARK / 2.0), Style { dash: Dash::Dashed, ..plain });
        sheet.add(Shape::Ellipse, Point::new(x - MARK / 2.0, y - MARK / 2.0), Point::new(x + MARK / 2.0, y + MARK / 2.0), own).text = t.score.to_string();
    }
    Ok((sheet, lost))
}
