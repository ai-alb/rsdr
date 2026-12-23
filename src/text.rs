//! Lays text out with the system's fonts and turns its letters into outlines, so text is drawn
//! like any other shape. No `egui` here, so it can be tested on its own.

use std::cell::RefCell;

use parley::{FontContext, FontData, FontFamily, Layout, LayoutContext, LineHeight, PositionedLayoutItem, StyleProperty};
use skrifa::instance::{LocationRef, NormalizedCoord, Size};
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::{FontRef, GlyphId, MetadataProvider as _};
use vello_common::kurbo::{BezPath, Point, Vec2};

use crate::doc::Face;

/// Height of a line, as a share of the text size.
const LINE: f32 = 1.25;

thread_local! {
    /// Reading the system's fonts takes a while, so it is done once.
    static FONTS: RefCell<(FontContext, LayoutContext<()>)> = RefCell::new((FontContext::new(), LayoutContext::new()));
}

/// The fonts asked for, best first. Letters they do not have come from other system fonts.
fn family(face: Face) -> &'static str {
    match face {
        Face::Hand => "'Segoe Print', 'Comic Sans MS', cursive",
        Face::Sans => "'Segoe UI', Arial, sans-serif",
        Face::Serif => "Georgia, 'Times New Roman', serif",
        Face::Code => "Consolas, 'Courier New', monospace",
    }
}

fn layout(text: &str, face: Face, size: f64) -> Layout<()> {
    FONTS.with(|fonts| {
        let (fonts, layouts) = &mut *fonts.borrow_mut();
        let mut builder = layouts.ranged_builder(fonts, text, 1.0, false);
        builder.push_default(StyleProperty::FontFamily(FontFamily::Source(family(face).into())));
        builder.push_default(StyleProperty::FontSize(size as f32));
        builder.push_default(StyleProperty::LineHeight(LineHeight::FontSizeRelative(LINE)));
        let mut layout = builder.build(text);
        layout.break_all_lines(None);
        layout
    })
}

/// Width and height of `text`. Never narrower than a caret, never lower than one line.
pub fn measure(text: &str, face: Face, size: f64) -> Vec2 {
    let layout = layout(text, face, size);
    let lines = text.split('\n').count().max(1);
    Vec2::new(f64::from(layout.full_width()).max(4.0), f64::from(layout.height()).max(lines as f64 * size * f64::from(LINE)))
}

/// The font file `face` resolves to on this computer, and the face's place in it. The editor
/// types with the same font.
pub fn font_of(face: Face) -> Option<FontData> {
    let layout = layout("a", face, 16.0);
    let line = layout.lines().next()?;
    let font = line.items().find_map(|item| match item {
        PositionedLayoutItem::GlyphRun(run) => Some(run.run().font().clone()),
        _ => None,
    });
    font
}

/// Draws one letter into a path, moved to where it belongs. Fonts count upwards, drawings down.
struct Letter<'a> {
    path: &'a mut BezPath,
    at: Point,
}

impl Letter<'_> {
    fn point(&self, x: f32, y: f32) -> Point {
        Point::new(self.at.x + f64::from(x), self.at.y - f64::from(y))
    }
}

impl OutlinePen for Letter<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        let p = self.point(x, y);
        self.path.move_to(p);
    }

    fn line_to(&mut self, x: f32, y: f32) {
        let p = self.point(x, y);
        self.path.line_to(p);
    }

    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        let (c, p) = (self.point(cx, cy), self.point(x, y));
        self.path.quad_to(c, p);
    }

    fn curve_to(&mut self, ax: f32, ay: f32, bx: f32, by: f32, x: f32, y: f32) {
        let (a, b, p) = (self.point(ax, ay), self.point(bx, by), self.point(x, y));
        self.path.curve_to(a, b, p);
    }

    fn close(&mut self) {
        self.path.close_path();
    }
}

/// The outlines of `text`, its top left corner at `origin`. Letters without an outline (spaces,
/// colour emoji) add nothing.
pub fn outline(text: &str, face: Face, size: f64, origin: Point) -> BezPath {
    let mut path = BezPath::new();
    for line in layout(text, face, size).lines() {
        for item in line.items() {
            let PositionedLayoutItem::GlyphRun(glyphs) = item else { continue };
            let run = glyphs.run();
            let font = run.font();
            let Ok(file) = FontRef::from_index(font.data.as_ref(), font.index) else { continue };
            let coords: Vec<NormalizedCoord> = run.normalized_coords().iter().map(|c| NormalizedCoord::from_bits(c.to_bits())).collect();
            let outlines = file.outline_glyphs();
            for glyph in glyphs.positioned_glyphs() {
                let Some(shape) = outlines.get(GlyphId::new(glyph.id)) else { continue };
                let mut pen = Letter { path: &mut path, at: origin + Vec2::new(f64::from(glyph.x), f64::from(glyph.y)) };
                let settings = DrawSettings::unhinted(Size::new(run.font_size()), LocationRef::new(&coords));
                // a letter that cannot be read is left out; the rest of the text still shows
                let _ = shape.draw(settings, &mut pen);
            }
        }
    }
    path
}

#[cfg(test)]
mod tests {
    use super::*;
    use vello_common::kurbo::Shape as _;

    #[test]
    fn letters_lie_in_the_measured_box() {
        for face in [Face::Hand, Face::Sans, Face::Serif, Face::Code] {
            let size = measure("Hi there\nsecond line", face, 40.0);
            assert!(size.y >= 100.0, "{face:?}");
            let path = outline("Hi there\nsecond line", face, 40.0, Point::new(10.0, 20.0));
            // a computer without any font draws nothing
            if font_of(face).is_some() {
                let b = path.bounding_box();
                assert!(b.x0 >= 5.0 && b.y0 >= 15.0 && b.x1 <= 15.0 + size.x && b.y1 <= 30.0 + size.y, "{face:?} {b:?} {size:?}");
                assert!(b.height() > 50.0, "{face:?}");
            }
        }
    }
}
