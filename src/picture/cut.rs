//! Cutting a part out of a picture, for a permanent crop and for SVG export: the samples stay
//! at the depth of the source, with its colour profile.

use image::codecs::png::PngEncoder;
use image::{DynamicImage, ImageDecoder, ImageEncoder, ImageFormat};

use super::{avif, decoder, encode, jxl, moving, Picture};

impl Picture {
    /// Whether this is an animation, of which `cut` keeps only the first frame.
    pub fn moves(&self) -> bool {
        super::caught(std::panic::AssertUnwindSafe(|| self.animated())).unwrap_or(false)
    }

    fn animated(&self) -> bool {
        if jxl::is_jxl(&self.bytes) {
            return jxl::moves(&self.bytes);
        }
        match image::guess_format(&self.bytes) {
            Ok(ImageFormat::Png) => encode::animated_png(&self.bytes),
            Ok(ImageFormat::WebP) => encode::animated_webp(&self.bytes),
            Ok(ImageFormat::Gif) => moving::moves(&self.bytes),
            _ => false,
        }
    }

    /// All pixels, turned as the file says, at the source's depth, and the source's profile.
    fn full(&self) -> Result<(DynamicImage, Option<Vec<u8>>), String> {
        if self.vector {
            let (w, h, pixels) = self.pixels(u32::MAX)?;
            let image = image::RgbaImage::from_raw(w, h, pixels).ok_or("a picture could not be read")?;
            return Ok((DynamicImage::ImageRgba8(image), None));
        }
        let (mut image, turn, profile) = if avif::is_avif(&self.bytes) {
            let (_, _, turn) = avif::header(&self.bytes)?;
            (avif::read(&self.bytes, true)?, turn, avif::profile(&self.bytes))
        } else if jxl::is_jxl(&self.bytes) {
            // the decoder has made the turn already
            return jxl::full(&self.bytes);
        } else {
            let (mut decoder, turn) = decoder(&self.bytes)?;
            let profile = decoder.icc_profile().map_err(|e| e.to_string())?;
            (DynamicImage::from_decoder(decoder).map_err(|e| e.to_string())?, turn, profile)
        };
        image.apply_orientation(turn);
        Ok((image, profile))
    }

    /// Only the pixels inside `window` (left, top, right, bottom, as shares of the picture), as
    /// a PNG: nothing of the rest is in it.
    pub fn cut(&self, window: [f64; 4]) -> Result<Vec<u8>, String> {
        super::caught(std::panic::AssertUnwindSafe(|| self.part(window))).unwrap_or_else(|_| Err("the picture could not be read".into()))
    }

    fn part(&self, [l, t, r, b]: [f64; 4]) -> Result<Vec<u8>, String> {
        let (image, profile) = self.full()?;
        let (x, y, wide, high) = rect([l, t, r, b], image.width(), image.height());
        let part = image.crop_imm(x, y, wide, high);
        let mut png = Vec::new();
        let mut encoder = PngEncoder::new(&mut png);
        // a profile for other colours than the pixels have (CMYK, say) would make a broken PNG
        if let Some(profile) = profile.filter(|p| fits(p, part.color().has_color())) {
            encoder.set_icc_profile(profile).map_err(|e| e.to_string())?;
        }
        part.write_with_encoder(encoder).map_err(|e| e.to_string())?;
        Ok(png)
    }
}

/// The pixels of a picture of `w` by `h` that `window` takes: left, top, width, height.
pub(super) fn rect([l, t, r, b]: [f64; 4], w: u32, h: u32) -> (u32, u32, u32, u32) {
    let edge = |share: f64, size: u32| (share * f64::from(size)).round() as u32;
    let (x, y) = (edge(l, w).min(w.saturating_sub(1)), edge(t, h).min(h.saturating_sub(1)));
    let (wide, high) = (edge(r, w).saturating_sub(x).clamp(1, w - x), edge(b, h).saturating_sub(y).clamp(1, h - y));
    (x, y, wide, high)
}

/// Whether the profile's colour space, at byte 16 of its header, is that of the pixels.
fn fits(profile: &[u8], colour: bool) -> bool {
    profile.get(16..20) == Some(if colour { b"RGB " } else { b"GRAY" }.as_slice())
}
