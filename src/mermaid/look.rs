//! Colours and line settings of a flowchart: `classDef`, `class`, `:::`, `style` and
//! `linkStyle`. Only what a shape here can show is read.

use std::collections::HashMap;

use crate::doc::{Dash, Fill, Style};
use crate::shapes::Rgb;

/// What one of those lines sets.
#[derive(Clone, Copy, Default)]
pub struct Look {
    /// `Some(None)`: no fill.
    fill: Option<Option<Rgb>>,
    stroke: Option<Rgb>,
    ink: Option<Rgb>,
    width: Option<f64>,
    dash: Option<Dash>,
}

impl Look {
    /// `self`, with whatever `over` sets in place of it.
    fn then(self, over: Look) -> Look {
        Look { fill: over.fill.or(self.fill), stroke: over.stroke.or(self.stroke), ink: over.ink.or(self.ink), width: over.width.or(self.width), dash: over.dash.or(self.dash) }
    }

    /// `base` with these settings. An outline colour alone leaves the letters as they were.
    pub fn on(self, base: Style) -> Style {
        let mut style = base;
        match self.fill {
            Some(Some(colour)) => (style.fill, style.fill_color) = (Fill::Solid, colour),
            Some(None) => style.fill = Fill::None,
            None => {}
        }
        if let Some(stroke) = self.stroke {
            style.stroke = stroke;
            style.ink = Some(base.ink.unwrap_or(base.stroke));
        }
        style.ink = self.ink.or(style.ink);
        style.width = self.width.unwrap_or(style.width);
        style.dash = self.dash.unwrap_or(style.dash);
        style
    }
}

/// All such lines of a chart. A class may be defined after the line that uses it.
#[derive(Default)]
pub struct Looks {
    classes: HashMap<String, Look>,
    /// Box name and class name, in the order given.
    given: Vec<(String, String)>,
    own: HashMap<String, Look>,
    links: HashMap<usize, Look>,
    every_link: Look,
}

impl Looks {
    /// Box `name` belongs to `class`.
    pub fn give(&mut self, name: &str, class: &str) {
        self.given.push((name.to_owned(), class.to_owned()));
    }

    /// Read `line` if it is one of these; `lost` is set if part of it cannot be shown.
    pub fn line(&mut self, line: &str, lost: &mut bool) -> bool {
        let (word, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        if !matches!(word, "style" | "classDef" | "class" | "linkStyle") {
            return false;
        }
        let rest = rest.trim();
        if word == "class" {
            // `class A,B name`
            match rest.rsplit_once(char::is_whitespace) {
                Some((names, class)) => {
                    for name in names.split(',').map(str::trim).filter(|n| !n.is_empty()) {
                        self.give(name, class);
                    }
                }
                None => *lost = true,
            }
            return true;
        }
        let Some((names, settings)) = rest.split_once(char::is_whitespace) else {
            *lost = true;
            return true;
        };
        let look = read(settings, lost);
        for name in names.split(',').map(str::trim).filter(|n| !n.is_empty()) {
            match word {
                "classDef" => {
                    let entry = self.classes.entry(name.to_owned()).or_default();
                    *entry = entry.then(look);
                }
                "style" => {
                    let entry = self.own.entry(name.to_owned()).or_default();
                    *entry = entry.then(look);
                }
                _ if name == "default" => self.every_link = self.every_link.then(look),
                _ => match name.parse() {
                    Ok(number) => {
                        let entry = self.links.entry(number).or_default();
                        *entry = entry.then(look);
                    }
                    Err(_) => *lost = true,
                },
            }
        }
        true
    }

    /// What box `name` looks like: `default`, then its classes, then its own `style`.
    pub fn node(&self, name: &str) -> Look {
        let mut look = self.classes.get("default").copied().unwrap_or_default();
        for (_, class) in self.given.iter().filter(|(n, _)| n == name) {
            look = look.then(self.classes.get(class).copied().unwrap_or_default());
        }
        look.then(self.own.get(name).copied().unwrap_or_default())
    }

    /// What arrow `number` (from 0, in the order written) looks like.
    pub fn link(&self, number: usize) -> Look {
        self.every_link.then(self.links.get(&number).copied().unwrap_or_default())
    }
}

/// `fill:#f9f,stroke:rgb(1, 2, 3),stroke-width:4px`
fn read(settings: &str, lost: &mut bool) -> Look {
    let mut look = Look::default();
    let (mut depth, mut from) = (0_i32, 0);
    let mut pieces = Vec::new();
    for (at, c) in settings.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            ',' if depth <= 0 => {
                pieces.push(&settings[from..at]);
                from = at + 1;
            }
            _ => {}
        }
    }
    pieces.push(&settings[from..]);
    for piece in pieces {
        let Some((key, value)) = piece.split_once(':') else {
            // the second number of a dash pattern written with a comma
            *lost |= piece.trim().parse::<f64>().is_err() && !piece.trim().is_empty();
            continue;
        };
        // `interpolate basis stroke:red`: the key is the last word
        let key = key.split_whitespace().last().unwrap_or("");
        let value = value.trim().trim_end_matches("!important").trim();
        let understood = match key {
            "fill" if value == "none" || value == "transparent" => {
                look.fill = Some(None);
                true
            }
            "fill" => colour(value).map(|c| look.fill = Some(Some(c))).is_some(),
            "stroke" => colour(value).map(|c| look.stroke = Some(c)).is_some(),
            "color" => colour(value).map(|c| look.ink = Some(c)).is_some(),
            "stroke-width" => value
                .trim_end_matches("px")
                .trim()
                .parse::<f64>()
                .ok()
                .filter(|w| w.is_finite())
                .map(|w| look.width = Some(w.clamp(0.5, 100.0)))
                .is_some(),
            "stroke-dasharray" => {
                let first = value.split(|c: char| c == ' ' || c == ',').next().and_then(|n| n.parse::<f64>().ok());
                first.filter(|n| *n > 0.0).map(|n| look.dash = Some(if n <= 2.0 { Dash::Dotted } else { Dash::Dashed })).is_some()
            }
            _ => false,
        };
        *lost |= !understood;
    }
    look
}

/// A CSS colour in the forms charts use. How see-through it is is not kept.
fn colour(text: &str) -> Option<Rgb> {
    let text = text.trim().to_ascii_lowercase();
    if let Some(hex) = text.strip_prefix('#') {
        // ASCII only, so that the slices below cannot split a letter
        if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let pair = |at: usize| u8::from_str_radix(&hex[at..at + 2], 16).ok();
        let one = |at: usize| u8::from_str_radix(&hex[at..=at], 16).ok().map(|v| v * 17);
        return match hex.len() {
            3 | 4 => Some([one(0)?, one(1)?, one(2)?]),
            6 | 8 => Some([pair(0)?, pair(2)?, pair(4)?]),
            _ => None,
        };
    }
    if let Some(inner) = text.strip_prefix("rgb(").or_else(|| text.strip_prefix("rgba(")) {
        let mut parts = inner.strip_suffix(')')?.split(',').map(|p| p.trim().parse::<u8>().ok());
        return Some([parts.next()??, parts.next()??, parts.next()??]);
    }
    const NAMES: [(&str, Rgb); 18] = [
        ("black", [0, 0, 0]),
        ("white", [255, 255, 255]),
        ("red", [255, 0, 0]),
        ("green", [0, 128, 0]),
        ("blue", [0, 0, 255]),
        ("yellow", [255, 255, 0]),
        ("orange", [255, 165, 0]),
        ("purple", [128, 0, 128]),
        ("pink", [255, 192, 203]),
        ("gray", [128, 128, 128]),
        ("grey", [128, 128, 128]),
        ("brown", [165, 42, 42]),
        ("cyan", [0, 255, 255]),
        ("magenta", [255, 0, 255]),
        ("lime", [0, 255, 0]),
        ("navy", [0, 0, 128]),
        ("lightblue", [173, 216, 230]),
        ("lightgreen", [144, 238, 144]),
    ];
    NAMES.iter().find(|(name, _)| *name == text).map(|&(_, c)| c)
}
