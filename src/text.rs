//! Lays text out with the system's fonts and turns its letters into outlines, so text is drawn
//! like any other shape. No `egui` here, so it can be tested on its own.

use std::borrow::Cow;
use std::cell::RefCell;

use parley::{FontContext, FontData, FontFamily, FontFamilyName, GenericFamily, Layout, LayoutContext, LineHeight, OverflowWrap, PositionedLayoutItem, StyleProperty};
use skrifa::instance::{LocationRef, NormalizedCoord, Size};
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::{FontRef, GlyphId, MetadataProvider as _};
use vello_common::kurbo::{BezPath, Point, Vec2};

use crate::doc::Face;
use crate::fonts;

/// Height of a line, as a share of the text size.
const LINE: f32 = 1.25;

thread_local! {
    /// Reading the system's fonts takes a while, so it is done once.
    static FONTS: RefCell<(FontContext, LayoutContext<()>)> = RefCell::new((FontContext::new(), LayoutContext::new()));
}

/// The fonts asked for, best first. Letters they do not have come from other system fonts.
fn family(face: Face) -> FontFamily<'static> {
    let list = match face {
        Face::Hand => "'Segoe Print', 'Comic Sans MS', cursive",
        Face::Sans => "'Segoe UI', Arial, sans-serif",
        Face::Serif => "Georgia, 'Times New Roman', serif",
        Face::Code => "Consolas, 'Courier New', monospace",
        // by name, not as a list to parse: a name may hold quotes or commas
        Face::Named(key) => {
            let names = vec![FontFamilyName::named(fonts::family_of(key)), FontFamilyName::named("Segoe UI"), FontFamilyName::Generic(GenericFamily::SansSerif)];
            return FontFamily::List(Cow::Owned(names));
        }
    };
    FontFamily::Source(list.into())
}

/// `wrap`: the widest a line may be; `None`: lines end only where typed.
fn layout(text: &str, face: Face, size: f64, wrap: Option<f64>) -> Layout<()> {
    build(text, face, size, wrap, if wrap.is_some() { OverflowWrap::Anywhere } else { OverflowWrap::Normal })
}

/// `long`: what happens to a word wider than a line.
fn build(text: &str, face: Face, size: f64, wrap: Option<f64>, long: OverflowWrap) -> Layout<()> {
    FONTS.with(|fonts| {
        let (fonts, layouts) = &mut *fonts.borrow_mut();
        let mut builder = layouts.ranged_builder(fonts, text, 1.0, false);
        builder.push_default(StyleProperty::FontFamily(family(face)));
        builder.push_default(StyleProperty::FontSize(size as f32));
        builder.push_default(StyleProperty::LineHeight(LineHeight::FontSizeRelative(LINE)));
        builder.push_default(StyleProperty::OverflowWrap(long));
        let mut layout = builder.build(text);
        layout.break_all_lines(wrap.map(|w| w as f32));
        layout
    })
}

/// Width and height of `text`. Never narrower than a caret, never lower than one line.
pub fn measure(text: &str, face: Face, size: f64) -> Vec2 {
    let layout = layout(text, face, size, None);
    let lines = text.split('\n').count().max(1);
    Vec2::new(f64::from(layout.full_width()).max(4.0), f64::from(layout.height()).max(lines as f64 * size * f64::from(LINE)))
}

/// The font file `face` resolves to on this computer, and the face's place in it. The editor
/// types with the same font.
pub fn font_of(face: Face) -> Option<FontData> {
    let layout = layout("a", face, 16.0, None);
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

/// The one font name to write into a file that another program reads.
pub fn name(face: Face) -> &'static str {
    match face {
        Face::Hand => "Segoe Print",
        Face::Sans => "Segoe UI",
        Face::Serif => "Georgia",
        Face::Code => "Consolas",
        Face::Named(key) => fonts::family_of(key),
    }
}

/// The lines of `text` (wrapped to `wrap`), each with how far its baseline lies under the top,
/// and the height of them all. Where the canvas draws them, for writing them out as text.
pub fn lines(text: &str, face: Face, size: f64, wrap: Option<f64>) -> (Vec<(String, f64)>, f64) {
    let layout = layout(text, face, size, wrap);
    let lines = layout.lines().map(|line| (text[line.text_range()].trim_end().to_string(), f64::from(line.metrics().baseline))).collect();
    (lines, f64::from(layout.height()))
}

/// Height of `text` wrapped to `width`. Never lower than the lines typed.
pub fn wrapped_height(text: &str, face: Face, size: f64, width: f64) -> f64 {
    let lines = text.split('\n').count().max(1);
    f64::from(layout(text, face, size, Some(width)).height()).max(lines as f64 * size * f64::from(LINE))
}

/// `text` with line ends put in where it is wider than `width`. Typed line ends stay; a word
/// wider than a line is cut.
pub fn wrap(text: &str, face: Face, size: f64, width: f64) -> String {
    let mut out: Vec<&str> = Vec::new();
    for paragraph in text.split('\n') {
        let before = out.len();
        let layout = build(paragraph, face, size, Some(width), OverflowWrap::Anywhere);
        out.extend(layout.lines().map(|line| paragraph[line.text_range()].trim_end()));
        // an empty line stays one
        if out.len() == before {
            out.push("");
        }
    }
    out.join("\n")
}

/// The outlines of `text`, its top left corner at `origin`. Letters without an outline (spaces,
/// colour emoji) add nothing. `part` of the room a short line leaves is put on its left.
pub fn outline(text: &str, face: Face, size: f64, origin: Point, part: f64) -> BezPath {
    let layout = layout(text, face, size, None);
    letters(&layout, origin, f64::from(layout.full_width()), part)
}

/// The same for `text` wrapped to `width`; `corner` gives the top left of a block of a height.
pub fn outline_wrapped(text: &str, face: Face, size: f64, width: f64, part: f64, corner: impl FnOnce(f64) -> Point) -> BezPath {
    let layout = layout(text, face, size, Some(width));
    letters(&layout, corner(f64::from(layout.height())), width, part)
}

/// `width`: the room the lines stand in.
fn letters(layout: &Layout<()>, origin: Point, width: f64, part: f64) -> BezPath {
    let mut path = BezPath::new();
    for line in layout.lines() {
        let metrics = line.metrics();
        // spaces at the end of a line do not count towards where it stands
        let shift = (width - f64::from(metrics.advance - metrics.hanging_advance)) * part;
        let origin = origin + Vec2::new(shift, 0.0);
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
    fn a_label_wraps_and_is_centred() {
        let (centre, width) = (Point::new(100.0, 100.0), 120.0);
        let text = "one two three four";
        assert!(wrapped_height(text, Face::Sans, 20.0, width) >= 50.0);
        if font_of(Face::Sans).is_some() {
            let b = outline_wrapped(text, Face::Sans, 20.0, width, 0.5, |height| centre - Vec2::new(width, height) / 2.0).bounding_box();
            assert!(b.x0 >= 38.0 && b.x1 <= 162.0 && (b.center().x - 100.0).abs() < 8.0 && (b.center().y - 100.0).abs() < 12.0, "{b:?}");
        }
    }

    #[test]
    fn letters_lie_in_the_measured_box() {
        for face in [Face::Hand, Face::Sans, Face::Serif, Face::Code] {
            let size = measure("Hi there\nsecond line", face, 40.0);
            assert!(size.y >= 100.0, "{face:?}");
            let path = outline("Hi there\nsecond line", face, 40.0, Point::new(10.0, 20.0), 0.0);
            // a computer without any font draws nothing
            if font_of(face).is_some() {
                let b = path.bounding_box();
                assert!(b.x0 >= 5.0 && b.y0 >= 15.0 && b.x1 <= 15.0 + size.x && b.y1 <= 30.0 + size.y, "{face:?} {b:?} {size:?}");
                assert!(b.height() > 50.0, "{face:?}");
            }
        }
    }
}
