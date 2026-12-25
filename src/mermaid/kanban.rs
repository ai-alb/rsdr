//! A Mermaid `kanban` as ordinary shapes: a column for each heading, its cards stacked under it.
//! The least indented lines are the headings. All one group.

use vello_common::kurbo::Point;

use super::{label, sheet::Sheet};
use crate::doc::{Fill, Shape, Style};

const MOST_COLUMNS: usize = 30;
const MOST_CARDS: usize = 500;
const LETTERS: f64 = 16.0;
const LEAST_WIDE: f64 = 180.0;
const GAP: f64 = 16.0;

/// The words of `id[Title]`, `[Title]` or `Title`.
fn title(text: &str) -> String {
    let text = text.trim();
    match (text.find('['), text.strip_suffix(']')) {
        (Some(open), Some(inside)) => label(&inside[open + 1..]),
        _ => label(text),
    }
}

/// The values of `assigned: 'me', ticket: A-1`, in the order written.
fn details(text: &str) -> Vec<String> {
    let (mut parts, mut part, mut quote) = (Vec::new(), String::new(), None);
    for c in text.chars() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => part.push(c),
            None if c == '\'' || c == '"' => quote = Some(c),
            None if c == ',' => parts.push(std::mem::take(&mut part)),
            None => part.push(c),
        }
    }
    parts.push(part);
    parts.iter().filter_map(|p| p.split_once(':')).map(|(_, v)| label(v)).filter(|v| !v.is_empty()).collect()
}

struct Column {
    name: String,
    cards: Vec<String>,
}

pub(super) fn shapes(text: &str, style: Style) -> Result<(Sheet, bool), &'static str> {
    let mut columns: Vec<Column> = Vec::new();
    let (mut least, mut cards, mut lost) = (usize::MAX, 0, false);
    let lines = text.lines().skip_while(|l| l.trim() != "kanban").skip(1);
    for line in lines {
        let words = line.trim();
        if words.is_empty() || words.starts_with("%%") || words.starts_with("```") {
            continue;
        }
        let indent = line.chars().take_while(|c| c.is_whitespace()).count();
        let (words, extra) = match words.split_once("@{") {
            Some((words, extra)) => (words, details(extra.trim_end().trim_end_matches('}'))),
            None => (words, Vec::new()),
        };
        let mut name = title(words);
        least = least.min(indent);
        if indent == least {
            if columns.len() == MOST_COLUMNS {
                return Err("there are too many columns in it");
            }
            columns.push(Column { name, cards: Vec::new() });
        } else if let Some(column) = columns.last_mut() {
            if cards == MOST_CARDS {
                return Err("there are too many cards in it");
            }
            cards += 1;
            if !extra.is_empty() {
                name = format!("{name}\n{}", extra.join(" · "));
            }
            column.cards.push(name);
        } else {
            lost = true;
        }
    }
    if columns.is_empty() {
        return Err("there are no columns in it");
    }
    let mut sheet = Sheet::new(style);
    let plain = sheet.plain();
    let measure = |text: &str| crate::text::measure(text, plain.face, LETTERS);
    let high = columns.iter().map(|c| measure(&c.name).y + 20.0).fold(0.0, f64::max);
    let mut x = 0.0;
    for (n, column) in columns.iter().enumerate() {
        let wide = column.cards.iter().chain([&column.name]).map(|t| measure(t).x + 32.0).fold(LEAST_WIDE, f64::max);
        let own = Style { fill: Fill::Solid, fill_color: super::sheet::colour(n), ..plain };
        sheet.boxed(&column.name, Point::new(x, 0.0), Point::new(x + wide, high), own);
        let mut y = high + GAP;
        for card in &column.cards {
            let h = measure(card).y + 24.0;
            sheet.boxed(card, Point::new(x, y), Point::new(x + wide, y + h), plain);
            y += h + 8.0;
        }
        x += wide + GAP;
    }
    Ok((sheet, lost))
}
