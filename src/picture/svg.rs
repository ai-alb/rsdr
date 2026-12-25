//! SVG pictures: kept as written, drawn at whatever size is asked for. Nothing outside the
//! file is read: an SVG can name files and network shares, and the app is offline.

use std::io::Cursor;
use std::sync::LazyLock;

use image::ImageReader;
use resvg::{tiny_skia, usvg};

/// The longest side of a copy, and of the size an SVG is taken to have.
pub const LARGEST: u32 = 4096;
/// How far into a file the root tag is looked for: comments and a document type may come first.
const SNIFF: usize = 64 * 1024;

/// The system's fonts, loaded when the first SVG with text is drawn.
static FONTS: LazyLock<usvg::FontdbResolver> = LazyLock::new(usvg::FontdbResolver::system);

/// Whether a file that starts like this may be XML, so is worth reading whole.
pub fn may_be(start: &[u8]) -> bool {
    start.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(start).trim_ascii_start().starts_with(b"<")
}

pub fn is_svg(bytes: &[u8]) -> bool {
    may_be(bytes) && bytes[..bytes.len().min(SNIFF)].windows(4).any(|w| w == b"<svg")
}

fn tree(bytes: &[u8], fonts: bool) -> Result<usvg::Tree, String> {
    let mut resolvers = usvg::Resolvers::default();
    resolvers.image_href.resolve_string = Box::new(|_, _, _| None);
    // a few bytes of header can ask for any amount of memory at the first draw
    let plain = usvg::ImageHrefResolver::default_data_resolver();
    resolvers.image_href.resolve_data = Box::new(move |mime, data, options, nested| {
        let kind = plain(mime, data, options, nested)?;
        let raster = match &kind {
            usvg::ImageKind::JPEG(data) | usvg::ImageKind::PNG(data) | usvg::ImageKind::GIF(data) | usvg::ImageKind::WEBP(data) => Some(data.clone()),
            _ => None,
        };
        raster.map_or(true, |data| fits_memory(&data)).then_some(kind)
    });
    if fonts {
        resolvers.font = &*FONTS;
    }
    usvg::Tree::from_data(bytes, &usvg::Options::default(), &resolvers).map_err(|e| format!("the SVG cannot be read: {e}"))
}

/// Whether a picture held by an SVG states no more pixels than one on its own may have.
fn fits_memory(bytes: &[u8]) -> bool {
    let size = ImageReader::new(Cursor::new(bytes)).with_guessed_format().ok().and_then(|reader| reader.into_dimensions().ok());
    size.is_some_and(|(w, h)| u64::from(w) * u64::from(h) <= super::MOST_PIXELS)
}

/// The parsed file, with its text as outlines.
pub fn parsed(bytes: &[u8]) -> Result<usvg::Tree, String> {
    tree(bytes, true)
}

/// The size it states, made smaller if a side is over `LARGEST`. No fonts are needed for it.
pub fn size(bytes: &[u8]) -> Result<(u32, u32), String> {
    let size = crate::picture::caught(|| tree(bytes, false).map(|t| t.size())).map_err(|_| "the SVG cannot be read")??;
    let (w, h) = (f64::from(size.width()), f64::from(size.height()));
    let scale = (f64::from(LARGEST) / w.max(h)).min(1.0);
    let side = |v: f64| (v * scale).round().clamp(1.0, f64::from(LARGEST)) as u32;
    Ok((side(w), side(h)))
}

/// Pixels with the longest side `long`, four bytes each, not premultiplied. `width` and
/// `height`: what `size` gave.
pub fn pixels(bytes: &[u8], width: u32, height: u32, long: u32) -> Result<(u32, u32, Vec<u8>), String> {
    let tree = tree(bytes, true)?;
    let scale = f64::from(long.clamp(1, LARGEST)) / f64::from(width.max(height));
    let side = |v: u32| (f64::from(v) * scale).round().clamp(1.0, f64::from(LARGEST)) as u32;
    let (w, h) = (side(width), side(height));
    let mut pixmap = tiny_skia::Pixmap::new(w, h).ok_or("the SVG cannot be drawn")?;
    let fit = tiny_skia::Transform::from_scale(w as f32 / tree.size().width(), h as f32 / tree.size().height());
    resvg::render(&tree, fit, &mut pixmap.as_mut());
    let rgba = pixmap.pixels().iter().flat_map(|p| {
        let c = p.demultiply();
        [c.red(), c.green(), c.blue(), c.alpha()]
    });
    Ok((w, h, rgba.collect()))
}

/// The SVG as an `<svg>` element to nest in another, `width` by `height`, still vectors. It is
/// written afresh from what is drawn: text as outlines, styles on the elements, nothing that
/// names a file. `prefix` goes before every id, so that nested ones cannot clash.
pub fn nested(bytes: &[u8], width: u32, height: u32, prefix: &str) -> Result<String, String> {
    element(bytes, &width.to_string(), &height.to_string(), prefix, 0)
}

/// `nested`, `depth` SVGs down from the picture.
fn element(bytes: &[u8], width: &str, height: &str, prefix: &str, depth: u8) -> Result<String, String> {
    let write = || {
        let tree = tree(bytes, true)?;
        let options = usvg::WriteOptions {
            id_prefix: Some(prefix.to_owned()),
            // small files, and still fine for an SVG drawn a few units wide
            coordinates_precision: 4,
            indent: usvg::Indent::None,
            ..Default::default()
        };
        Ok::<_, String>((tree.size(), tree.to_string(&options)))
    };
    let (size, written) = crate::picture::caught(write).map_err(|_| "the SVG cannot be written")??;
    let inner = unpack(inside_root(&written).ok_or("the SVG cannot be written")?, prefix, depth);
    let xlink = if inner.contains("xlink:") { " xmlns:xlink=\"http://www.w3.org/1999/xlink\"" } else { "" };
    Ok(format!("<svg{xlink} width=\"{width}\" height=\"{height}\" viewBox=\"0 0 {} {}\" preserveAspectRatio=\"none\">{inner}</svg>", size.width(), size.height()))
}

/// SVGs inside this many others stay as `usvg` writes them.
const MOST_DEEP: u8 = 4;

/// `usvg` writes an SVG inside an SVG as an `<image>` holding the whole file, which Word shows
/// blank. Put each one in as an `<svg>` element instead, its ids under a prefix of its own.
fn unpack(written: &str, prefix: &str, depth: u8) -> String {
    let mut out = String::with_capacity(written.len());
    let mut rest = written;
    let mut number = 0;
    while let Some(start) = rest.find("<image ") {
        // neither base64 nor the other attributes hold a `>`
        let Some(length) = rest[start..].find('>') else { break };
        let end = start + length + 1;
        let tag = &rest[start..end];
        out.push_str(&rest[..start]);
        number += 1;
        match unpacked(tag, &format!("{prefix}n{number}-"), depth) {
            Some(svg) => out.push_str(&svg),
            None => out.push_str(tag),
        }
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

/// The `<svg>` for one `<image>` tag, if it holds an SVG that can be written.
fn unpacked(tag: &str, prefix: &str, depth: u8) -> Option<String> {
    if depth >= MOST_DEEP || !tag.ends_with("/>") {
        return None;
    }
    let data = value(tag, "data:image/svg+xml;base64,")?;
    if value(tag, " visibility=\"") == Some("hidden") {
        return Some(String::new());
    }
    let bytes = crate::format::unbase64(data.trim())?;
    element(&bytes, value(tag, " width=\"")?, value(tag, " height=\"")?, prefix, depth + 1).ok()
}

/// What follows `name` in a tag, up to the closing quote.
fn value<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    tag.split_once(name)?.1.split_once('"').map(|(value, _)| value)
}

/// What stands between the root tags of a written file.
fn inside_root(written: &str) -> Option<&str> {
    let (root, rest) = written.trim_end().split_once('>')?;
    if root.ends_with('/') {
        return Some("");
    }
    rest.strip_suffix("</svg>")
}
