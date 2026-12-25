//! An animated GIF as an animated JPEG XL: every frame and its time kept, no pixel changed.

use std::io::Cursor;

use image::codecs::gif::GifDecoder;
use image::metadata::LoopCount;
use image::{AnimationDecoder, ImageDecoder};
use jxl_encoder::{AnimationFrame, AnimationParams, Limits, LosslessConfig, PixelLayout};

use super::jxl;

/// Most bytes of all frames held at once, four for each pixel.
const MOST_FRAMES: u64 = 2 * 1024 * 1024 * 1024;

/// A frame time in hundredths of a second, as a GIF counts. A GIF time of 0 or 1 is shown as
/// 10 by browsers, and a JXL frame of no time would not be shown at all.
pub(super) fn hundredths(numerator: u32, denominator: u32) -> u32 {
    let per = u64::from(denominator.max(1)) * 10;
    let time = u32::try_from((u64::from(numerator) + per / 2) / per).unwrap_or(u32::MAX);
    if time <= 1 { 10 } else { time }
}

/// Whether a GIF has more than one frame.
pub fn moves(bytes: &[u8]) -> bool {
    GifDecoder::new(Cursor::new(bytes)).is_ok_and(|d| d.into_frames().take(2).filter(Result::is_ok).count() == 2)
}

/// The animated JXL of an animated GIF, only if it is smaller and every frame reads back the
/// same. `None` for a GIF of one frame, which is converted as a still picture.
pub fn from_gif(bytes: &[u8], limits: &Limits, would: &mut usize) -> Result<Option<Vec<u8>>, &'static str> {
    const UNREADABLE: &str = "the picture could not be read";
    let decoder = GifDecoder::new(Cursor::new(bytes)).map_err(|_| UNREADABLE)?;
    let (width, height) = decoder.dimensions();
    // a GIF counts the repeats, a JXL the plays; 0 is for ever
    let plays = match decoder.loop_count() {
        LoopCount::Infinite => 0,
        LoopCount::Finite(repeats) => repeats.get().saturating_add(1),
    };
    let mut frames: Vec<(Vec<u8>, u32)> = Vec::new();
    let mut held = 0u64;
    let mut opaque = true;
    for frame in decoder.into_frames() {
        let frame = frame.map_err(|_| UNREADABLE)?;
        let (numerator, denominator) = frame.delay().numer_denom_ms();
        let image = frame.into_buffer();
        if image.dimensions() != (width, height) {
            return Err(UNREADABLE);
        }
        held = held.saturating_add(image.len() as u64);
        if held > MOST_FRAMES {
            return Err("the animation is too large to convert");
        }
        opaque &= image.pixels().all(|p| p.0[3] == u8::MAX);
        frames.push((image.into_raw(), hundredths(numerator, denominator)));
    }
    if frames.len() < 2 {
        return Ok(None);
    }
    // no see-through anywhere: three channels are smaller than four
    let (layout, channels) = if opaque {
        for (pixels, _) in &mut frames {
            *pixels = pixels.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]).collect();
        }
        (PixelLayout::Rgb8, 3)
    } else {
        (PixelLayout::Rgba8, 4)
    };
    let given: Vec<AnimationFrame> = frames.iter().map(|(pixels, time)| AnimationFrame::new(pixels, *time)).collect();
    let params = AnimationParams { num_loops: plays, ..AnimationParams::default() };
    // delta frames make optimised GIFs smaller; they are new in the encoder, so plain frames
    // are tried if they do not read back
    for delta in [true, false] {
        let out = LosslessConfig::new()
            .with_auto_delta_frames(delta)
            .encode_animation_with_limits(width, height, layout, &params, &given, limits)
            .map_err(|_| "the encoder failed on it")?;
        if out.len() >= bytes.len() {
            *would = out.len();
            return Err(super::encode::NOT_SMALLER);
        }
        if jxl::same_frames(&out, &frames, channels) {
            return Ok(Some(out));
        }
    }
    Err("the JXL did not read back the same")
}
