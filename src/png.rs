//! The drawing as a PNG file: the same paths as on the canvas, drawn on the CPU, on white or
//! nothing, in the stored (light) colours.

use std::io::Cursor;
use std::sync::Arc;

use vello_common::kurbo::{Affine, BezPath, Rect, Shape as _, Stroke};
use vello_common::paint::{ImageSource, PaintType};
use vello_common::peniko::color::{AlphaColor, Srgb};
use vello_common::peniko::{Blob, ImageAlphaType, ImageBrush, ImageData, ImageFormat, ImageSampler};
use vello_common::pixmap::Pixmap;
use vello_cpu::{RenderContext, Resources};

use crate::doc::Element;
use crate::picture::Picture;
use crate::shapes::{self, Paint, Rgb};
use crate::sketch;
use crate::svg::MARGIN;
use crate::theme;

/// Neither side of the file is longer than this, and the whole holds no more than `MOST_AREA`
/// pixels (four bytes each in memory).
const MOST_SIDE: f64 = 16384.0;
const MOST_AREA: f64 = 64.0e6;

/// The file's bytes, and its width and height. `most`: pixels for each drawing unit, unless
/// the drawing is too big for that.
pub fn write(elements: &[Arc<Element>], area: Option<Rect>, clear: bool, dark: bool, most: f64) -> Result<(Vec<u8>, u16, u16), String> {
    let (made, cuts, around) = sketched(elements, area, dark)?;
    let (scale, width, height) = size(around.width(), around.height(), most);
    let back = (!clear).then(|| theme::background(dark));
    let mut bytes = draw(&made, &cuts, around, back, scale, width, height)?;
    if clear {
        unpremultiply(&mut bytes);
    }
    // on a background all of it is opaque, so the premultiplied bytes are the plain ones
    let rgba = image::RgbaImage::from_raw(width.into(), height.into(), bytes).ok_or("the picture could not be made")?;
    let rgba = image::DynamicImage::ImageRgba8(rgba);
    let made = if clear { rgba } else { rgba.into_rgb8().into() };
    let mut file = Cursor::new(Vec::new());
    made.write_to(&mut file, image::ImageFormat::Png).map_err(|e| e.to_string())?;
    Ok((file.into_inner(), width, height))
}

/// A small drawing of what `write` would make, for the export window.
pub struct Preview {
    /// Premultiplied pixels.
    pub rgba: Vec<u8>,
    pub width: u16,
    pub height: u16,
    /// Width and height of what is exported, in drawing units.
    pub around: [f64; 2],
}

/// The drawing fitted into `wide` by `high` pixels, never more than twice its own size.
pub fn preview(elements: &[Arc<Element>], area: Option<Rect>, clear: bool, dark: bool, wide: f64, high: f64) -> Result<Preview, String> {
    let (made, cuts, around) = sketched(elements, area, dark)?;
    let most = (wide / around.width()).min(high / around.height()).min(2.0);
    let (scale, width, height) = size(around.width(), around.height(), most);
    let back = (!clear).then(|| theme::background(dark));
    let rgba = draw(&made, &cuts, around, back, scale, width, height)?;
    Ok(Preview { rgba, width, height, around: [around.width(), around.height()] })
}

/// The premultiplied pixels of `area` as a view shows it, on white, in the stored colours.
pub fn snapshot(elements: &[Arc<Element>], area: Rect, scale: f64, width: u16, height: u16) -> Result<Vec<u8>, String> {
    let (made, cuts, around) = sketched(elements, Some(area), false)?;
    // what is out of view is left alone: its pictures need not be decoded
    let seen = |e: &shapes::Element| {
        let b = e.bounds();
        b.x0 <= around.x1 && b.x1 >= around.x0 && b.y0 <= around.y1 && b.y1 >= around.y0
    };
    let (made, cuts): (Vec<_>, Vec<_>) = made.into_iter().zip(cuts).filter(|(e, _)| seen(e)).unzip();
    draw(&made, &cuts, around, Some(theme::background(false)), scale, width, height)
}

/// The width and height of the file `write` makes for a drawing of `around` units.
pub fn size_of(around: [f64; 2], most: f64) -> (u16, u16) {
    let (_, width, height) = size(around[0], around[1], most);
    (width, height)
}

/// The paths of the elements, and the box drawn: `area`, else that of the drawing with its margin.
fn sketched(elements: &[Arc<Element>], area: Option<Rect>, dark: bool) -> Result<(Vec<shapes::Element>, Vec<Option<BezPath>>, Rect), String> {
    let mut made: Vec<_> = elements.iter().map(|e| sketch::element(e)).collect();
    if dark {
        made.iter_mut().for_each(shapes::Element::darken);
    }
    let cuts: Vec<_> = elements.iter().map(|e| crate::frames::cut(elements, e)).collect();
    let seen = made.iter().zip(&cuts).map(|(e, cut)| cut.as_ref().map_or_else(|| e.bounds(), |c| e.bounds().intersect(c.bounding_box())));
    let around = area.or_else(|| seen.reduce(|a, b| a.union(b)).map(|r| r.inflate(MARGIN, MARGIN)));
    let around = around.ok_or("there is nothing to export")?;
    Ok((made, cuts, around))
}

/// The premultiplied pixels of the drawing.
fn draw(made: &[shapes::Element], cuts: &[Option<BezPath>], around: Rect, back: Option<Rgb>, scale: f64, width: u16, height: u16) -> Result<Vec<u8>, String> {
    let view = Affine::scale(scale) * Affine::translate(-around.origin().to_vec2());
    let mut context = RenderContext::new(width, height);
    if let Some(back) = back {
        context.set_paint(color(back, 1.0));
        context.fill_rect(&Rect::new(0.0, 0.0, f64::from(width), f64::from(height)));
    }
    for (element, cut) in made.iter().zip(cuts) {
        if let Some(path) = cut {
            context.set_transform(view);
            context.push_clip_layer(path);
        }
        let place = element.transform(view);
        if let Some((picture, frame)) = &element.picture {
            image(&mut context, picture, place * *frame, element.alpha, element.window)?;
        }
        context.set_transform(place);
        for item in element.items() {
            context.set_paint(color(item.color, element.alpha));
            match item.paint {
                Paint::Fill | Paint::Solid | Paint::Paper | Paint::Shade | Paint::Label(_) => context.fill_path(&item.path),
                Paint::Stroke(line) => {
                    context.set_stroke(Stroke::new(line));
                    context.stroke_path(&item.path);
                }
            }
        }
        if cut.is_some() {
            context.pop_layer();
        }
    }
    let mut pixels = Pixmap::new(width, height);
    context.flush();
    context.render(&mut pixels, &mut Resources::new());

    Ok(pixels.data_as_u8_slice().to_vec())
}

/// Colours that were multiplied by their alpha, as PNG wants them: not.
fn unpremultiply(rgba: &mut [u8]) {
    for pixel in rgba.chunks_exact_mut(4) {
        let alpha = u32::from(pixel[3]);
        if alpha > 0 && alpha < 255 {
            for c in &mut pixel[..3] {
                *c = ((u32::from(*c) * 255 + alpha / 2) / alpha).min(255) as u8;
            }
        }
    }
}

/// The scale to draw at, and the file's width and height, for a drawing of `w` by `h` units.
fn size(w: f64, h: f64, most: f64) -> (f64, u16, u16) {
    let scale = most.min(MOST_SIDE / w).min(MOST_SIDE / h).min((MOST_AREA / (w * h)).sqrt());
    let side = |v: f64| (v * scale).ceil().clamp(1.0, MOST_SIDE) as u16;
    (scale, side(w), side(h))
}

fn color([r, g, b]: Rgb, alpha: f32) -> AlphaColor<Srgb> {
    AlphaColor::from_rgb8(r, g, b).multiply_alpha(alpha)
}

/// `unit`: from the unit square to the file's pixels.
fn image(context: &mut RenderContext, picture: &Picture, unit: Affine, alpha: f32, part: Rect) -> Result<(), String> {
    let [a, b, c, d, _, _] = unit.as_coeffs();
    // no more of the picture's pixels than it covers in the file
    let side = a.hypot(b).max(c.hypot(d)).ceil().clamp(1.0, MOST_SIDE) as u32;
    let (w, h, rgba) = picture.pixels(side)?;
    let data = ImageData { data: Blob::from(rgba), format: ImageFormat::Rgba8, alpha_type: ImageAlphaType::Alpha, width: w, height: h };
    let brush = ImageBrush { image: ImageSource::from_peniko_image_data(&data), sampler: ImageSampler::default().multiply_alpha(alpha) };
    context.set_transform(unit * Affine::scale_non_uniform(1.0 / f64::from(w), 1.0 / f64::from(h)));
    context.set_paint(PaintType::Image(brush));
    let (w, h) = (f64::from(w), f64::from(h));
    context.fill_rect(&Rect::new(part.x0 * w, part.y0 * h, part.x1 * w, part.y1 * h));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn huge_drawings_are_drawn_smaller() {
        assert_eq!(size(100.0, 50.0, 2.0), (2.0, 200, 100));
        let (scale, w, h) = size(100_000.0, 100.0, 2.0);
        assert!(scale < 0.2 && w == 16384 && h == 17, "{scale} {w} {h}");
        let (_, w, h) = size(8000.0, 8000.0, 2.0);
        assert!(f64::from(w) * f64::from(h) <= MOST_AREA + 1.0e5);
    }
}
