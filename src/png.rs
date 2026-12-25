//! The drawing as a PNG file: the same paths as on the canvas, drawn on the CPU, on white or
//! nothing, in the stored (light) colours.

use std::collections::HashMap;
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

/// Pictures already decoded, by their id and the side asked for: width, height, pixels.
pub type Decoded = HashMap<(u64, u32), (u32, u32, Blob<u8>)>;

/// The file's bytes, and its width and height. `most`: pixels for each drawing unit, unless
/// the drawing is too big for that.
pub fn write(elements: &[Arc<Element>], area: Option<Rect>, clear: bool, dark: bool, most: f64) -> Result<(Vec<u8>, u16, u16), String> {
    let (bytes, width, height) = pixels(elements, area, clear, dark, most)?;
    // on a background all of it is opaque, so the premultiplied bytes are the plain ones
    let file = encode(&bytes, width.into(), height.into(), clear)?;
    Ok((file, width, height))
}

/// The pixels `write` packs, four bytes each, not premultiplied, and their width and height.
pub fn pixels(elements: &[Arc<Element>], area: Option<Rect>, clear: bool, dark: bool, most: f64) -> Result<(Vec<u8>, u16, u16), String> {
    let (made, cuts, around) = sketched(elements, area, dark)?;
    let (scale, width, height) = size(around.width(), around.height(), most);
    let back = (!clear).then(|| theme::background(dark));
    let mut bytes = draw(&made, &cuts, around, back, scale, width, height, &mut Decoded::new())?;
    if clear {
        unpremultiply(&mut bytes);
    }
    Ok((bytes, width, height))
}

/// The pixels as a PNG file, none of them changed: a byte a pixel and a list of colours when
/// there are no more than 256 of them, else all the channels; packed as small as `png` can.
fn encode(rgba: &[u8], width: u32, height: u32, clear: bool) -> Result<Vec<u8>, String> {
    let failed = |e: ::png::EncodingError| e.to_string();
    let mut file = Vec::new();
    let mut encoder = ::png::Encoder::new(&mut file, width, height);
    encoder.set_depth(::png::BitDepth::Eight);
    encoder.set_compression(::png::Compression::High);
    let data = match indexed(rgba) {
        Some((colors, data)) => {
            encoder.set_color(::png::ColorType::Indexed);
            encoder.set_palette(colors.iter().flat_map(|c| [c[0], c[1], c[2]]).collect::<Vec<u8>>());
            if colors.iter().any(|c| c[3] < 255) {
                encoder.set_trns(colors.iter().map(|c| c[3]).collect::<Vec<u8>>());
            }
            // neighbouring places in the list are not alike: filters only make it bigger
            encoder.set_filter(::png::Filter::NoFilter);
            data
        }
        None if clear => {
            encoder.set_color(::png::ColorType::Rgba);
            rgba.to_vec()
        }
        None => {
            encoder.set_color(::png::ColorType::Rgb);
            rgba.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]).collect()
        }
    };
    let mut writer = encoder.write_header().map_err(failed)?;
    writer.write_image_data(&data).map_err(failed)?;
    writer.finish().map_err(failed)?;
    Ok(file)
}

/// The colours of the pixels and the place of each pixel's colour among them, if 256 will do.
fn indexed(rgba: &[u8]) -> Option<(Vec<[u8; 4]>, Vec<u8>)> {
    let mut colors: Vec<[u8; 4]> = Vec::new();
    let mut places = HashMap::new();
    let mut data = Vec::with_capacity(rgba.len() / 4);
    // most pixels are like the one before
    let mut last: Option<([u8; 4], u8)> = None;
    for pixel in rgba.chunks_exact(4) {
        let color = [pixel[0], pixel[1], pixel[2], pixel[3]];
        let place = match last {
            Some((before, place)) if before == color => place,
            _ => match places.get(&color) {
                Some(&place) => place,
                None => {
                    let place = u8::try_from(colors.len()).ok()?;
                    colors.push(color);
                    places.insert(color, place);
                    place
                }
            },
        };
        last = Some((color, place));
        data.push(place);
    }
    Some((colors, data))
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
    let rgba = draw(&made, &cuts, around, back, scale, width, height, &mut Decoded::new())?;
    Ok(Preview { rgba, width, height, around: [around.width(), around.height()] })
}

/// The premultiplied pixels of `area` as a view shows it, on white, in the stored colours.
pub fn snapshot(elements: &[Arc<Element>], area: Rect, scale: f64, width: u16, height: u16, held: &mut Decoded) -> Result<Vec<u8>, String> {
    let (made, cuts, around) = sketched(elements, Some(area), false)?;
    // what is out of view is left alone: its pictures need not be decoded
    let seen = |e: &shapes::Element| {
        let b = e.bounds();
        b.x0 <= around.x1 && b.x1 >= around.x0 && b.y0 <= around.y1 && b.y1 >= around.y0
    };
    let (made, cuts): (Vec<_>, Vec<_>) = made.into_iter().zip(cuts).filter(|(e, _)| seen(e)).unzip();
    draw(&made, &cuts, around, Some(theme::background(false)), scale, width, height, held)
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
fn draw(made: &[shapes::Element], cuts: &[Option<BezPath>], around: Rect, back: Option<Rgb>, scale: f64, width: u16, height: u16, held: &mut Decoded) -> Result<Vec<u8>, String> {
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
            image(&mut context, picture, place * *frame, element.alpha, element.window, held)?;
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
fn image(context: &mut RenderContext, picture: &Picture, unit: Affine, alpha: f32, part: Rect, held: &mut Decoded) -> Result<(), String> {
    let [a, b, c, d, _, _] = unit.as_coeffs();
    // no more of the picture's pixels than it covers in the file
    let side = a.hypot(b).max(c.hypot(d)).ceil().clamp(1.0, MOST_SIDE) as u32;
    let (w, h, rgba) = match held.get(&(picture.id, side)) {
        Some(done) => done.clone(),
        None => {
            let (w, h, rgba) = picture.pixels(side).map_err(|why| format!("{}: {why}", picture.label()))?;
            let done = (w, h, Blob::from(rgba));
            held.insert((picture.id, side), done.clone());
            done
        }
    };
    let data = ImageData { data: rgba, format: ImageFormat::Rgba8, alpha_type: ImageAlphaType::Alpha, width: w, height: h };
    let brush = ImageBrush { image: ImageSource::from_peniko_image_data(&data), sampler: ImageSampler::default().multiply_alpha(alpha) };
    context.set_transform(unit * Affine::scale_non_uniform(1.0 / f64::from(w), 1.0 / f64::from(h)));
    context.set_paint(PaintType::Image(brush));
    let (w, h) = (f64::from(w), f64::from(h));
    context.fill_rect(&Rect::new(part.x0 * w, part.y0 * h, part.x1 * w, part.y1 * h));
    Ok(())
}
