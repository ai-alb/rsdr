//! Copied spreadsheet cells as a bar, line or radar chart made of ordinary shapes, all in one group.
//! Reading the cells and the sizes follow Excalidraw's `charts/`.

use vello_common::kurbo::{Point, Vec2};

mod radar;

use crate::doc::{Dash, Element, Fill, Head, LineShape, Shape, Style, VAlign};
use crate::shapes::Rgb;

const MOST_ROWS: usize = 200;
const MOST_SERIES: usize = 12;
const MOST_NAME: usize = 100;
const MOST_TEXT: usize = 100_000;
const MOST_VALUE: f64 = 1e15;

const SLOT: f64 = 44.0;
const LINE_SLOT: f64 = 48.0;
const PER_SERIES: f64 = 22.0;
const MOST_EXTRA: f64 = 66.0;
const GAP: f64 = 14.0;
const HEIGHT: f64 = 304.0;
const LINE_HEIGHT: f64 = 320.0;
const LETTERS: f64 = 16.0;
/// A label too wide for its slot is turned to rise to the right.
const TURN: f64 = -0.413;

/// One per series, repeated after the last.
const COLOURS: [Rgb; 6] = [[28, 126, 214], [224, 49, 49], [47, 158, 68], [240, 140, 0], [156, 54, 181], [12, 133, 153]];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Bar,
    Line,
    Radar,
}

#[derive(Debug)]
struct Table {
    title: String,
    labels: Vec<String>,
    /// Name and one value for each label.
    series: Vec<(String, Vec<f64>)>,
}

/// `12`, `-3.5`, `1,200`, `$40`, `15%`.
fn number(cell: &str) -> Option<f64> {
    let (sign, rest) = match cell.strip_prefix(['-', '+']) {
        Some(rest) => (cell.starts_with('-'), rest),
        None => (false, cell),
    };
    let rest = rest.strip_prefix(['$', '€', '£', '¥', '₩']).unwrap_or(rest);
    let (sign, rest) = match rest.strip_prefix(['-', '+']) {
        Some(after) if !sign => (rest.starts_with('-'), after),
        _ => (sign, rest),
    };
    let rest = rest.strip_suffix('%').unwrap_or(rest);
    if !rest.chars().all(|c| c.is_ascii_digit() || c == '.' || c == ',') {
        return None;
    }
    let value: f64 = rest.replace(',', "").parse().ok()?;
    (value <= MOST_VALUE).then_some(if sign { -value } else { value })
}

/// Rows of trimmed cells, empty rows dropped. A cell quoted as a whole may hold the delimiter,
/// line ends and doubled quotes; any other quote is plain text.
fn cells(text: &str, delimiter: char) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut rest = text;
    loop {
        let (cell, after) = quoted(rest, delimiter).unwrap_or_else(|| {
            let end = rest.find([delimiter, '\n']).unwrap_or(rest.len());
            (rest[..end].to_owned(), &rest[end..])
        });
        row.push(cell.trim().to_owned());
        let mut next = after.chars();
        let stop = next.next();
        rest = next.as_str();
        if stop != Some(delimiter) {
            if row.iter().any(|c| !c.is_empty()) {
                rows.push(std::mem::take(&mut row));
            }
            row.clear();
            // one past the limit, and the title row, so that too many is seen
            if stop.is_none() || rows.len() > MOST_ROWS + 1 {
                return rows;
            }
        }
    }
}

/// The quoted cell `text` starts with, and what follows it.
fn quoted(text: &str, delimiter: char) -> Option<(String, &str)> {
    let mut rest = text.trim_start_matches(' ').strip_prefix('"')?;
    let mut cell = String::new();
    loop {
        let end = rest.find('"')?;
        cell.push_str(&rest[..end]);
        rest = &rest[end + 1..];
        match rest.strip_prefix('"') {
            Some(after) => {
                cell.push('"');
                rest = after;
            }
            None => break,
        }
    }
    let after = rest.trim_start_matches(' ');
    (after.is_empty() || after.starts_with(delimiter) || after.starts_with('\n')).then_some((cell, after))
}

fn name(text: &str) -> String {
    text.chars().filter(|c| !c.is_control()).take(MOST_NAME).collect()
}

/// Tab, comma or semicolon: the first that gives every row the same number of cells, more
/// than one; else one column.
fn table(text: &str) -> Result<Table, &'static str> {
    if text.len() > MOST_TEXT {
        return Err("the text is too long for a chart");
    }
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let tried: Vec<Vec<Vec<String>>> = ['\t', ',', ';'].iter().map(|&d| cells(&text, d)).collect();
    let even = |rows: &[Vec<String>]| rows.first().is_some_and(|first| rows.iter().all(|r| r.len() == first.len()));
    let best = tried.iter().position(|r| even(r) && r[0].len() > 1).or_else(|| tried.iter().position(|r| even(r)));
    let rows = match best {
        Some(i) => &tried[i],
        None => return Err("the rows do not have the same number of cells"),
    };
    let columns = rows[0].len();
    if columns > MOST_SERIES + 1 && rows.len() > MOST_SERIES + 1 {
        return Err("there are too many columns");
    }
    // a first row with words where the values are is a title row
    let header = if columns > 2 { rows[0].iter().all(|c| number(c).is_none()) } else { number(&rows[0][columns - 1]).is_none() };
    let body = &rows[usize::from(header)..];
    if body.is_empty() || (columns <= 2 && body.len() < 2) {
        return Err("at least two rows of numbers are needed");
    }
    if body.len() > MOST_ROWS {
        return Err("there are too many rows");
    }
    let values: Vec<Vec<f64>> = body
        .iter()
        .map(|r| r[usize::from(columns > 1)..].iter().map(|c| number(c)).collect::<Option<Vec<_>>>())
        .collect::<Option<_>>()
        .ok_or("a value is not a number")?;
    let head = |i: usize| if header { name(&rows[0][i]) } else { String::new() };
    let table = if columns == 1 {
        let labels = (1..=body.len()).map(|i| i.to_string()).collect();
        Table { title: head(0), labels, series: vec![(head(0), values.iter().map(|v| v[0]).collect())] }
    } else if columns > 2 && columns - 1 > body.len() {
        // wide: the columns are the labels, each row a series
        let labels = (1..columns).map(|i| if header { head(i) } else { i.to_string() }).collect();
        let series: Vec<(String, Vec<f64>)> = body.iter().zip(values).map(|(r, v)| (name(&r[0]), v)).collect();
        let title = if series.len() == 1 { series[0].0.clone() } else { head(0) };
        Table { title, labels, series }
    } else {
        let labels = body.iter().map(|r| name(&r[0])).collect();
        let series: Vec<(String, Vec<f64>)> = (1..columns)
            .map(|i| {
                let title = Some(head(i)).filter(|t| !t.is_empty()).unwrap_or_else(|| format!("Series {i}"));
                (title, values.iter().map(|v| v[i - 1]).collect())
            })
            .collect();
        let title = if columns == 2 { head(1) } else { head(0) };
        Table { title, labels, series }
    };
    if table.labels.len() < 2 {
        return Err("at least two values are needed");
    }
    if table.labels.len() > MOST_ROWS || table.series.len() > MOST_SERIES {
        return Err("there is too much data for one chart");
    }
    Ok(table)
}

struct Made(Vec<Element>);

impl Made {
    fn add(&mut self, shape: Shape, from: Point, to: Point, style: Style) -> &mut Element {
        let mut e = crate::mermaid::blank(shape, from, to, style);
        e.id = self.0.len() as u64 + 1;
        e.seed = e.id;
        e.groups = vec![1];
        self.0.push(e);
        let last = self.0.len() - 1;
        &mut self.0[last]
    }

    /// A text whose box has `at` at the share `anchor` of its width and height.
    fn text(&mut self, text: &str, at: Point, anchor: (f64, f64), style: Style) -> &mut Element {
        let size = crate::text::measure(text, style.face, style.size);
        let from = at - Vec2::new(size.x * anchor.0, size.y * anchor.1);
        let e = self.add(Shape::Text, from, from + size, style);
        e.text = text.to_owned();
        e
    }

    /// A swatch and a name for each series, in a row with its middle at `x`, `y`.
    fn legend(&mut self, table: &Table, x: f64, y: f64, letters: f64, plain: Style) {
        let wide: Vec<f64> = table.series.iter().map(|s| crate::text::measure(&s.0, plain.face, letters).x + GAP * 4.0).collect();
        let mut x = x - wide.iter().sum::<f64>() / 2.0;
        for (s, (title, _)) in table.series.iter().enumerate() {
            let colour = COLOURS[s % COLOURS.len()];
            let own = Style { stroke: colour, fill_color: colour, fill: Fill::Solid, ..plain };
            self.add(Shape::Rectangle, Point::new(x, y - GAP / 2.0), Point::new(x + GAP, y + GAP / 2.0), own);
            self.text(title, Point::new(x + GAP * 1.5, y), (0.0, 0.5), plain);
            x += wide[s];
        }
    }
}

/// The chart around the origin, and what to say when something is shown other than as given.
/// `style`: that of new shapes.
pub fn shapes(text: &str, kind: Kind, style: Style) -> Result<(Vec<Element>, Option<&'static str>), &'static str> {
    draw(&table(text)?, kind, &[], style)
}

/// Bars with lines over them, from values already read (a Mermaid `xychart`). Every series has a
/// value for each label; `as_line` says which are lines.
pub(crate) fn mixed(title: String, labels: Vec<String>, series: Vec<(String, Vec<f64>)>, as_line: &[bool], style: Style) -> Result<(Vec<Element>, Option<&'static str>), &'static str> {
    draw(&Table { title, labels, series }, Kind::Bar, as_line, style)
}

/// A radar chart from values already read (a Mermaid `radar`). Every series has a value for
/// each label.
pub(crate) fn radar_chart(title: String, labels: Vec<String>, series: Vec<(String, Vec<f64>)>, style: Style) -> Result<(Vec<Element>, Option<&'static str>), &'static str> {
    draw(&Table { title, labels, series }, Kind::Radar, &[], style)
}

fn draw(table: &Table, kind: Kind, as_line: &[bool], style: Style) -> Result<(Vec<Element>, Option<&'static str>), &'static str> {
    let plain = Style {
        fill: Fill::None,
        dash: Dash::Solid,
        width: 1.0,
        round: false,
        line: LineShape::Straight,
        tail: Head::None,
        head: Head::None,
        size: LETTERS,
        ink: None,
        valign: VAlign::Middle,
        ..style
    };
    let faint = Style { dash: Dash::Dotted, opacity: style.opacity / 3, ..plain };
    let mut out = Made(Vec::new());
    let below_zero = table.series.iter().any(|s| s.1.iter().any(|&v| v < 0.0));
    let clipped = below_zero.then_some("values below zero are shown as zero");
    if kind == Kind::Radar {
        let log = radar::draw(&mut out, table, plain, faint)?;
        return Ok((out.0, clipped.or(log.then_some("values are on a log scale"))));
    }

    let count = table.series.len();
    // series that are bars share each slot among themselves
    let is_line = |s: usize| kind == Kind::Line || as_line.get(s) == Some(&true);
    let bars = (0..count).filter(|&s| !is_line(s)).count();
    let mut bar = 0;
    let extra = (PER_SERIES * (count.saturating_sub(1)) as f64).min(MOST_EXTRA);
    let (slot, height) = match kind {
        Kind::Bar => (SLOT + extra, HEIGHT),
        Kind::Line | Kind::Radar => (LINE_SLOT + extra, LINE_HEIGHT),
    };
    let step = slot + GAP;
    let width = step * table.labels.len() as f64 + GAP;
    let most = table.series.iter().flat_map(|s| s.1.iter().copied()).fold(0.0, f64::max);
    let scale = if most > 0.0 { height / most } else { 0.0 };

    let top = -height - GAP;

    // axes, and a line at the largest value
    out.add(Shape::Line, Point::ZERO, Point::new(width, 0.0), plain);
    out.add(Shape::Line, Point::ZERO, Point::new(0.0, top), plain);
    out.add(Shape::Line, Point::new(0.0, -height), Point::new(width, -height), faint);
    out.text("0", Point::new(-GAP, 0.0), (1.0, 0.5), plain);
    if most > 0.0 {
        out.text(&most.to_string(), Point::new(-GAP, -height), (1.0, 0.5), plain);
    }
    if !table.title.is_empty() {
        out.text(&table.title, Point::new(width / 2.0, top - GAP), (0.5, 1.0), Style { size: 20.0, ..plain });
    }

    // the middle of each slot
    let middle = |i: usize| GAP + step * i as f64 + slot / 2.0;
    for (s, (_, values)) in table.series.iter().enumerate() {
        let colour = COLOURS[s % COLOURS.len()];
        let own = Style { stroke: colour, fill_color: colour, fill: Fill::Solid, ..plain };
        let shown = if is_line(s) { Kind::Line } else { kind };
        match shown {
            Kind::Bar => {
                let gap = if bars > 1 { (GAP / (bars + 1) as f64).floor().max(1.0) } else { 0.0 };
                let wide = ((slot - gap * (bars - 1) as f64) / bars as f64).max(2.0);
                for (i, &value) in values.iter().enumerate() {
                    let high = value.max(0.0) * scale;
                    if high > 0.0 {
                        let left = middle(i) - slot / 2.0 + bar as f64 * (wide + gap);
                        out.add(Shape::Rectangle, Point::new(left, -high), Point::new(left + wide, 0.0), own);
                    }
                }
                bar += 1;
            }
            Kind::Line | Kind::Radar => {
                let points: Vec<Point> = values.iter().enumerate().map(|(i, &v)| Point::new(middle(i), -v.max(0.0) * scale)).collect();
                if let [first, between @ .., last] = points.as_slice() {
                    let line = out.add(Shape::Line, *first, *last, Style { fill: Fill::None, width: 2.0, ..own });
                    line.mid = between.to_vec();
                }
                for &p in &points {
                    let half = Vec2::new(GAP / 2.0, GAP / 2.0);
                    out.add(Shape::Ellipse, p - half, p + half, own);
                }
            }
        }
    }

    let mut bottom = GAP / 2.0;
    for (i, label) in table.labels.iter().enumerate() {
        if label.is_empty() {
            continue;
        }
        let size = crate::text::measure(label, style.face, LETTERS);
        if size.x <= step {
            out.text(label, Point::new(middle(i), GAP / 2.0), (0.5, 0.0), plain);
            bottom = bottom.max(GAP / 2.0 + size.y);
        } else {
            // turned about its middle so that its right end stays under the slot
            let (sin, cos) = TURN.sin_cos();
            let drop = (size.x * sin.abs() + size.y * cos) / 2.0;
            let centre = Point::new(middle(i) - size.x * cos / 2.0, GAP / 2.0 + drop);
            out.text(label, centre, (0.5, 0.5), plain).angle = TURN;
            bottom = bottom.max(GAP / 2.0 + drop * 2.0);
        }
    }

    // which colour is which
    if count > 1 {
        out.legend(table, width / 2.0, bottom + GAP * 2.0, LETTERS, plain);
    }
    Ok((out.0, clipped))
}

impl crate::app::App {
    /// The cells on the clipboard become a chart around `at`.
    pub(crate) fn paste_chart(&mut self, at: Point, kind: Kind) {
        if self.busy() {
            return;
        }
        let text: Result<String, _> = clipboard_win::get_clipboard(clipboard_win::formats::Unicode);
        let made = text.map_err(|_| "the clipboard holds no text").and_then(|t| shapes(&t, kind, self.style));
        match made {
            Ok((mut made, note)) => {
                let count = made.len();
                // a shape that could not be read back (text too long, say) is not taken in
                made.retain(crate::format::sound);
                let cut = made.len() < count;
                self.place_copies(made, Some(at));
                self.files.note = match note {
                    Some(note) => format!("Chart pasted; {note}").into(),
                    None if cut => "Chart pasted; some of it was left out".into(),
                    None => "Chart pasted".into(),
                };
            }
            Err(why) => self.files.note = format!("Not pasted: {why}").into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_read() {
        assert_eq!((number("$1,200"), number("-15%"), number("€-3.5")), (Some(1200.0), Some(-15.0), Some(-3.5)));
        assert_eq!((number("a1"), number(""), number("--2")), (None, None, None));
    }

    #[test]
    fn two_columns_are_one_series() {
        let t = table("Month\tSales\r\nJan\t10\r\nFeb\t\"1,200\"\r\n").unwrap();
        assert_eq!((t.title.as_str(), t.labels.len(), t.series[0].1[1]), ("Sales", 2, 1200.0));
    }

    #[test]
    fn a_wide_table_is_turned() {
        let t = table("Name,a,b,c\nX,1,2,3").unwrap();
        assert_eq!((t.title.as_str(), t.labels.len(), t.series.len()), ("X", 3, 1));
    }
}
