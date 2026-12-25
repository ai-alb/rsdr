//! A part cut out of an animation: every frame is cut, so it goes on moving and nothing of the
//! rest is in it.

use std::io::Cursor;

use image::codecs::gif::GifDecoder;
use image::codecs::webp::WebPDecoder;
use image::metadata::LoopCount;
use image::{imageops, AnimationDecoder, DynamicImage, ImageDecoder, ImageFormat, RgbaImage};
use jxl_encoder::Limits;

use super::{cut, encode, jxl, moving, Picture};

/// The frames cut so far, with their times in hundredths of a second.
struct Cut {
    window: [f64; 4],
    width: u32,
    height: u32,
    frames: Vec<(Vec<u8>, u32)>,
    opaque: bool,
    held: u64,
    /// Milliseconds up to here: times are rounded from the start, so that they do not drift.
    ms: u64,
    too_large: bool,
}

impl Cut {
    fn take(&mut self, image: RgbaImage, ms: u64) -> bool {
        let (x, y, wide, high) = cut::rect(self.window, image.width(), image.height());
        let part = imageops::crop_imm(&image, x, y, wide, high).to_image();
        self.held = self.held.saturating_add(part.len() as u64);
        if self.held > moving::MOST_FRAMES {
            self.too_large = true;
            return false;
        }
        (self.width, self.height) = part.dimensions();
        self.opaque &= part.pixels().all(|p| p.0[3] == u8::MAX);
        let before = (self.ms + 5) / 10;
        self.ms = self.ms.saturating_add(ms);
        let time = u32::try_from((self.ms.saturating_add(5) / 10).saturating_sub(before)).unwrap_or(u32::MAX).max(1);
        self.frames.push((part.into_raw(), time));
        true
    }
}

/// Give every frame to `cut`. Returns the plays, 0 for ever.
fn read(bytes: &[u8], cut: &mut Cut) -> Option<u32> {
    if jxl::is_jxl(bytes) {
        return jxl::frames(bytes, &mut |image: DynamicImage, ms| cut.take(image.into_rgba8(), ms));
    }
    // the colour profile of a WebP, which the frames written out do not carry
    let mut profile = None;
    let (frames, plays) = if matches!(image::guess_format(bytes), Ok(ImageFormat::Gif)) {
        let decoder = GifDecoder::new(Cursor::new(bytes)).ok()?;
        let plays = moving::plays(bytes, decoder.loop_count());
        (decoder.into_frames(), plays)
    } else {
        let mut decoder = WebPDecoder::new(Cursor::new(bytes)).ok()?;
        profile = decoder.icc_profile().ok().flatten();
        let plays = match decoder.loop_count() {
            LoopCount::Infinite => 0,
            LoopCount::Finite(n) => n.get(),
        };
        (decoder.into_frames(), plays)
    };
    for frame in frames {
        // a damaged end: what came before still plays
        let Ok(frame) = frame else { break };
        let (numerator, denominator) = frame.delay().numer_denom_ms();
        let ms = u64::from(numerator / denominator.max(1));
        // as for playing, a time of next to nothing is a tenth of a second
        let mut image = frame.into_buffer();
        if let Some(profile) = &profile {
            let stored = DynamicImage::ImageRgba8(image);
            image = encode::to_srgb(&stored, profile).unwrap_or(stored).into_rgba8();
        }
        if !cut.take(image, if ms <= 10 { 100 } else { ms }) {
            break;
        }
    }
    Some(plays)
}

impl Picture {
    /// `cut`, but an animation that plays here stays one, as a lossless WebP or JXL, whichever
    /// is smaller. The flag says that it was too large for that, so only the first frame is left.
    pub fn cut_moving(&self, window: [f64; 4]) -> Result<(Vec<u8>, bool), String> {
        if !self.stays_moving() {
            return Ok((self.cut(window)?, false));
        }
        let mut part = Cut { window, width: 0, height: 0, frames: Vec::new(), opaque: true, held: 0, ms: 0, too_large: false };
        let plays = read(&self.bytes, &mut part);
        if part.too_large {
            return Ok((self.cut(window)?, true));
        }
        let Some(plays) = plays.filter(|_| part.frames.len() > 1) else { return Ok((self.cut(window)?, false)) };
        let limits = Limits::new().with_max_memory_bytes(encode::MOST_MEMORY);
        let out = moving::smallest((part.width, part.height), &mut part.frames, part.opaque, plays, &limits, usize::MAX, &mut 0)?;
        Ok((out, false))
    }

    /// Whether this is an animation of a kind that plays here (an animated PNG does not).
    pub fn stays_moving(&self) -> bool {
        matches!(self.kind(), "GIF" | "WebP" | "JXL") && self.moves()
    }
}
