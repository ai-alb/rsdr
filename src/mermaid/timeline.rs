//! A Mermaid `timeline` as ordinary shapes: the periods left to right on a line, what happened in
//! each stacked under it, and a band over the periods of each section. All one group.

use vello_common::kurbo::Point;

use super::{label, sheet::Sheet};
use crate::doc::{Fill, Shape, Style};

const MOST_PERIODS: usize = 100;
const MOST_EVENTS: usize = 500;
const LETTERS: f64 = 16.0;
const LEAST_WIDE: f64 = 120.0;
const GAP: f64 = 16.0;

struct Period {
    name: String,
    events: Vec<String>,
    section: Option<usize>,
}

pub(super) fn shapes<'a>(lines: impl Iterator<Item = &'a str>, style: Style) -> Result<(Sheet, bool), &'static str> {
    let mut title = String::new();
    let mut sections: Vec<String> = Vec::new();
    let mut periods: Vec<Period> = Vec::new();
    let (mut events, mut lost) = (0, false);
    for line in lines {
        if let Some(rest) = line.strip_prefix("title ") {
            title = label(rest);
        } else if let Some(rest) = line.strip_prefix("section ") {
            if sections.len() == MOST_PERIODS {
                return Err("there are too many sections in it");
            }
            sections.push(label(rest));
        } else {
            // `2004 : Facebook : Google`, or `: more` for the period above
            let mut parts = line.split(':');
            let name = label(parts.next().unwrap_or(""));
            if !name.is_empty() {
                if periods.len() == MOST_PERIODS {
                    return Err("there are too many periods in it");
                }
                periods.push(Period { name, events: Vec::new(), section: sections.len().checked_sub(1) });
            }
            let Some(period) = periods.last_mut() else {
                lost = true;
                continue;
            };
            for event in parts.map(label).filter(|e| !e.is_empty()) {
                if events == MOST_EVENTS {
                    return Err("there are too many events in it");
                }
                events += 1;
                period.events.push(event);
            }
        }
    }
    if periods.is_empty() {
        return Err("there are no periods in it");
    }
    let mut sheet = Sheet::new(style);
    let plain = sheet.plain();
    let measure = |text: &str| crate::text::measure(text, plain.face, LETTERS);
    // each column as wide as its widest text; boxes of one row share their height
    let wide: Vec<f64> = periods.iter().map(|p| p.events.iter().chain([&p.name]).map(|t| measure(t).x + 32.0).fold(LEAST_WIDE, f64::max)).collect();
    let high = periods.iter().map(|p| measure(&p.name).y + 20.0).fold(0.0, f64::max);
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
        let mine: Vec<usize> = (0..periods.len()).filter(|&i| periods[i].section == Some(n)).collect();
        if let (Some(&first), Some(&last)) = (mine.first(), mine.last()) {
            sheet.boxed(section, Point::new(left[first], 0.0), Point::new(left[last] + wide[last], band), filled(n));
        }
    }
    let line = top + high + GAP;
    sheet.add(Shape::Line, Point::new(0.0, line), Point::new(end, line), plain);
    for (i, period) in periods.iter().enumerate() {
        // by section, or each period its own colour without any
        let own = filled(period.section.unwrap_or(if sections.is_empty() { i } else { sections.len() }));
        let (x0, x1) = (left[i], left[i] + wide[i]);
        sheet.boxed(&period.name, Point::new(x0, top), Point::new(x1, top + high), own);
        let mut y = line + GAP;
        for event in &period.events {
            let h = measure(event).y + 20.0;
            sheet.boxed(event, Point::new(x0, y), Point::new(x1, y + h), own);
            y += h + 8.0;
        }
    }
    Ok((sheet, lost))
}
