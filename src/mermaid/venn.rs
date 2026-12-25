//! A Mermaid `venn` as ordinary shapes: a see-through circle for each set, the words of an
//! overlap between the circles it names. Overlaps are not to scale. All one group.

use vello_common::kurbo::{Point, Vec2};

use super::look::Looks;
use super::sheet::{colour, Sheet};
use super::label;
use crate::doc::{Fill, Shape, Style};

const MOST_SETS: usize = 12;
const MOST_WORDS: usize = 200;
const LETTERS: f64 = 16.0;
const LARGEST: f64 = 160.0;
const SMALLEST: f64 = 80.0;

/// A set, or an overlap of several.
struct Area {
    /// The names it is made of; one for a set.
    names: Vec<String>,
    words: String,
    size: Option<f64>,
    /// What `text` lines put in it: name and words.
    texts: Vec<(String, String)>,
}

fn bare(name: &str) -> &str {
    let name = name.trim();
    name.strip_prefix('"').and_then(|n| n.strip_suffix('"')).unwrap_or(name)
}

/// `A,B["words"]:3`: the names, the words if any, the size if any.
fn part(text: &str) -> (Vec<String>, Option<String>, Option<f64>) {
    let text = text.trim();
    let (text, size) = match text.rsplit_once(':').map(|(t, n)| (t, n.trim().parse::<f64>())) {
        Some((t, Ok(n))) => (t.trim_end(), Some(n).filter(|n| n.is_finite() && *n > 0.0)),
        _ => (text, None),
    };
    let (names, words) = match text.split_once('[') {
        Some((names, words)) => (names, Some(label(words.strip_suffix(']').unwrap_or(words)))),
        None => (text, None),
    };
    (names.split(',').map(|n| bare(n).to_owned()).filter(|n| !n.is_empty()).collect(), words, size)
}

/// The key of an overlap in the `style` lines.
fn key(names: &[String]) -> String {
    names.join("&")
}

pub(super) fn shapes<'a>(lines: impl Iterator<Item = &'a str>, style: Style) -> Result<(Sheet, bool), &'static str> {
    let mut sets: Vec<Area> = Vec::new();
    let mut overlaps: Vec<Area> = Vec::new();
    // whether the last `set` or `union` was an overlap
    let mut in_overlap = false;
    let (mut title, mut words_read, mut lost) = (String::new(), 0, false);
    let mut looks = Looks::default();
    for line in lines {
        let (word, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        let rest = rest.trim();
        match word {
            "title" => title = label(rest),
            "set" | "union" => {
                let (names, words, size) = part(rest);
                if names.is_empty() || (word == "set") != (names.len() == 1) {
                    lost = true;
                    continue;
                }
                in_overlap = word == "union";
                if in_overlap {
                    if !names.iter().all(|n| sets.iter().any(|s| s.names[0] == *n)) || overlaps.len() == MOST_WORDS {
                        lost = true;
                        continue;
                    }
                    overlaps.push(Area { names, words: words.unwrap_or_default(), size, texts: Vec::new() });
                } else {
                    if sets.len() == MOST_SETS {
                        return Err("there are too many sets in it");
                    }
                    let words = words.unwrap_or_else(|| names[0].clone());
                    sets.push(Area { names, words, size, texts: Vec::new() });
                }
            }
            "text" => {
                let (names, words, _) = part(rest);
                let area = if in_overlap { overlaps.last_mut() } else { sets.last_mut() };
                match (names.into_iter().next(), area) {
                    (Some(name), Some(area)) if words_read < MOST_WORDS => {
                        words_read += 1;
                        let words = words.unwrap_or_else(|| name.clone());
                        area.texts.push((name, words));
                    }
                    _ => lost = true,
                }
            }
            "style" => {
                // `style A,B` is the overlap, not each of the two: the names end at the last
                // space before the first setting
                let before = &rest[..rest.find(':').unwrap_or(rest.len())];
                let end = before.rfind(char::is_whitespace).unwrap_or(0);
                let (names, settings) = rest.split_at(end);
                if names.contains(',') {
                    let names: Vec<String> = names.split(',').map(|n| bare(n).to_owned()).collect();
                    looks.line(&format!("style {}{settings}", key(&names)), &mut lost);
                } else {
                    looks.line(line, &mut lost);
                }
            }
            "venn" | "venn-beta" => {}
            _ => lost = true,
        }
    }
    if sets.is_empty() {
        return Err("there are no sets in it");
    }
    let most = sets.iter().map(|s| s.size.unwrap_or(10.0)).fold(0.0, f64::max);
    let radii: Vec<f64> = sets.iter().map(|s| (LARGEST * (s.size.unwrap_or(10.0) / most).sqrt()).max(SMALLEST)).collect();
    let count = sets.len();
    let mean = radii.iter().sum::<f64>() / count as f64;
    // two side by side; more on a ring, three with two above and one below
    let centres: Vec<Point> = match count {
        1 => vec![Point::ORIGIN],
        2 => {
            let apart = (radii[0] + radii[1]) * 0.65;
            vec![Point::new(0.0, 0.0), Point::new(apart, 0.0)]
        }
        _ => {
            let ring = if count == 3 { mean * 0.75 } else { mean * 0.55 / (std::f64::consts::PI / count as f64).sin() };
            let first: f64 = if count == 3 { -150.0 } else { -90.0 };
            (0..count).map(|n| Point::ORIGIN + Vec2::from_angle((first + 360.0 * n as f64 / count as f64).to_radians()) * ring).collect()
        }
    };
    let mean_of = |points: &[Point]| {
        let sum = points.iter().fold(Vec2::ZERO, |sum, p| sum + p.to_vec2());
        (sum / points.len().max(1) as f64).to_point()
    };
    let middle = mean_of(&centres);
    let mut sheet = Sheet::new(style);
    let plain = sheet.plain();
    for (n, (set, (&centre, &r))) in sets.iter().zip(centres.iter().zip(&radii)).enumerate() {
        let own = Style { fill: Fill::Solid, fill_color: colour(n), opacity: 45, ..plain };
        let look = looks.node(&set.names[0]).on(own);
        sheet.add(Shape::Ellipse, centre - Vec2::new(r, r), centre + Vec2::new(r, r), look);
    }
    // the words after the circles, so that none are under one
    let write = |sheet: &mut Sheet, area: &Area, at: Point, looks: &Looks| {
        let mut lines: Vec<(String, String, f64)> = Vec::new();
        if !area.words.is_empty() {
            lines.push((key(&area.names), area.words.clone(), LETTERS + 2.0));
        }
        lines.extend(area.texts.iter().map(|(name, words)| (name.clone(), words.clone(), LETTERS - 2.0)));
        let mut y = at.y - (lines.len().saturating_sub(1)) as f64 * (LETTERS + 4.0) / 2.0;
        for (name, words, letters) in lines {
            sheet.text(&words, Point::new(at.x, y), (0.5, 0.5), letters);
            if let Some(e) = sheet.made.last_mut() {
                e.style = looks.node(&name).on(e.style);
            }
            y += LETTERS + 4.0;
        }
    };
    for (set, (&centre, &r)) in sets.iter().zip(centres.iter().zip(&radii)) {
        let out = centre - middle;
        // away from the others
        let at = if count == 1 { centre - Vec2::new(0.0, r * 0.4) } else { centre + out / out.hypot().max(1.0) * (r * 0.45) };
        write(&mut sheet, set, at, &looks);
    }
    for overlap in &overlaps {
        let among: Vec<Point> = sets.iter().zip(&centres).filter(|(s, _)| overlap.names.contains(&s.names[0])).map(|(_, &c)| c).collect();
        let mut at = mean_of(&among);
        // a part of the sets: further out, clear of the words of all of them
        if among.len() < count {
            at = middle + (at - middle) * 1.3;
        }
        write(&mut sheet, overlap, at, &looks);
    }
    if !title.is_empty() {
        let top = centres.iter().zip(&radii).map(|(c, r)| c.y - r).fold(f64::MAX, f64::min);
        sheet.text(&title, Point::new(middle.x, top - 28.0), (0.5, 0.5), 20.0);
    }
    Ok((sheet, lost))
}
