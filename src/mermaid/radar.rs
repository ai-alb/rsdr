//! A Mermaid `radar` / `radar-beta`: `axis` and `curve` rows, drawn as the radar chart made from
//! cells is.

use super::label;
use crate::doc::{Element, Style};

const MOST_AXES: usize = 200;
const MOST_CURVES: usize = 12;

/// The parts between the commas of `a["x, y"], b{1, 2}` that are not inside quotes or brackets.
fn parts(text: &str) -> Vec<String> {
    let (mut out, mut part, mut quoted, mut deep) = (Vec::new(), String::new(), false, 0_i32);
    for c in text.chars() {
        match c {
            '"' => quoted = !quoted,
            '[' | '{' if !quoted => deep += 1,
            ']' | '}' if !quoted => deep -= 1,
            ',' if !quoted && deep <= 0 => {
                out.push(std::mem::take(&mut part));
                continue;
            }
            _ => {}
        }
        part.push(c);
    }
    out.push(part);
    out.iter().map(|p| p.trim().to_owned()).filter(|p| !p.is_empty()).collect()
}

/// `id["shown"]`: id and what is shown.
fn named(text: &str) -> (String, String) {
    match text.trim().strip_suffix(']').and_then(|t| t.split_once('[')) {
        Some((id, shown)) => (id.trim().to_owned(), label(shown)),
        None => (text.trim().to_owned(), label(text)),
    }
}

/// The values of one curve, in the order of the axes; `a: 1` names its axis.
fn values(text: &str, axes: &[(String, String)]) -> Option<Vec<f64>> {
    let number = |t: &str| t.trim().parse::<f64>().ok().filter(|v| v.abs() <= 1e15);
    let given = parts(text);
    if given.iter().any(|p| p.contains(':')) {
        let pairs: Vec<(&str, f64)> = given.iter().map(|p| p.split_once(':').and_then(|(k, v)| Some((k.trim(), number(v)?)))).collect::<Option<_>>()?;
        axes.iter().map(|a| pairs.iter().find(|p| p.0 == a.0).map(|p| p.1)).collect()
    } else {
        given.iter().map(|p| number(p)).collect()
    }
}

pub(super) fn shapes<'a>(lines: impl Iterator<Item = &'a str>, style: Style) -> Result<(Vec<Element>, bool), &'static str> {
    let mut lost = false;
    let mut title = String::new();
    let mut axes: Vec<(String, String)> = Vec::new();
    // read after all the axes are known
    let mut curves: Vec<String> = Vec::new();
    // a `curve` whose braces are still open
    let mut open = String::new();
    // braces still open in `open`, counted as it grows: a long unclosed curve is read once
    let mut depth = 0_isize;
    for line in lines {
        let (word, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        if !open.is_empty() || word == "curve" {
            let added = if open.is_empty() { rest } else { line };
            depth += added.matches('{').count() as isize - added.matches('}').count() as isize;
            open.push_str(added);
            open.push(' ');
            if depth <= 0 {
                depth = 0;
                curves.extend(parts(&std::mem::take(&mut open)));
            }
            if curves.len() > MOST_CURVES {
                return Err("there are too many curves in it");
            }
            continue;
        }
        match word {
            "title" => title = label(rest),
            "axis" => axes.extend(parts(rest).iter().map(|p| named(p))),
            // the largest value sets the size, from zero; the rings and the legend are ours
            "min" => lost |= rest.trim() != "0",
            _ => lost = true,
        }
        if axes.len() > MOST_AXES {
            return Err("there are too many axes in it");
        }
    }
    lost |= !open.is_empty();
    let mut series = Vec::new();
    for curve in &curves {
        let read = curve.strip_suffix('}').and_then(|c| c.split_once('{')).and_then(|(name, inside)| Some((named(name).1, values(inside, &axes)?)));
        let Some((name, mut found)) = read else {
            lost = true;
            continue;
        };
        lost |= found.len() != axes.len();
        found.resize(axes.len(), 0.0);
        series.push((name, found));
    }
    if series.is_empty() {
        return Err("there is no curve in it");
    }
    let labels = axes.into_iter().map(|a| a.1).collect();
    let (made, note) = crate::chart::radar_chart(title, labels, series, style)?;
    Ok((made, lost || note.is_some()))
}
