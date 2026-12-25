//! A Mermaid `gantt` as ordinary shapes: a row for each task with its name on the left and a bar
//! under a line of dates, sections as bands. One group. Dates are `YYYY-MM-DD` only.

use std::collections::HashMap;

use vello_common::kurbo::Point;

use super::{label, sheet::Sheet};
use crate::doc::{Dash, Fill, Shape, Style};
use crate::shapes::Rgb;

const MOST_TASKS: usize = 200;
/// Days: the longest task, and the longest chart.
const MOST_DAYS: f64 = 36_600.0;
const ROW: f64 = 36.0;
const BAR: f64 = 24.0;
const WIDE: f64 = 900.0;
const DONE: Rgb = [206, 212, 218];
const ACTIVE: Rgb = [165, 216, 255];
const PLAIN: Rgb = [208, 191, 255];
const CRITICAL: Rgb = [255, 168, 168];

struct Task {
    name: String,
    section: Option<usize>,
    id: String,
    /// A date, `after ids`, or nothing: when the task above ends.
    start: String,
    /// A date or a length.
    end: String,
    fill: Rgb,
    milestone: bool,
}

/// Days from 1970-01-01.
fn date(text: &str) -> Option<f64> {
    let mut parts = text.trim().split('-');
    let y: i64 = parts.next()?.parse().ok()?;
    let m: i64 = parts.next()?.parse().ok()?;
    let d: i64 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || !(1..=9999).contains(&y) || !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    let y = if m <= 2 { y - 1 } else { y };
    let (era, year) = (y.div_euclid(400), y.rem_euclid(400));
    let day = (153 * ((m + 9) % 12) + 2) / 5 + d - 1;
    let days = era * 146_097 + year * 365 + year / 4 - year / 100 + day - 719_468;
    Some(days as f64)
}

/// Year, month and day of a count of days from 1970-01-01.
fn civil(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let (era, of_era) = (z.div_euclid(146_097), z.rem_euclid(146_097));
    let year = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let day = of_era - (365 * year + year / 4 - year / 100);
    let shifted = (5 * day + 2) / 153;
    let m = if shifted < 10 { shifted + 3 } else { shifted - 9 };
    (era * 400 + year + i64::from(m <= 2), m, day - (153 * shifted + 2) / 5 + 1)
}

fn weekend(day: f64) -> bool {
    // 1970-01-01 was a Thursday; Monday = 0
    (day.floor() as i64 + 3).rem_euclid(7) >= 5
}

/// Where a task of `length` (`3d`, `2w`, `12h`) from `start` ends, in days.
fn after(start: f64, length: &str, skip: bool) -> Option<f64> {
    let unit = length.chars().last()?;
    let number: f64 = length[..length.len() - unit.len_utf8()].trim().parse().ok()?;
    let days = match unit {
        'd' => number,
        'w' => number * 7.0,
        'h' => number / 24.0,
        _ => return None,
    };
    if !(0.0..=MOST_DAYS).contains(&days) {
        return None;
    }
    if !skip {
        return Some(start + days);
    }
    let (mut at, mut left) = (start, days);
    while left > 0.0 {
        if !weekend(at) {
            let step = left.min(1.0);
            left -= step;
            at += step;
        } else {
            at += 1.0;
        }
    }
    Some(at)
}

/// `Name :crit, done, id, start, end`
fn task(line: &str, section: Option<usize>) -> Option<Task> {
    let (name, rest) = line.split_once(':')?;
    let mut fill = PLAIN;
    let (mut critical, mut milestone, mut parts) = (false, false, Vec::new());
    for part in rest.split(',').map(str::trim).filter(|p| !p.is_empty()) {
        match part {
            "done" => fill = DONE,
            "active" => fill = ACTIVE,
            "crit" => critical = true,
            "milestone" => milestone = true,
            _ => parts.push(part.to_owned()),
        }
    }
    let (id, start, end) = match parts.as_slice() {
        [end] => (String::new(), String::new(), end.clone()),
        [start, end] => (String::new(), start.clone(), end.clone()),
        [id, start, end] => (id.clone(), start.clone(), end.clone()),
        _ => return None,
    };
    let fill = if critical { CRITICAL } else { fill };
    Some(Task { name: label(name), section, id, start, end, fill, milestone })
}

/// When each task runs, or `None` for one that cannot be told. A task may name a later one.
fn times(tasks: &[Task], skip: bool) -> Vec<Option<(f64, f64)>> {
    let names: HashMap<&str, usize> = tasks.iter().enumerate().filter(|(_, t)| !t.id.is_empty()).map(|(i, t)| (t.id.as_str(), i)).collect();
    let mut out: Vec<Option<(f64, f64)>> = vec![None; tasks.len()];
    let mut more = true;
    while more {
        more = false;
        for (i, t) in tasks.iter().enumerate() {
            if out[i].is_some() {
                continue;
            }
            let start = if t.start.is_empty() {
                i.checked_sub(1).and_then(|p| out[p]).map(|(_, end)| end)
            } else if let Some(ids) = t.start.strip_prefix("after ") {
                ids.split_whitespace().map(|id| names.get(id).and_then(|&n| out[n]).map(|(_, end)| end)).try_fold(f64::MIN, |last, end| end.map(|e| last.max(e))).filter(|&s| s > f64::MIN)
            } else {
                date(&t.start)
            };
            let Some(start) = start else { continue };
            let Some(end) = date(&t.end).or_else(|| after(start, &t.end, skip)) else { continue };
            if end >= start {
                out[i] = Some((start, end));
                more = true;
            }
        }
    }
    out
}

pub(super) fn shapes<'a>(lines: impl Iterator<Item = &'a str>, style: Style) -> Result<(Sheet, bool), &'static str> {
    let mut title = String::new();
    let mut sections: Vec<String> = Vec::new();
    let mut tasks: Vec<Task> = Vec::new();
    let (mut skip, mut lost) = (false, false);
    for line in lines {
        let (word, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        match word {
            "title" => title = label(rest),
            "dateFormat" if rest.trim() == "YYYY-MM-DD" => {}
            "dateFormat" => return Err("only the date format YYYY-MM-DD can be read"),
            // how the dates are written and ticked: ours are our own
            "axisFormat" | "tickInterval" | "todayMarker" => {}
            "excludes" => {
                skip |= rest.contains("weekends");
                lost |= rest.trim() != "weekends";
            }
            "section" => {
                if sections.len() == MOST_TASKS {
                    return Err("there are too many sections in it");
                }
                sections.push(label(rest));
            }
            _ => match task(line, sections.len().checked_sub(1)) {
                Some(found) => {
                    if tasks.len() == MOST_TASKS {
                        return Err("there are too many tasks in it");
                    }
                    tasks.push(found);
                }
                None => lost = true,
            },
        }
    }
    let when = times(&tasks, skip);
    lost |= when.iter().any(Option::is_none);
    let first = when.iter().flatten().map(|t| t.0).fold(f64::MAX, f64::min).floor();
    let last = when.iter().flatten().map(|t| t.1).fold(f64::MIN, f64::max).ceil();
    if first > last {
        return Err("there are no tasks with dates in it");
    }
    let span = (last - first).max(1.0);
    if span > MOST_DAYS {
        return Err("it covers too many years");
    }
    let mut sheet = Sheet::new(style);
    let plain = sheet.plain();
    let measure = |text: &str| crate::text::measure(text, plain.face, 16.0).x;
    let bands = sections.iter().map(|s| measure(s) + 24.0).fold(0.0, f64::max);
    let names = tasks.iter().map(|t| measure(&t.name) + 24.0).fold(100.0, f64::max);
    let day = (WIDE / span).min(40.0);
    let zero = bands + names;
    let end = zero + span * day;
    let rows = when.iter().flatten().count() as f64;
    let bottom = rows * ROW;
    if !title.is_empty() {
        sheet.text(&title, Point::new(end / 2.0, -50.0), (0.5, 0.5), 20.0);
    }
    // at most about a dozen dates, a round number of days apart
    let step = [1, 2, 7, 14, 28, 56, 91, 182, 365, 730, 1825, 3650].into_iter().find(|&s| span / f64::from(s) <= 12.0).unwrap_or(7300);
    let mut at = 0;
    while f64::from(at) <= span {
        let x = zero + f64::from(at) * day;
        let (y, m, d) = civil(first as i64 + i64::from(at));
        let words = if step >= 56 { format!("{y}-{m:02}") } else { format!("{m:02}-{d:02}") };
        sheet.add(Shape::Line, Point::new(x, 0.0), Point::new(x, bottom), Style { dash: Dash::Dotted, width: 1.0, ..plain });
        sheet.text(&words, Point::new(x, -12.0), (0.5, 0.5), 14.0);
        at += step;
    }
    let mut row = 0.0;
    let mut band: Option<(usize, f64)> = None;
    let close = |sheet: &mut Sheet, band: Option<(usize, f64)>, to: f64| {
        if let Some((n, from)) = band {
            let own = Style { fill: Fill::Solid, fill_color: super::sheet::colour(n), ..plain };
            sheet.boxed(&sections[n], Point::new(0.0, from * ROW), Point::new(bands, to * ROW), own);
        }
    };
    for (t, when) in tasks.iter().zip(&when) {
        let Some((start, finish)) = *when else { continue };
        if band.map(|b| b.0) != t.section {
            close(&mut sheet, band, row);
            band = t.section.map(|n| (n, row));
        }
        let middle = row * ROW + ROW / 2.0;
        sheet.text(&t.name, Point::new(bands + 12.0, middle), (0.0, 0.5), 16.0);
        let own = Style { fill: Fill::Solid, fill_color: t.fill, ..plain };
        let (x0, x1) = (zero + (start - first) * day, zero + (finish - first) * day);
        let (top, under) = (middle - BAR / 2.0, middle + BAR / 2.0);
        if t.milestone {
            // half way along its length, as Mermaid places it
            let x = (x0 + x1) / 2.0;
            sheet.add(Shape::Diamond, Point::new(x - BAR / 2.0, top), Point::new(x + BAR / 2.0, under), own);
        } else {
            sheet.add(Shape::Rectangle, Point::new(x0, top), Point::new(x1.max(x0 + 2.0), under), own);
        }
        row += 1.0;
    }
    close(&mut sheet, band, row);
    Ok((sheet, lost))
}
