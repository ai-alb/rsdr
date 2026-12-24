//! Re-encoding a picture as JPEG XL as it comes in. The original bytes are dropped, so every
//! result is read back first; on any doubt the picture stays as it was.

use std::sync::OnceLock;

use image::{DynamicImage, ImageDecoder, ImageFormat};
use jxl_encoder::{LosslessConfig, LossyConfig, PixelLayout};

use super::{jxl, Picture, THREAD};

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

/// Butteraugli distance of the lossy mode.
const DISTANCE: f32 = 1.0;
/// The encoder needs many times the picture's size in memory.
const MOST_PIXELS: u64 = 40_000_000;

/// `picture` as JPEG XL if the mode asks for it and that is smaller, and the bytes saved.
pub fn applied(picture: Picture, mode: Jxl) -> (Picture, usize) {
    match smaller(&picture, mode) {
        Some(new) => new,
        None => (picture, 0),
    }
}

/// The smaller JPEG XL picture and the bytes it saves, if there is one.
pub fn smaller(picture: &Picture, mode: Jxl) -> Option<(Picture, usize)> {
    // the encoder is young: a panic in it leaves the picture as it was
    let run = || {
        let pool = pool()?;
        pool.install(|| encoded(&picture.bytes, mode))
    };
    let bytes = std::panic::catch_unwind(std::panic::AssertUnwindSafe(run)).ok()??;
    let mut new = Picture::new(bytes).ok()?;
    if (new.width, new.height) != (picture.width, picture.height) {
        return None;
    }
    let saved = picture.bytes.len() - new.bytes.len();
    if let Some(origin) = &picture.origin {
        new = new.from_file(origin.clone());
    }
    Some((new, saved))
}

/// The encoder's threads, named like a picture thread so a caught panic stays silent.
fn pool() -> Option<&'static rayon::ThreadPool> {
    static POOL: OnceLock<Option<rayon::ThreadPool>> = OnceLock::new();
    POOL.get_or_init(|| rayon::ThreadPoolBuilder::new().thread_name(|_| THREAD.into()).build().ok()).as_ref()
}

/// The JPEG XL bytes, only if they are good and smaller. SVG, GIF, AVIF, JXL and animations
/// are never touched.
fn encoded(bytes: &[u8], mode: Jxl) -> Option<Vec<u8>> {
    if mode == Jxl::Original {
        return None;
    }
    let out = match image::guess_format(bytes).ok()? {
        ImageFormat::Jpeg => repacked(bytes),
        ImageFormat::Png if !animated_png(bytes) => from_pixels(bytes, mode),
        ImageFormat::WebP if !animated_webp(bytes) => from_pixels(bytes, mode),
        _ => None,
    }?;
    (out.len() < bytes.len()).then_some(out)
}

/// A JPEG packed smaller, from which the same file can be rebuilt. Its turn and colour
/// profile are written into the JXL too.
fn repacked(bytes: &[u8]) -> Option<Vec<u8>> {
    let jpeg = jxl_encoder::jpeg::read_jpeg(bytes, None, None).ok()?;
    let out = jxl_encoder::jpeg::encode_jpeg_to_jxl_container(&jpeg).ok()?;
    (jxl::rebuilt_jpeg(&out)? == bytes && jxl::decode(&out).is_ok()).then_some(out)
}

fn from_pixels(bytes: &[u8], mode: Jxl) -> Option<Vec<u8>> {
    let (mut decoder, turn) = super::decoder(bytes).ok()?;
    let (width, height) = decoder.dimensions();
    // a colour profile would be lost
    if decoder.icc_profile().ok()?.is_some() || u64::from(width) * u64::from(height) > MOST_PIXELS {
        return None;
    }
    let mut image = DynamicImage::from_decoder(decoder).ok()?;
    image.apply_orientation(turn);
    // deeper than eight bits is left: the result could not be checked
    let layout = match image {
        DynamicImage::ImageLuma8(_) => PixelLayout::Gray8,
        DynamicImage::ImageLumaA8(_) => PixelLayout::GrayAlpha8,
        DynamicImage::ImageRgb8(_) => PixelLayout::Rgb8,
        DynamicImage::ImageRgba8(_) => PixelLayout::Rgba8,
        _ => return None,
    };
    let (width, height) = (image.width(), image.height());
    let out = if mode == Jxl::Lossless {
        LosslessConfig::new().encode(image.as_bytes(), width, height, layout).ok()?
    } else {
        LossyConfig::new(DISTANCE).encode(image.as_bytes(), width, height, layout).ok()?
    };
    if out.len() >= bytes.len() {
        return None;
    }
    if mode == Jxl::Lossless {
        (jxl::stored(&out).ok()?.into_rgba8() == image.into_rgba8()).then_some(out)
    } else {
        jxl::decode(&out).is_ok_and(|back| (back.width(), back.height()) == (width, height)).then_some(out)
    }
}

/// An `acTL` chunk before the picture data.
fn animated_png(bytes: &[u8]) -> bool {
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
fn animated_webp(bytes: &[u8]) -> bool {
    bytes.get(12..16) == Some(b"VP8X") && bytes.get(20).is_some_and(|flags| flags & 0x02 != 0)
}
