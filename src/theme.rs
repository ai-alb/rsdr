//! Canvas colours. Stored colours never change: on a dark canvas each one is mapped as it is drawn.
//! Images are not to go through this; they keep their own colours.
//! No `egui` here, so it can be tested on its own.

use std::sync::atomic::{AtomicU8, Ordering};

use crate::shapes::Rgb;

/// The colours a light canvas can have: Excalidraw's five.
pub const PAPERS: [(Rgb, &str); 5] = [
    ([255, 255, 255], "White"),
    ([248, 249, 250], "Grey"),
    ([245, 250, 255], "Blue"),
    ([255, 252, 232], "Yellow"),
    ([253, 248, 246], "Red"),
];

/// Which of `PAPERS`. One for the whole app, read by the drawing threads too.
static PAPER: AtomicU8 = AtomicU8::new(0);

pub fn paper() -> u8 {
    PAPER.load(Ordering::Relaxed)
}

pub fn set_paper(n: u8) {
    PAPER.store(if usize::from(n) < PAPERS.len() { n } else { 0 }, Ordering::Relaxed);
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Role {
    Fill,
    Stroke,
    /// A sticky note's paper: on a dark canvas, Excalidraw's filter and not the fill rule.
    Paper,
    /// The shadow under a note: on a dark canvas it has to stay darker than the canvas.
    Shade,
    /// Letters on a shape filled with this stored colour: they have to read on it.
    Label(Rgb),
}

pub fn background(dark: bool) -> Rgb {
    if dark {
        [27, 30, 36]
    } else {
        PAPERS[usize::from(paper())].0
    }
}

pub fn grid(dark: bool) -> Rgb {
    if dark {
        [43, 48, 58]
    } else {
        [230, 233, 238]
    }
}

/// The colour to draw for a stored colour.
pub fn shown(color: Rgb, role: Role, dark: bool) -> Rgb {
    if !dark {
        return color;
    }
    let [r, g, b] = color.map(|c| f64::from(c) / 255.0);
    match role {
        Role::Paper => return neutral([r, g, b]),
        // black at 16 % on the dark canvas
        Role::Shade => return background(true).map(|c| byte(f64::from(c) / 255.0 * 0.84)),
        Role::Label(under) => return readable(shown(color, Role::Stroke, true), shown(under, Role::Fill, true)),
        Role::Fill | Role::Stroke => {}
    }
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let chroma = max - min;
    // black ink, white and greys: CSS "invert(93%) hue-rotate(180deg)"
    if chroma < 0.1 {
        return neutral([r, g, b]);
    }
    // colours keep hue and saturation, only the lightness moves so they read on a dark canvas
    let l = (max + min) / 2.0;
    let s = if l > 0.5 { chroma / (2.0 - max - min) } else { chroma / (max + min) };
    let hue = if max == r {
        (g - b) / chroma + if g < b { 6.0 } else { 0.0 }
    } else if max == g {
        (b - r) / chroma + 2.0
    } else {
        (r - g) / chroma + 4.0
    } / 6.0;
    // strokes stay as bright as drawn (never darker than 52 %); fills go from pastel to a rich mid-tone
    let l = match role {
        Role::Stroke => l.clamp(0.52, 0.75),
        _ => 0.3 + 0.3 * (1.0 - l),
    };
    from_hsl(hue, s, l)
}

/// `ink`, or a shade of it towards white or black where it would be lost on `back`.
fn readable(ink: Rgb, back: Rgb) -> Rgb {
    if contrast(ink, back) >= 3.0 {
        return ink;
    }
    // white while it reads at all, as light letters belong on a dark canvas
    let white = contrast([255; 3], back);
    let end = if white >= 3.0 || white > contrast([0; 3], back) { 255.0 } else { 0.0 };
    let mixed = |part: f64| ink.map(|c| byte((f64::from(c) + (end - f64::from(c)) * part) / 255.0));
    (1..=10).map(|step| mixed(f64::from(step) / 10.0)).find(|&c| contrast(c, back) >= 4.5).unwrap_or_else(|| mixed(1.0))
}

/// The contrast ratio of two colours, 1 to 21, as the web accessibility rules count it.
fn contrast(a: Rgb, b: Rgb) -> f64 {
    let light = |color: Rgb| {
        let [r, g, b] = color.map(|c| {
            let c = f64::from(c) / 255.0;
            if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
        });
        0.2126 * r + 0.7152 * g + 0.0722 * b
    };
    let (a, b) = (light(a), light(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

fn byte(v: f64) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0).round() as u8
}

fn neutral(color: [f64; 3]) -> Rgb {
    const INVERT: f64 = 0.93;
    let [r, g, b] = color.map(|c| f64::from(byte(c * (1.0 - INVERT) + (1.0 - c) * INVERT)) / 255.0);
    // hue rotation by 180 degrees: cos = -1, sin = 0
    [
        byte(r * (0.213 - 0.787) + g * (0.715 + 0.715) + b * (0.072 + 0.072)),
        byte(r * (0.213 + 0.213) + g * (0.715 - 0.285) + b * (0.072 + 0.072)),
        byte(r * (0.213 + 0.213) + g * (0.715 + 0.715) + b * (0.072 - 0.928)),
    ]
}

fn from_hsl(h: f64, s: f64, l: f64) -> Rgb {
    let q = if l < 0.5 { l * (1.0 + s) } else { l + s - l * s };
    let p = 2.0 * l - q;
    let channel = |t: f64| {
        let t = t.rem_euclid(1.0);
        byte(if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        })
    };
    [channel(h + 1.0 / 3.0), channel(h), channel(h - 1.0 / 3.0)]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Expected values: the output of `darkColor` in the HTML sketchpad.
    #[test]
    fn matches_the_html() {
        let cases: [(Rgb, Rgb, Rgb); 8] = [
            ([30, 30, 30], [211, 211, 211], [211, 211, 211]),
            ([255, 255, 255], [18, 18, 18], [18, 18, 18]),
            ([128, 120, 125], [137, 130, 134], [137, 130, 134]),
            ([165, 216, 255], [0, 102, 180], [128, 200, 255]),
            ([74, 158, 237], [19, 109, 193], [74, 158, 237]),
            ([224, 49, 49], [195, 29, 29], [224, 49, 49]),
            ([255, 201, 201], [169, 0, 0], [255, 128, 128]),
            ([47, 158, 68], [56, 188, 81], [66, 199, 91]),
        ];
        for (color, fill, stroke) in cases {
            assert_eq!(shown(color, Role::Fill, true), fill, "fill {color:?}");
            assert_eq!(shown(color, Role::Stroke, true), stroke, "stroke {color:?}");
            assert_eq!(shown(color, Role::Fill, false), color);
        }
    }
}
