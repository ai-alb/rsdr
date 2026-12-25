//! A Mermaid `ishikawa` (fishbone) as ordinary shapes: the first line is the effect at the head,
//! the least indented lines after it are the bones, those below them their causes. All one group.

use vello_common::kurbo::Point;

use super::{label, sheet::Sheet, MOST_NODES};
use crate::doc::{Fill, Shape, Style};

const LETTERS: f64 = 16.0;
/// Height of one cause, and how much further in each level of causes stands.
const ROW: f64 = 28.0;
const STEP: f64 = 18.0;
/// How far a bone leans for each unit of its height.
const LEAN: f64 = 0.35;
const GAP: f64 = 32.0;

struct Bone {
    name: String,
    /// Each cause with its depth under the bone, 0 first.
    causes: Vec<(String, usize)>,
}

pub(super) fn shapes(text: &str, style: Style) -> Result<(Sheet, bool), &'static str> {
    let lines = text
        .lines()
        .skip_while(|l| !l.trim().starts_with("ishikawa"))
        .skip(1)
        .filter(|l| {
            let words = l.trim();
            !words.is_empty() && !words.starts_with("%%") && !words.starts_with("```")
        })
        .map(|l| (l.chars().take_while(|c| c.is_whitespace()).count(), label(l.trim())));
    let mut lines = lines.into_iter();
    let (_, effect) = lines.next().ok_or("there is no effect in it")?;
    let rest: Vec<(usize, String)> = lines.collect();
    if rest.len() > MOST_NODES {
        return Err("there are too many causes in it");
    }
    let least = rest.iter().map(|r| r.0).min().unwrap_or(0);
    let mut bones: Vec<Bone> = Vec::new();
    // the indents of the causes the current one is under
    let mut under: Vec<usize> = Vec::new();
    for (indent, name) in rest {
        match bones.last_mut() {
            Some(bone) if indent > least => {
                while under.last().is_some_and(|&u| u >= indent) {
                    under.pop();
                }
                bone.causes.push((name, under.len()));
                under.push(indent);
            }
            _ => {
                under.clear();
                bones.push(Bone { name, causes: Vec::new() });
            }
        }
    }
    let mut sheet = Sheet::new(style);
    let plain = sheet.plain();
    let measure = |text: &str| crate::text::measure(text, plain.face, LETTERS);
    let rows = bones.iter().map(|b| b.causes.len()).max().unwrap_or(0).max(2);
    let high = (rows + 1) as f64 * ROW;
    let lean = high * LEAN;
    // bones go in pairs, one above the spine and one below, from the tail to the head
    let mut x = 0.0;
    for (column, pair) in bones.chunks(2).enumerate() {
        let wide = pair
            .iter()
            .map(|b| {
                let causes = b.causes.iter().map(|(t, d)| measure(t).x + *d as f64 * STEP + 24.0).fold(0.0, f64::max);
                (causes + lean).max(measure(&b.name).x + 32.0)
            })
            .fold(120.0, f64::max);
        x += wide;
        for (side, bone) in pair.iter().enumerate() {
            let up = if side == 0 { -1.0 } else { 1.0 };
            let end = Point::new(x - lean, up * high);
            sheet.add(Shape::Line, Point::new(x, 0.0), end, plain);
            let size = measure(&bone.name);
            let (w, h) = (size.x + 24.0, size.y + 16.0);
            let near = Point::new(end.x - w / 2.0, end.y);
            let far = Point::new(end.x + w / 2.0, end.y + up * h);
            let own = Style { fill: Fill::Solid, fill_color: super::sheet::colour(column * 2 + side), ..plain };
            sheet.boxed(&bone.name, Point::new(near.x, near.y.min(far.y)), Point::new(far.x, near.y.max(far.y)), own);
            let count = bone.causes.len();
            for (n, (cause, depth)) in bone.causes.iter().enumerate() {
                // read from the top down, above the spine and below it
                let row = if side == 0 { count - n } else { n + 1 };
                let y = up * row as f64 * ROW;
                // where the bone is at this height
                let on = x - lean * (row as f64 * ROW / high);
                let start = on - 12.0;
                sheet.add(Shape::Line, Point::new(start, y), Point::new(on, y), plain);
                let inset = (bone.causes.iter().map(|c| c.1).max().unwrap_or(0) - depth) as f64 * STEP;
                sheet.text(cause, Point::new(start - 4.0 - inset, y), (1.0, 0.5), LETTERS);
            }
        }
        x += GAP;
    }
    let end = x.max(120.0);
    sheet.add(Shape::Line, Point::new(0.0, 0.0), Point::new(end, 0.0), plain);
    let size = measure(&effect);
    let (w, h) = (size.x + 40.0, size.y + 32.0);
    let own = Style { fill: Fill::Solid, fill_color: super::sheet::colour(1), ..plain };
    sheet.boxed(&effect, Point::new(end, -h / 2.0), Point::new(end + w, h / 2.0), own);
    Ok((sheet, false))
}
