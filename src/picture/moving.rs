//! An animated GIF as an animated JPEG XL or WebP, whichever is smaller: every frame and its
//! time kept, nothing that shows changed.

use std::io::Cursor;

use image::codecs::gif::GifDecoder;
use image::metadata::LoopCount;
use image::{AnimationDecoder, ImageDecoder};
use jxl_encoder::{AnimationFrame, AnimationParams, Limits, LosslessConfig, PixelLayout};

use super::{encode, jxl, webp};

/// Most bytes of all frames held at once, four for each pixel.
pub(super) const MOST_FRAMES: u64 = 2 * 1024 * 1024 * 1024;

/// A frame time in hundredths of a second, as a GIF counts. A GIF time of 0 or 1 is shown as
/// 10 by browsers, and a JXL frame of no time would not be shown at all.
pub(super) fn hundredths(numerator: u32, denominator: u32) -> u32 {
    let per = u64::from(denominator.max(1)) * 10;
    let time = u32::try_from((u64::from(numerator) + per / 2) / per).unwrap_or(u32::MAX);
    if time <= 1 { 10 } else { time }
}

/// Times a GIF is played, 0 for ever. A GIF without a loop block is played once, though the
/// decoder reports that the same way as for ever.
pub(super) fn plays(bytes: &[u8], count: LoopCount) -> u32 {
    if !bytes.windows(11).any(|w| w == b"NETSCAPE2.0" || w == b"ANIMEXTS1.0") {
        return 1;
    }
    // a GIF counts the repeats, a JXL or WebP the plays
    match count {
        LoopCount::Infinite => 0,
        LoopCount::Finite(repeats) => repeats.get().saturating_add(1),
    }
}

/// Whether a GIF has more than one frame.
pub fn moves(bytes: &[u8]) -> bool {
    GifDecoder::new(Cursor::new(bytes)).is_ok_and(|d| d.into_frames().take(2).filter(Result::is_ok).count() == 2)
}

/// The animated JXL or WebP of an animated GIF, only if it is smaller and every frame reads
/// back the same. `None` for a GIF of one frame, which is converted as a still picture.
pub fn from_gif(bytes: &[u8], limits: &Limits, would: &mut usize) -> Result<Option<Vec<u8>>, &'static str> {
    const UNREADABLE: &str = "the picture could not be read";
    let decoder = GifDecoder::new(Cursor::new(bytes)).map_err(|_| UNREADABLE)?;
    let (width, height) = decoder.dimensions();
    let plays = plays(bytes, decoder.loop_count());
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
    smallest((width, height), &mut frames, opaque, plays, limits, bytes.len(), would).map(Some)
}

/// The smaller of the animated JXL and WebP of `frames` (four bytes a pixel, times in hundredths
/// of a second), only if it is under `most` bytes and reads back the same.
pub(super) fn smallest((width, height): (u32, u32), frames: &mut [(Vec<u8>, u32)], opaque: bool, plays: u32, limits: &Limits, most: usize, would: &mut usize) -> Result<Vec<u8>, &'static str> {
    // no see-through anywhere: three channels are smaller than four
    let (layout, channels) = if opaque {
        for (pixels, _) in frames.iter_mut() {
            *pixels = pixels.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]).collect();
        }
        (PixelLayout::Rgb8, 3)
    } else {
        (PixelLayout::Rgba8, 4)
    };
    // the two are made at once, so that trying both takes no longer than the slower one
    let mut as_jxl = 0;
    let (from_jxl, from_webp) = std::thread::scope(|scope| {
        let frames = &*frames;
        let other = std::thread::Builder::new().name(super::THREAD.into()).spawn_scoped(scope, move || {
            super::caught(std::panic::AssertUnwindSafe(|| webp::animation(width, height, frames, channels, plays, most))).ok().flatten()
        });
        let run = || animated_jxl((width, height), layout, frames, channels, plays, limits, most, &mut as_jxl);
        let from_jxl = super::caught(std::panic::AssertUnwindSafe(run)).unwrap_or(Err(encode::CRASHED));
        (from_jxl, other.ok().and_then(|thread| thread.join().ok()).flatten())
    });
    match (from_jxl, from_webp) {
        (Ok(a), Some(Ok(b))) => Ok(if b.len() < a.len() { b } else { a }),
        (Ok(out), _) | (Err(_), Some(Ok(out))) => Ok(out),
        (Err(why), other) => {
            if why == encode::NOT_SMALLER {
                *would = match other {
                    Some(Err(size)) => as_jxl.min(size),
                    _ => as_jxl,
                };
            }
            Err(why)
        }
    }
}

/// The animated JXL, only if it is under `most` bytes and reads back the same.
#[allow(clippy::too_many_arguments)]
fn animated_jxl(
    (width, height): (u32, u32),
    layout: PixelLayout,
    frames: &[(Vec<u8>, u32)],
    channels: u32,
    plays: u32,
    limits: &Limits,
    most: usize,
    would: &mut usize,
) -> Result<Vec<u8>, &'static str> {
    let given: Vec<AnimationFrame> = frames.iter().map(|(pixels, time)| AnimationFrame::new(pixels, *time)).collect();
    let params = AnimationParams { num_loops: plays, ..AnimationParams::default() };
    // delta frames make optimised GIFs smaller; they are new in the encoder, so plain frames
    // are tried if they do not read back
    for delta in [true, false] {
        let out = LosslessConfig::new()
            .with_auto_delta_frames(delta)
            .encode_animation_with_limits(width, height, layout, &params, &given, limits)
            .map_err(|_| "the encoder failed on it")?;
        if out.len() >= most {
            *would = out.len();
            return Err(encode::NOT_SMALLER);
        }
        if jxl::same_frames(&out, frames, channels) {
            return Ok(out);
        }
    }
    Err("the JXL did not read back the same")
}
