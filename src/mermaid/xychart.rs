//! A Mermaid `xychart` / `xychart-beta`: its `bar` and `line` rows over the x labels, drawn as
//! the charts made from cells are.

use super::label;
use crate::doc::{Element, Style};

const MOST_SERIES: usize = 12;
const MOST_VALUES: usize = 200;

/// The text before `[...]`, and the parts between its commas, quoted ones whole.
fn list(text: &str) -> Option<(&str, Vec<String>)> {
    let (before, rest) = text.split_once('[')?;
    let inside = rest.trim_end().strip_suffix(']')?;
    let (mut parts, mut part, mut quoted) = (Vec::new(), String::new(), false);
    for c in inside.chars() {
        match c {
            '"' => quoted = !quoted,
            ',' if !quoted => parts.push(std::mem::take(&mut part)),
            _ => part.push(c),
        }
    }
    parts.push(part);
    Some((before, parts.iter().map(|p| label(p)).collect()))
}

/// The ends of `title 0 --> 10`.
fn range(text: &str) -> Option<(f64, f64)> {
    let (low, high) = text.split_once("-->")?;
    let low: f64 = low.split_whitespace().last()?.parse().ok()?;
    let high: f64 = high.trim().parse().ok()?;
    (low.is_finite() && high.is_finite()).then_some((low, high))
}

pub(super) fn shapes<'a>(first: &str, lines: impl Iterator<Item = &'a str>, style: Style) -> Result<(Vec<Element>, bool), &'static str> {
    // only upright charts are drawn
    let mut lost = first.contains("horizontal");
    let mut title = String::new();
    let mut labels: Vec<String> = Vec::new();
    let mut across: Option<(f64, f64)> = None;
    let mut series: Vec<(String, Vec<f64>)> = Vec::new();
    let mut as_line = Vec::new();
    for line in lines {
        let (word, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        match word {
            "title" => title = label(rest),
            "x-axis" => match list(rest) {
                Some((before, parts)) => {
                    // the axis has no title here
                    lost |= !before.trim().is_empty();
                    labels = parts;
                }
                None => across = range(rest),
            },
            // the bars rise from zero and the largest value sets the height
            "y-axis" => lost |= range(rest).map_or(!rest.is_empty(), |(low, _)| low != 0.0),
            "bar" | "line" => {
                let Some((before, parts)) = list(rest) else {
                    lost = true;
                    continue;
                };
                if series.len() == MOST_SERIES {
                    return Err("there are too many series in it");
                }
                if parts.len() > MOST_VALUES {
                    return Err("there are too many values in it");
                }
                let values = parts.iter().map(|p| p.trim().parse::<f64>().ok().filter(|v| v.abs() <= 1e15));
                let values: Option<Vec<f64>> = values.collect();
                let Some(values) = values else {
                    lost = true;
                    continue;
                };
                let name = label(before);
                let name = if name.is_empty() { format!("{word} {}", series.len() + 1) } else { name };
                series.push((name, values));
                as_line.push(word == "line");
            }
            _ => lost = true,
        }
    }
    let longest = series.iter().map(|s| s.1.len()).max().unwrap_or(0);
    if labels.is_empty() {
        // numbers spread evenly over the range, or just counted
        let (low, high) = across.unwrap_or((1.0, longest as f64));
        let step = (high - low) / longest.saturating_sub(1).max(1) as f64;
        labels = (0..longest).map(|i| ((low + step * i as f64) * 100.0).round() / 100.0).map(|v| v.to_string()).collect();
    }
    if labels.len() < 2 || labels.len() > MOST_VALUES || series.is_empty() {
        return Err("a chart needs a bar or line row of at least two values");
    }
    for (_, values) in &mut series {
        lost |= values.len() != labels.len();
        values.resize(labels.len(), 0.0);
    }
    let (made, note) = crate::chart::mixed(title, labels, series, &as_line, style)?;
    Ok((made, lost || note.is_some()))
}
