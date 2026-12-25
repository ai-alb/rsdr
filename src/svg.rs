//! The drawing as an SVG file: the same paths as on the canvas, on white, in the stored (light)
//! colours. Text is outlines, which look the same everywhere, or for Word real text, which is
//! far smaller. Pictures of pixels go inside as PNG or JPEG; an imported SVG stays vectors, as a
//! nested `<svg>`. Word draws all of these, and nothing for an SVG inside `<image>`.

use std::fmt::Write as _;

use vello_common::kurbo::{Affine, BezPath, PathEl, Point, Rect, Shape as _};

use crate::doc::TextAlign;
use crate::doc::{Element, Shape};
use crate::picture::Picture;
use crate::shapes::{Item, Paint, Rgb};
use crate::sketch;
use crate::text;
use crate::theme;

/// White space around the drawing, in drawing units.
pub(crate) const MARGIN: f64 = 16.0;

/// `area`: the box to cut to, else all of it with a margin. `word`: text stays text. `clear`: no
/// white behind the drawing.
pub fn write(elements: &[std::sync::Arc<Element>], area: Option<Rect>, word: bool, clear: bool, dark: bool) -> Result<String, String> {
    let mut made: Vec<_> = elements.iter().map(|e| sketch::element(e)).collect();
    if dark {
        made.iter_mut().for_each(crate::shapes::Element::darken);
    }
    let cuts: Vec<_> = elements.iter().map(|e| crate::frames::cut(elements, e)).collect();
    let seen = made.iter().zip(&cuts).map(|(e, cut)| cut.as_ref().map_or_else(|| e.bounds(), |c| e.bounds().intersect(c.bounding_box())));
    let around = area.or_else(|| seen.reduce(|a, b| a.union(b)).map(|r| r.inflate(MARGIN, MARGIN)));
    let around = around.ok_or("there is nothing to export")?;
    let (w, h) = (number(around.width()), number(around.height()));
    let mut out = format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}\" height=\"{h}\" viewBox=\"0 0 {w} {h}\">\n");
    if !clear {
        let _ = writeln!(out, "<rect width=\"{w}\" height=\"{h}\" fill=\"{}\"/>", hex(theme::background(dark)));
    }
    for (number_of, (source, element)) in elements.iter().zip(&made).enumerate() {
        // from the paths' own coordinates to the page, whose corner is that of `around`
        let place = element.transform(Affine::translate(-around.origin().to_vec2()));
        // web and mail addresses only, as in the app; Word's handling of links is untested
        let link = (!word).then(|| crate::link::target(&source.link)).flatten();
        if let Some(link) = &link {
            let _ = writeln!(out, "<a href=\"{}\">", escaped(link).replace('"', "&quot;"));
        }
        if let Some(mut cut) = cuts[number_of].clone() {
            cut.apply_affine(Affine::translate(-around.origin().to_vec2()));
            let _ = writeln!(out, "<clipPath id=\"cut{number_of}\"><path d=\"{}\"/></clipPath>\n<g clip-path=\"url(#cut{number_of})\">", data(&cut));
        }
        if element.alpha < 1.0 {
            let _ = writeln!(out, "<g opacity=\"{}\">", number(f64::from(element.alpha)));
        }
        if let Some((picture, frame)) = &element.picture {
            image(&mut out, picture, place * *frame, number_of, element.window)?;
        }
        if word && !source.text.is_empty() && (source.shape == Shape::Text || source.shape.is_box() || source.shape.is_line()) {
            // drawn without its text, which follows as text; the same seed gives the same wobble
            if source.shape != Shape::Text {
                let mut bare = sketch::without_letters(source);
                if dark {
                    bare.darken();
                }
                let place = bare.transform(Affine::translate(-around.origin().to_vec2()));
                for item in bare.items() {
                    path(&mut out, item, place);
                }
            }
            let ink = theme::shown(source.ink(), source.ink_role(), dark);
            words(&mut out, source, Affine::translate(-around.origin().to_vec2()) * source.turn(), ink);
        } else {
            for item in element.items() {
                path(&mut out, item, place);
            }
        }
        if element.alpha < 1.0 {
            out.push_str("</g>\n");
        }
        if cuts[number_of].is_some() {
            out.push_str("</g>\n");
        }
        if link.is_some() {
            out.push_str("</a>\n");
        }
    }
    out.push_str("</svg>\n");
    Ok(out)
}

/// Three decimals are finer than anything seen, and keep the file small.
fn number(v: f64) -> String {
    let text = format!("{v:.3}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text == "-0" { "0".into() } else { text.into() }
}

fn hex([r, g, b]: Rgb) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}

fn data(path: &BezPath) -> String {
    let at = |p: Point| format!("{} {}", number(p.x), number(p.y));
    let mut d = String::new();
    for step in path.elements() {
        let _ = match *step {
            PathEl::MoveTo(p) => write!(d, "M{}", at(p)),
            PathEl::LineTo(p) => write!(d, "L{}", at(p)),
            PathEl::QuadTo(a, p) => write!(d, "Q{} {}", at(a), at(p)),
            PathEl::CurveTo(a, b, p) => write!(d, "C{} {} {}", at(a), at(b), at(p)),
            PathEl::ClosePath => write!(d, "Z"),
        };
    }
    d
}

fn path(out: &mut String, item: &Item, place: Affine) {
    if item.path.elements().is_empty() {
        return;
    }
    let mut placed = item.path.clone();
    placed.apply_affine(place);
    let (d, color) = (data(&placed), hex(item.color));
    let _ = match item.paint {
        Paint::Fill | Paint::Solid | Paint::Paper | Paint::Shade | Paint::Label(_) => writeln!(out, "<path d=\"{d}\" fill=\"{color}\"/>"),
        // round ends and joins, as the canvas draws them
        Paint::Stroke(width) => writeln!(out, "<path d=\"{d}\" fill=\"none\" stroke=\"{color}\" stroke-width=\"{}\" stroke-linecap=\"round\" stroke-linejoin=\"round\"/>", number(width)),
    };
}

/// The element's text, one `<text>` for each line. `place`: from its upright form to the page.
fn words(out: &mut String, e: &Element, place: Affine, ink: Rgb) {
    let (face, size) = (e.style.face, crate::label::size(e));
    // a label wraps inside its shape; a text takes the box of its letters
    let label = e.shape != Shape::Text;
    let (lines, height) = text::lines(&e.text, face, size, if label { Some(crate::label::room(e)) } else { e.wrap });
    let (corner, width) = if label { (crate::label::corner(e, height), crate::label::room(e)) } else { (e.rect().origin(), e.rect().width()) };
    let part = e.style.align.part(e.shape);
    let at = Point::new(corner.x + width * part, corner.y);
    let anchor = match e.style.align.on(e.shape) {
        TextAlign::Right => " text-anchor=\"end\"",
        TextAlign::Centre => " text-anchor=\"middle\"",
        _ => "",
    };
    let [a, b, c, d, x, y] = place.as_coeffs();
    let _ = writeln!(out, "<g transform=\"matrix({a:.9} {b:.9} {c:.9} {d:.9} {} {})\" font-family=\"{}\" font-size=\"{}\" fill=\"{}\"{}>", number(x), number(y), escaped(text::name(face)), number(size), hex(ink), anchor);
    for (line, baseline) in lines {
        let _ = writeln!(out, "<text x=\"{}\" y=\"{}\" xml:space=\"preserve\">{}</text>", number(at.x), number(at.y + baseline), escaped(&line));
    }
    out.push_str("</g>\n");
}

/// `text` as it may stand in the file: marks made safe, characters XML forbids left out.
fn escaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\t' => out.push_str("    "),
            c if c < ' ' || c == '\u{fffe}' || c == '\u{ffff}' => {}
            c => out.push(c),
        }
    }
    out
}

/// `unit`: from the unit square to the page.
fn image(out: &mut String, picture: &Picture, unit: Affine, number_of: usize, part: vello_common::kurbo::Rect) -> Result<(), String> {
    let (w, h) = (f64::from(picture.width), f64::from(picture.height));
    let whole = vello_common::kurbo::Rect::new(0.0, 0.0, 1.0, 1.0);
    if part != whole && picture.kind() != "SVG" {
        let cut = Picture::new(picture.cut([part.x0, part.y0, part.x1, part.y1])?)?;
        let unit = unit * Affine::translate((part.x0, part.y0)) * Affine::scale_non_uniform(part.width(), part.height());
        return image(out, &cut, unit, number_of, whole);
    }
    let [a, b, c, d, e, f] = (unit * Affine::scale_non_uniform(1.0 / w, 1.0 / h)).as_coeffs();
    // the four factors are tiny for a large picture: more decimals than for a point
    let matrix = format!("matrix({a:.9} {b:.9} {c:.9} {d:.9} {} {})", number(e), number(f));
    if part != vello_common::kurbo::Rect::new(0.0, 0.0, 1.0, 1.0) {
        // an inner frame shows only what is inside it
        let (x, y) = (number(part.x0 * w), number(part.y0 * h));
        let (wide, high) = (number(part.width() * w), number(part.height() * h));
        let _ = write!(out, "<g transform=\"{matrix}\"><svg x=\"{x}\" y=\"{y}\" width=\"{wide}\" height=\"{high}\" viewBox=\"{x} {y} {wide} {high}\" preserveAspectRatio=\"none\">");
        let flat = Affine::scale_non_uniform(w, h);
        image(out, picture, flat, number_of, vello_common::kurbo::Rect::new(0.0, 0.0, 1.0, 1.0))?;
        out.push_str("</svg></g>\n");
        return Ok(());
    }
    if let Some(vectors) = picture.as_vectors(&format!("p{number_of}-")) {
        let _ = writeln!(out, "<g transform=\"{matrix}\">{}</g>", vectors?);
        return Ok(());
    }
    let (kind, bytes) = picture.for_export()?;
    let _ = write!(out, "<image width=\"{w}\" height=\"{h}\" preserveAspectRatio=\"none\" transform=\"{matrix}\" href=\"data:image/{kind};base64,");
    base64(out, &bytes);
    out.push_str("\"/>\n");
    Ok(())
}

fn base64(out: &mut String, bytes: &[u8]) {
    const SET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    out.reserve(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let byte = |i: usize| u32::from(chunk.get(i).copied().unwrap_or(0));
        let three = byte(0) << 16 | byte(1) << 8 | byte(2);
        for i in 0..4 {
            // a short last group is padded
            out.push(if i <= chunk.len() { char::from(SET[(three >> (18 - 6 * i) & 63) as usize]) } else { '=' });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_made_safe() {
        assert_eq!(escaped("a<b & c>\u{1}"), "a&lt;b &amp; c&gt;");
    }

    #[test]
    fn base64_pads() {
        let mut out = String::new();
        base64(&mut out, b"Ma");
        assert_eq!(out, "TWE=");
    }

    #[test]
    fn numbers_are_short() {
        assert_eq!((number(10.0), number(-0.0001), number(1.5)), ("10".into(), "0".into(), "1.5".into()));
    }
}
