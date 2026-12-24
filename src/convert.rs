//! `Convert to shapes`: an SVG picture becomes one path element for each painted path, all in
//! one group, where the picture was.

use std::sync::Arc;

use vello_common::kurbo::{Point, Rect, Vec2};

use crate::doc::{Element, Fill, Style};
use crate::picture::{svg, Picture};
use crate::vector::{self, Outline, Step};

/// Most paths taken from one picture; each becomes an element of its own.
const MOST_PATHS: usize = 5_000;
const WIDEST: f64 = 1000.0;

fn is_svg(e: &Element) -> bool {
    e.picture.as_ref().is_some_and(|p| p.kind() == "SVG")
}

/// The paths of a picture, and whether anything was lost.
fn read(picture: &Picture) -> Result<vector::Outlines, &'static str> {
    // the parser gets a file from anywhere
    let tree = std::panic::catch_unwind(|| svg::parsed(&picture.bytes)).ok().and_then(Result::ok).ok_or("the SVG cannot be read")?;
    let found = vector::outlines(&tree).filter(|f| f.paths.len() <= MOST_PATHS).ok_or("there is too much in it")?;
    if found.paths.is_empty() {
        return Err("there is nothing to draw in it");
    }
    Ok(found)
}

/// The points of a step.
fn points(step: &mut Step) -> Vec<&mut [f32; 2]> {
    match step {
        Step::Move(p) | Step::Line(p) => vec![p],
        Step::Quad(a, p) => vec![a, p],
        Step::Cubic(a, b, p) => vec![a, b, p],
        Step::Close => Vec::new(),
    }
}

/// One path as an element: in a box of its own, turned and mirrored as the picture was.
/// Also whether it could not be kept as it was. `None`: nothing of it shows.
fn part(mut outline: Outline, from: &Element) -> Option<(Element, bool)> {
    let mut low = [f32::INFINITY; 2];
    let mut high = [f32::NEG_INFINITY; 2];
    for step in &mut outline.steps {
        for p in points(step) {
            for axis in 0..2 {
                if from.mirror[axis] {
                    p[axis] = 1.0 - p[axis];
                }
                low[axis] = low[axis].min(p[axis]);
                high[axis] = high[axis].max(p[axis]);
            }
        }
    }
    if !(0..2).all(|a| low[a].is_finite() && high[a].is_finite()) {
        return None;
    }
    // a level or upright line has no extent one way
    let span = [(high[0] - low[0]).max(1e-6), (high[1] - low[1]).max(1e-6)];
    for step in &mut outline.steps {
        for p in points(step) {
            for axis in 0..2 {
                p[axis] = (p[axis] - low[axis]) / span[axis];
            }
        }
    }
    let area = from.rect();
    let at = |x: f32, y: f32| Point::new(area.x0 + f64::from(x) * area.width(), area.y0 + f64::from(y) * area.height());
    let own = Rect::from_points(at(low[0], low[1]), at(low[0] + span[0], low[1] + span[1]));
    let middle = from.turn() * own.center();
    let half = Vec2::new(own.width() / 2.0, own.height() / 2.0);

    let mut style = Style { width: 0.0, fill: Fill::None, ..from.style };
    let mut alpha = None;
    let mut lost = outline.even_odd;
    if let Some([r, g, b, a]) = outline.fill {
        (style.fill, style.fill_color) = (Fill::Solid, [r, g, b]);
        // an outline that appears later starts in the same colour
        style.stroke = [r, g, b];
        alpha = Some(a);
    }
    if let Some(([r, g, b, a], wide)) = outline.stroke {
        style.stroke = [r, g, b];
        style.width = (f64::from(wide) * area.width()).min(WIDEST);
        lost |= alpha.is_some_and(|fill| fill != a);
        alpha = alpha.or(Some(a));
    }
    // one opacity for the whole element
    style.opacity = (u32::from(style.opacity) * u32::from(alpha?) / 255) as u8;
    if style.opacity == 0 {
        return None;
    }
    let element = Element {
        shape: crate::doc::Shape::Path,
        from: middle - half,
        to: middle + half,
        style,
        picture: None,
        mirror: [false; 2],
        crop: None,
        outline: Some(Arc::new(outline)),
        ..from.clone()
    };
    Some((element, lost))
}

impl crate::app::App {
    /// Whether an SVG picture is selected.
    pub(crate) fn can_convert(&self) -> bool {
        self.selection.elements(&self.drawing).any(|e| is_svg(e))
    }

    /// Every selected SVG becomes shapes. One undo step.
    pub(crate) fn convert_to_shapes(&mut self) {
        let mut next = self.next_seed;
        let mut said = String::new();
        self.edit(|selection, drawing| {
            let pictures: Vec<u64> = selection.elements(drawing).filter(|e| is_svg(e)).map(|e| e.id).collect();
            let mut chosen: Vec<u64> = selection.elements(drawing).filter(|e| !is_svg(e)).map(|e| e.id).collect();
            let mut changed = false;
            let mut lost = false;
            for id in pictures {
                let Some(place) = drawing.elements.iter().position(|e| e.id == id) else { continue };
                let old = drawing.elements[place].clone();
                let Some(picture) = &old.picture else { continue };
                let found = match read(picture) {
                    Ok(found) => found,
                    Err(why) => {
                        said = format!("Not converted: {why}");
                        chosen.push(id);
                        continue;
                    }
                };
                lost |= found.approximate || old.crop.is_some();
                let group = next;
                next += 1;
                let mut parts = Vec::new();
                for outline in found.paths {
                    let Some((mut element, rough)) = part(outline, &old) else { continue };
                    lost |= rough;
                    element.id = next;
                    element.seed = next;
                    next += 1;
                    // innermost first
                    element.groups.insert(0, group);
                    element.groups.truncate(crate::doc::MOST_GROUPS);
                    chosen.push(element.id);
                    parts.push(Arc::new(element));
                }
                if parts.is_empty() {
                    said = "Not converted: nothing in it shows".into();
                    chosen.push(id);
                    continue;
                }
                Arc::make_mut(&mut drawing.elements).splice(place..=place, parts);
                changed = true;
            }
            if changed {
                selection.choose(chosen.into_iter());
                crate::links::update(Arc::make_mut(&mut drawing.elements).as_mut_slice());
                if said.is_empty() {
                    said = if lost { "Converted to shapes; some effects were made simpler" } else { "Converted to shapes" }.into();
                }
            }
            changed
        });
        self.next_seed = next;
        if !said.is_empty() {
            self.files.note = said.into();
        }
    }
}
