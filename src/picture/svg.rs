//! SVG pictures: kept as written, drawn at whatever size is asked for. Nothing outside the
//! file is read: an SVG can name files and network shares, and the app is offline.

use std::sync::LazyLock;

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
    if fonts {
        resolvers.font = &*FONTS;
    }
    usvg::Tree::from_data(bytes, &usvg::Options::default(), &resolvers).map_err(|e| format!("the SVG cannot be read: {e}"))
}

/// The size it states, made smaller if a side is over `LARGEST`. No fonts are needed for it.
pub fn size(bytes: &[u8]) -> Result<(u32, u32), String> {
    let size = std::panic::catch_unwind(|| tree(bytes, false).map(|t| t.size())).map_err(|_| "the SVG cannot be read")??;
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
