//! A Mermaid `eventmodeling` timeline as ordinary shapes: a column for each time frame, a lane
//! for each kind and namespace, arrows from what feeds what. All one group.
//! Syntax: https://mermaid.js.org/syntax/eventmodeling.html (v11.15.0+, read 2026-12-25).

use std::collections::HashMap;

use vello_common::kurbo::{Point, Vec2};

use super::label;
use super::sheet::Sheet;
use crate::doc::{Dash, Fill, Head, Shape, Style};
use crate::shapes::Rgb;

const MOST_FRAMES: usize = 100;
const MOST_LINES: usize = 1500;
/// Lines of data shown in a box, and letters in each.
const MOST_DATA: usize = 12;
const MOST_WIDE: usize = 40;
const LETTERS: f64 = 15.0;
const LEAST: Vec2 = Vec2::new(140.0, 56.0);

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Screen,
    Processor,
    Command,
    View,
    Event,
}

impl Kind {
    fn of(word: &str) -> Option<Self> {
        match word {
            "ui" => Some(Self::Screen),
            "pcr" | "processor" => Some(Self::Processor),
            "cmd" | "command" => Some(Self::Command),
            "rmo" | "readmodel" => Some(Self::View),
            "evt" | "event" => Some(Self::Event),
            _ => None,
        }
    }

    /// The lanes from the top: screens and processors, commands and read models, events.
    fn row(self) -> usize {
        match self {
            Self::Screen | Self::Processor => 0,
            Self::Command | Self::View => 1,
            Self::Event => 2,
        }
    }

    fn colour(self) -> Rgb {
        match self {
            Self::Screen => [233, 236, 239],
            Self::Processor => [208, 191, 255],
            Self::Command => [165, 216, 255],
            Self::View => [178, 242, 187],
            Self::Event => [255, 216, 168],
        }
    }

    /// Whether `from` can feed this kind when the text does not say.
    fn fed_by(self, from: Self) -> bool {
        match self {
            Self::Screen => from == Self::View,
            Self::Processor => matches!(from, Self::View | Self::Event),
            Self::Command => matches!(from, Self::Screen | Self::Processor),
            Self::View => from == Self::Event,
            Self::Event => from == Self::Command,
        }
    }
}

struct Frame {
    number: String,
    kind: Kind,
    space: String,
    name: String,
    /// The frames named after `->>`.
    from: Vec<String>,
    /// A reset frame: nothing is inferred into it.
    reset: bool,
    data: Vec<String>,
    /// The data block it names.
    block: Option<String>,
}

fn cut(line: &str) -> String {
    line.trim().chars().filter(|c| !c.is_control()).take(MOST_WIDE).collect()
}

/// What is between the outer curly brackets, a line for each part.
fn inner(text: &str) -> Vec<String> {
    let text = text.split_once('{').map_or(text, |(_, rest)| rest);
    let text = text.rsplit_once('}').map_or(text, |(data, _)| data);
    text.lines().map(cut).filter(|l| !l.is_empty()).take(MOST_DATA).collect()
}

fn frame(rest: &str, reset: bool) -> Option<Frame> {
    // data in the line: `... { a: string }`, perhaps after a type in backticks
    let (head, data) = match rest.find('{') {
        Some(at) => (&rest[..at], inner(&rest[at..])),
        None => (rest, Vec::new()),
    };
    let mut words = head.split_whitespace().filter(|w| !w.starts_with('`'));
    let number = words.next()?.to_owned();
    let kind = Kind::of(words.next()?)?;
    let entity = words.next()?;
    let (space, name) = entity.split_once('.').unwrap_or(("", entity));
    let (mut from, mut block) = (Vec::new(), None);
    while let Some(word) = words.next() {
        if word == "->>" {
            from.push(words.next()?.to_owned());
        } else if let Some(name) = word.strip_prefix("[[").and_then(|w| w.strip_suffix("]]")) {
            block = Some(name.to_owned());
        } else {
            return None;
        }
    }
    let name = label(name);
    (!name.is_empty()).then_some(Frame { number, kind, space: label(space), name, from, reset, data, block })
}

pub(super) fn shapes(text: &str, style: Style) -> Result<(Sheet, bool), &'static str> {
    let mut lines = text.lines().map(str::trim).skip_while(|l| !l.starts_with("eventmodeling")).skip(1).take(MOST_LINES);
    let mut frames: Vec<Frame> = Vec::new();
    let mut blocks: HashMap<String, Vec<String>> = HashMap::new();
    let mut lost = false;
    while let Some(line) = lines.next() {
        if line.is_empty() || line.starts_with("%%") || line.starts_with("```") {
            continue;
        }
        let (word, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        match word {
            "tf" | "timeframe" | "rf" | "resetframe" => match frame(rest, word.starts_with('r')) {
                Some(f) if frames.iter().any(|o| o.number == f.number) => lost = true,
                Some(f) => {
                    if frames.len() == MOST_FRAMES {
                        return Err("there are too many time frames in it");
                    }
                    frames.push(f);
                }
                None => lost = true,
            },
            // `data Name {` to the bracket that closes it
            "data" => {
                let name = rest.split(|c: char| c.is_whitespace() || c == '{' || c == '`').next().unwrap_or("").to_owned();
                let mut body = rest.to_owned();
                let depth = |s: &str| s.matches('{').count() as i64 - s.matches('}').count() as i64;
                let mut open = depth(rest);
                while open > 0 {
                    let Some(next) = lines.next() else { break };
                    open += depth(next);
                    body.push('\n');
                    body.push_str(next);
                }
                blocks.insert(name, inner(&body));
            }
            _ => lost = true,
        }
    }
    if frames.is_empty() {
        return Err("there are no time frames in it");
    }

    // the words in each box, and its size
    let words: Vec<String> = frames
        .iter()
        .map(|f| {
            let data = match &f.block {
                Some(block) => blocks.get(block).cloned().unwrap_or_else(|| {
                    lost = true;
                    Vec::new()
                }),
                None => f.data.clone(),
            };
            std::iter::once(f.name.clone()).chain(data).collect::<Vec<_>>().join("\n")
        })
        .collect();
    let sizes: Vec<Vec2> = words
        .iter()
        .map(|w| {
            let size = crate::text::measure(w, style.face, LETTERS);
            Vec2::new((size.x + 28.0).max(LEAST.x), (size.y + 24.0).max(LEAST.y))
        })
        .collect();

    // lanes by row, and within a row in the order the namespaces come
    let mut lanes: Vec<(usize, &str, f64)> = Vec::new();
    for (f, size) in frames.iter().zip(&sizes) {
        let key = (f.kind.row(), f.space.as_str());
        match lanes.iter_mut().find(|l| (l.0, l.1) == key) {
            Some(lane) => lane.2 = lane.2.max(size.y),
            None => lanes.push((key.0, key.1, size.y)),
        }
    }
    lanes.sort_by_key(|l| l.0);
    let mut tops = Vec::with_capacity(lanes.len());
    let mut y = 0.0;
    for lane in &lanes {
        tops.push(y);
        y += lane.2 + 56.0;
    }

    let mut sheet = Sheet::new(style);
    let plain = sheet.plain();
    // each column starts past the middle of the one before, unless both share a lane
    let mut ends = vec![0.0_f64; lanes.len()];
    let mut left = 0.0_f64;
    let mut boxes: Vec<(Point, Point)> = Vec::new();
    for (f, size) in frames.iter().zip(&sizes) {
        let lane = lanes.iter().position(|l| (l.0, l.1) == (f.kind.row(), f.space.as_str())).unwrap_or(0);
        let x = left.max(ends[lane]);
        let from = Point::new(x, tops[lane] + (lanes[lane].2 - size.y) / 2.0);
        boxes.push((from, from + *size));
        ends[lane] = x + size.x + 30.0;
        left = x + size.x / 2.0 + 30.0;
    }
    let wide = boxes.iter().map(|b| b.1.x).fold(0.0, f64::max);
    let faint = Style { stroke: [134, 142, 150], width: 1.0, dash: Dash::Dashed, ..plain };
    for (n, lane) in lanes.iter().enumerate() {
        let row = ["UI / Automation", "Command / Read Model", "Events"][lane.0];
        let name = if lane.1.is_empty() { row.to_owned() } else { format!("{row}: {}", lane.1) };
        let line = tops[n] - 28.0;
        sheet.add(Shape::Line, Point::new(-20.0, line), Point::new(wide + 20.0, line), faint);
        sheet.text(&name, Point::new(-30.0, tops[n] + lane.2 / 2.0), (1.0, 0.5), LETTERS);
    }

    for (n, f) in frames.iter().enumerate() {
        let mut sources: Vec<usize> = if !f.from.is_empty() {
            f.from
                .iter()
                .filter_map(|number| {
                    let at = frames.iter().position(|o| &o.number == number);
                    lost |= at.is_none();
                    at.filter(|&at| at != n)
                })
                .collect()
        } else if f.reset {
            Vec::new()
        } else {
            (0..n).rev().find(|&o| f.kind.fed_by(frames[o].kind)).into_iter().collect()
        };
        // a frame named twice gets one arrow: the text can repeat it thousands of times
        sources.sort_unstable();
        sources.dedup();
        for s in sources {
            let (a, b) = (boxes[s], boxes[n]);
            let middle = |b: (Point, Point)| b.0.midpoint(b.1);
            let (ma, mb) = (middle(a), middle(b));
            // out of the top or bottom towards the other lane; level ones side to side
            let (from, to) = if a.1.y < b.0.y {
                (Point::new(ma.x, a.1.y), Point::new(b.0.x + (b.1.x - b.0.x) * 0.3, b.0.y))
            } else if b.1.y < a.0.y {
                (Point::new(ma.x, a.0.y), Point::new(b.0.x + (b.1.x - b.0.x) * 0.3, b.1.y))
            } else if ma.x < mb.x {
                (Point::new(a.1.x, ma.y), Point::new(b.0.x, mb.y))
            } else {
                (Point::new(a.0.x, ma.y), Point::new(b.1.x, mb.y))
            };
            sheet.add(Shape::Arrow, from, to, Style { head: Head::Open, width: 1.5, ..plain });
        }
    }
    for ((f, words), &(from, to)) in frames.iter().zip(&words).zip(&boxes) {
        let style = Style { fill: Fill::Solid, fill_color: f.kind.colour(), size: LETTERS, ..plain };
        sheet.boxed(words, from, to, style);
    }
    Ok((sheet, lost))
}
