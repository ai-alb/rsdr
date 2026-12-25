//! Re-encoding a picture as JPEG XL as it comes in. The original bytes are dropped, so every
//! result is read back first; on any doubt the picture stays as it was.

use std::sync::OnceLock;

use image::{DynamicImage, ImageBuffer, ImageDecoder, ImageFormat};
use jxl_encoder::{ImageMetadata, Limits, LosslessConfig, LossyConfig, PixelLayout};
use moxcms::{ColorProfile, Layout, TransformOptions};

use super::{jxl, moving, Picture, THREAD};

/// What a drawing does with the pictures that are added to it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Jxl {
    #[default]
    Original,
    /// Visually lossless; a JPEG is repacked without loss.
    Lossy,
    Lossless,
}

impl Jxl {
    pub fn code(self) -> u8 {
        match self {
            Self::Original => 0,
            Self::Lossy => 1,
            Self::Lossless => 2,
        }
    }

    pub fn from_code(code: u8) -> Self {
        match code {
            1 => Self::Lossy,
            2 => Self::Lossless,
            _ => Self::Original,
        }
    }
}

/// Why a picture is kept when the encoder panics.
pub const CRASHED: &str = "the encoder crashed";
/// Butteraugli distance of the lossy mode.
const DISTANCE: f32 = 1.0;
/// The encoder needs many times the picture's size in memory: past this it refuses, and the
/// picture stays as it was.
const MOST_MEMORY: u64 = 8 * 1024 * 1024 * 1024;

/// `picture` as JPEG XL if the mode asks for it and that is smaller, and the bytes saved.
pub fn applied(picture: Picture, mode: Jxl) -> (Picture, usize) {
    match smaller(&picture, mode, &mut 0) {
        Ok(new) => new,
        Err(_) => (picture, 0),
    }
}

/// The smaller JPEG XL picture and the bytes it saves, or why the picture is kept as it is.
/// `would`: set to the size of the JXL when that is why it is kept.
pub fn smaller(picture: &Picture, mode: Jxl, would: &mut usize) -> Result<(Picture, usize), &'static str> {
    // the encoder is young: a panic in it leaves the picture as it was
    let run = || -> Result<Vec<u8>, &'static str> {
        let pool = pool().ok_or("the encoder could not start")?;
        pool.install(|| encoded(&picture.bytes, mode, would))
    };
    let bytes = crate::picture::caught(std::panic::AssertUnwindSafe(run)).map_err(|_| CRASHED)??;
    let mut new = Picture::new(bytes).map_err(|_| "the result could not be shown")?;
    if (new.width, new.height) != (picture.width, picture.height) {
        return Err("the result had another size");
    }
    let saved = picture.bytes.len() - new.bytes.len();
    if let Some(origin) = &picture.origin {
        new = new.from_file(origin.clone());
    }
    Ok((new, saved))
}

/// The encoder's threads, named like a picture thread so a caught panic stays silent.
fn pool() -> Option<&'static rayon::ThreadPool> {
    static POOL: OnceLock<Option<rayon::ThreadPool>> = OnceLock::new();
    POOL.get_or_init(|| rayon::ThreadPoolBuilder::new().thread_name(|_| THREAD.into()).build().ok()).as_ref()
}

/// The JPEG XL bytes, only if they are good and smaller. SVG, AVIF, JXL and animated PNG or
/// WebP are never touched. A GIF is always converted without loss (it has few colours); an
/// animated one becomes WebP if that is smaller than JXL.
fn encoded(bytes: &[u8], mode: Jxl, would: &mut usize) -> Result<Vec<u8>, &'static str> {
    const MOVES: &str = "animation, only one frame would be left";
    if mode == Jxl::Original {
        return Err("originals are kept");
    }
    if super::svg::is_svg(bytes) {
        return Err("SVG, it would stop being vectors");
    }
    if super::avif::is_avif(bytes) {
        return Err("AVIF, already compact");
    }
    if super::jxl::is_jxl(bytes) {
        return Err("already JXL");
    }
    match image::guess_format(bytes) {
        Ok(ImageFormat::Jpeg) => repacked(bytes, would),
        Ok(ImageFormat::Png) if animated_png(bytes) => Err(MOVES),
        Ok(ImageFormat::WebP) if animated_webp(bytes) => Err("animated WebP, left as it is"),
        Ok(ImageFormat::Png | ImageFormat::WebP) => from_pixels(bytes, mode, would),
        Ok(ImageFormat::Gif) => match moving::from_gif(bytes, &Limits::new().with_max_memory_bytes(MOST_MEMORY), would)? {
            Some(out) => Ok(out),
            None => from_pixels(bytes, Jxl::Lossless, would),
        },
        _ => Err("this kind is not converted"),
    }
}

pub const NOT_SMALLER: &str = "re-encoded, it would not be smaller";

/// A JPEG packed smaller, from which the same file can be rebuilt. Its turn and colour
/// profile are written into the JXL too.
fn repacked(bytes: &[u8], would: &mut usize) -> Result<Vec<u8>, &'static str> {
    let jpeg = jxl_encoder::jpeg::read_jpeg(bytes, None, None).map_err(|_| "the encoder cannot read this JPEG")?;
    let out = jxl_encoder::jpeg::encode_jpeg_to_jxl_container(&jpeg).map_err(|_| "the encoder failed on this JPEG")?;
    if out.len() >= bytes.len() {
        *would = out.len();
        return Err(NOT_SMALLER);
    }
    if jxl::rebuilt_jpeg(&out).as_deref() != Some(bytes) {
        return Err("the same JPEG could not be rebuilt from the JXL");
    }
    jxl::decode(&out).map_err(|_| "the JXL could not be shown")?;
    Ok(out)
}

fn from_pixels(bytes: &[u8], mode: Jxl, would: &mut usize) -> Result<Vec<u8>, &'static str> {
    const UNREADABLE: &str = "the picture could not be read";
    const FAILED: &str = "the encoder failed on it";
    const CHANGED: &str = "the JXL did not read back the same";
    let (mut decoder, turn) = super::decoder(bytes).map_err(|_| UNREADABLE)?;
    let profile = decoder.icc_profile().map_err(|_| UNREADABLE)?;
    let mut image = DynamicImage::from_decoder(decoder).map_err(|_| UNREADABLE)?;
    image.apply_orientation(turn);
    // the lossy encoder takes its input to be sRGB, so those colours are converted first;
    // the lossless one keeps the samples and the profile as they are
    let keep = match profile {
        Some(icc) if mode == Jxl::Lossy => {
            image = to_srgb(&image, &icc).ok_or("its colour profile could not be converted")?;
            None
        }
        other => other,
    };
    let (layout, deep) = match image {
        DynamicImage::ImageLuma8(_) => (PixelLayout::Gray8, false),
        DynamicImage::ImageLumaA8(_) => (PixelLayout::GrayAlpha8, false),
        DynamicImage::ImageRgb8(_) => (PixelLayout::Rgb8, false),
        DynamicImage::ImageRgba8(_) => (PixelLayout::Rgba8, false),
        DynamicImage::ImageLuma16(_) => (PixelLayout::Gray16, true),
        DynamicImage::ImageLumaA16(_) => (PixelLayout::GrayAlpha16, true),
        DynamicImage::ImageRgb16(_) => (PixelLayout::Rgb16, true),
        DynamicImage::ImageRgba16(_) => (PixelLayout::Rgba16, true),
        _ => return Err("this pixel format is not supported"),
    };
    let (width, height) = (image.width(), image.height());
    let mut meta = ImageMetadata::new();
    if let Some(icc) = keep.as_deref() {
        meta = meta.with_icc_profile(icc);
    }
    let limits = Limits::new().with_max_memory_bytes(MOST_MEMORY);
    let out = if mode == Jxl::Lossless {
        LosslessConfig::new().encode_request(width, height, layout).with_metadata(&meta).with_limits(&limits).encode(image.as_bytes()).map_err(|_| FAILED)?
    } else {
        LossyConfig::new(DISTANCE).encode_request(width, height, layout).with_limits(&limits).encode(image.as_bytes()).map_err(|_| FAILED)?
    };
    if out.len() >= bytes.len() {
        *would = out.len();
        return Err(NOT_SMALLER);
    }
    if mode == Jxl::Lossless {
        let same = if deep {
            jxl::stored_deep(&out).map_err(|_| CHANGED)?.into_rgba16() == image.into_rgba16()
        } else {
            jxl::stored(&out).map_err(|_| CHANGED)?.into_rgba8() == image.into_rgba8()
        };
        // a profile the screen conversion cannot use would leave a picture that cannot be shown
        (same && (keep.is_none() || jxl::decode(&out).is_ok())).then_some(out).ok_or(CHANGED)
    } else {
        jxl::decode(&out).is_ok_and(|back| (back.width(), back.height()) == (width, height)).then_some(out).ok_or(CHANGED)
    }
}

/// The picture in sRGB, at the same depth. Grey with a profile comes out as colour. `None` if
/// the profile does not fit the pixels.
fn to_srgb(image: &DynamicImage, icc: &[u8]) -> Option<DynamicImage> {
    let from = ColorProfile::new_from_slice(icc).ok()?;
    let to = ColorProfile::new_srgb();
    let (w, h) = (image.width(), image.height());
    let count = w as usize * h as usize;
    let eight = |source: &[u8], a: Layout, b: Layout, channels: usize| -> Option<Vec<u8>> {
        let transform = from.create_transform_8bit(a, &to, b, TransformOptions::default()).ok()?;
        let mut out = vec![0u8; count * channels];
        transform.transform(source, &mut out).ok()?;
        Some(out)
    };
    let sixteen = |source: &[u16], a: Layout, b: Layout, channels: usize| -> Option<Vec<u16>> {
        let transform = from.create_transform_16bit(a, &to, b, TransformOptions::default()).ok()?;
        let mut out = vec![0u16; count * channels];
        transform.transform(source, &mut out).ok()?;
        Some(out)
    };
    match image {
        DynamicImage::ImageLuma8(i) => ImageBuffer::from_raw(w, h, eight(i.as_raw(), Layout::Gray, Layout::Rgb, 3)?).map(DynamicImage::ImageRgb8),
        DynamicImage::ImageLumaA8(i) => ImageBuffer::from_raw(w, h, eight(i.as_raw(), Layout::GrayAlpha, Layout::Rgba, 4)?).map(DynamicImage::ImageRgba8),
        DynamicImage::ImageRgb8(i) => ImageBuffer::from_raw(w, h, eight(i.as_raw(), Layout::Rgb, Layout::Rgb, 3)?).map(DynamicImage::ImageRgb8),
        DynamicImage::ImageRgba8(i) => ImageBuffer::from_raw(w, h, eight(i.as_raw(), Layout::Rgba, Layout::Rgba, 4)?).map(DynamicImage::ImageRgba8),
        DynamicImage::ImageLuma16(i) => ImageBuffer::from_raw(w, h, sixteen(i.as_raw(), Layout::Gray, Layout::Rgb, 3)?).map(DynamicImage::ImageRgb16),
        DynamicImage::ImageLumaA16(i) => ImageBuffer::from_raw(w, h, sixteen(i.as_raw(), Layout::GrayAlpha, Layout::Rgba, 4)?).map(DynamicImage::ImageRgba16),
        DynamicImage::ImageRgb16(i) => ImageBuffer::from_raw(w, h, sixteen(i.as_raw(), Layout::Rgb, Layout::Rgb, 3)?).map(DynamicImage::ImageRgb16),
        DynamicImage::ImageRgba16(i) => ImageBuffer::from_raw(w, h, sixteen(i.as_raw(), Layout::Rgba, Layout::Rgba, 4)?).map(DynamicImage::ImageRgba16),
        _ => None,
    }
}

/// An `acTL` chunk before the picture data.
pub(super) fn animated_png(bytes: &[u8]) -> bool {
    let mut at = 8;
    while let Some(head) = bytes.get(at..at + 8) {
        match &head[4..] {
            b"acTL" => return true,
            b"IDAT" => return false,
            _ => {}
        }
        let length = u32::from_be_bytes([head[0], head[1], head[2], head[3]]) as usize;
        at = at.saturating_add(length).saturating_add(12);
    }
    false
}

/// The animation flag of the extended header.
pub(super) fn animated_webp(bytes: &[u8]) -> bool {
    bytes.get(12..16) == Some(b"VP8X") && bytes.get(20).is_some_and(|flags| flags & 0x02 != 0)
}
