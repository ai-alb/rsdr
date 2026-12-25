//! An animation as a lossless animated WebP, written by `libwebp` and read back with the
//! decoder that plays it here.

use std::io::Cursor;
use std::ptr;

use image::codecs::webp::WebPDecoder;
use image::metadata::LoopCount;
use image::AnimationDecoder;
use libwebp_sys as sys;

/// The longest side a WebP can have, and the longest time one frame can be shown.
const LARGEST: u32 = 16_383;
const LONGEST_MS: u64 = 0x00FF_FFFF;
/// `libwebp`'s own default between fastest and smallest.
const LEVEL: i32 = 6;

/// The encoder, freed when dropped.
struct Encoder(*mut sys::WebPAnimEncoder);

impl Drop for Encoder {
    fn drop(&mut self) {
        // made by `WebPAnimEncoderNewInternal`, never null here, deleted once
        unsafe { sys::WebPAnimEncoderDelete(self.0) }
    }
}

/// The animated WebP of `frames` (`channels` bytes a pixel, times in hundredths of a second).
/// `Ok` if it is under `most` bytes and reads back the same, `Err` with its size if it is not
/// smaller, `None` if it could not be made.
pub fn animation(width: u32, height: u32, frames: &[(Vec<u8>, u32)], channels: u32, plays: u32, most: usize) -> Option<Result<Vec<u8>, usize>> {
    let out = encoded(width, height, frames, channels, plays)?;
    if out.len() >= most {
        return Some(Err(out.len()));
    }
    same_frames(&out, frames, channels, plays).then_some(Ok(out))
}

fn encoded(width: u32, height: u32, frames: &[(Vec<u8>, u32)], channels: u32, plays: u32) -> Option<Vec<u8>> {
    if width == 0 || height == 0 || width > LARGEST || height > LARGEST {
        return None;
    }
    let total: u64 = frames.iter().map(|(_, time)| u64::from(*time) * 10).sum();
    if i32::try_from(total).is_err() || frames.iter().any(|(_, time)| u64::from(*time) * 10 > LONGEST_MS) {
        return None;
    }
    let (w, h) = (width as i32, height as i32);
    let stride = w * channels as i32;
    let length = width as usize * height as usize * channels as usize;
    let mut config = sys::WebPConfig::new().ok()?;
    // the config and options are initialised by `libwebp` before they are read
    unsafe {
        if sys::WebPConfigLosslessPreset(&mut config, LEVEL) == 0 {
            return None;
        }
        config.thread_level = 1;
        if sys::WebPValidateConfig(&config) == 0 {
            return None;
        }
    }
    let encoder = unsafe {
        let mut options = std::mem::MaybeUninit::<sys::WebPAnimEncoderOptions>::zeroed();
        if sys::WebPAnimEncoderOptionsInitInternal(options.as_mut_ptr(), sys::WEBP_MUX_ABI_VERSION as _) == 0 {
            return None;
        }
        let mut options = options.assume_init();
        options.anim_params.bgcolor = 0;
        options.anim_params.loop_count = plays.min(u32::from(u16::MAX)) as i32;
        let made = sys::WebPAnimEncoderNewInternal(w, h, &options, sys::WEBP_MUX_ABI_VERSION as _);
        if made.is_null() {
            return None;
        }
        Encoder(made)
    };
    let mut at = 0i32;
    for (pixels, time) in frames {
        if pixels.len() != length {
            return None;
        }
        let mut picture = sys::WebPPicture::new().ok()?;
        picture.use_argb = 1;
        (picture.width, picture.height) = (w, h);
        // `pixels` holds `height` rows of `stride` bytes (checked above); the import copies
        // them, and the picture's own buffer is freed on every path
        let added = unsafe {
            let imported = if channels == 3 {
                sys::WebPPictureImportRGB(&mut picture, pixels.as_ptr(), stride)
            } else {
                sys::WebPPictureImportRGBA(&mut picture, pixels.as_ptr(), stride)
            };
            let added = imported != 0 && sys::WebPAnimEncoderAdd(encoder.0, &mut picture, at, &config) != 0;
            sys::WebPPictureFree(&mut picture);
            added
        };
        if !added {
            return None;
        }
        at += (*time * 10) as i32;
    }
    let mut data = sys::WebPData::default();
    // a last call without a frame says when the last one ends; `data` is ours to free
    unsafe {
        if sys::WebPAnimEncoderAdd(encoder.0, ptr::null_mut(), at, ptr::null()) == 0 || sys::WebPAnimEncoderAssemble(encoder.0, &mut data) == 0 {
            sys::WebPDataClear(&mut data);
            return None;
        }
        let out = (!data.bytes.is_null()).then(|| std::slice::from_raw_parts(data.bytes, data.size).to_vec());
        sys::WebPDataClear(&mut data);
        out
    }
}

/// Whether the four bytes read back show what was given. The colour of a pixel that is fully
/// see-through is never seen.
fn same_pixels(given: &[u8], channels: u32, back: &[u8]) -> bool {
    let channels = channels as usize;
    given.len() / channels == back.len() / 4
        && given.chunks_exact(channels).zip(back.chunks_exact(4)).all(|(a, b)| {
            let alpha = a.get(3).copied().unwrap_or(u8::MAX);
            alpha == b[3] && (alpha == 0 || a[..3] == b[..3])
        })
}

/// Whether the animation plays the same pictures for the same times. The encoder joins frames
/// that are alike, so the two are compared over time, not frame by frame.
fn same_frames(bytes: &[u8], frames: &[(Vec<u8>, u32)], channels: u32, plays: u32) -> bool {
    if !super::encode::animated_webp(bytes) {
        return false;
    }
    let Ok(decoder) = WebPDecoder::new(Cursor::new(bytes)) else { return false };
    let read_plays = match decoder.loop_count() {
        LoopCount::Infinite => 0,
        LoopCount::Finite(n) => n.get(),
    };
    if read_plays != plays.min(u32::from(u16::MAX)) {
        return false;
    }
    let time = |at: usize| frames.get(at).map_or(0, |(_, time)| u64::from(*time) * 10);
    let (mut at, mut left) = (0, time(0));
    for frame in decoder.into_frames() {
        let Ok(frame) = frame else { return false };
        let (numerator, denominator) = frame.delay().numer_denom_ms();
        let mut shown = u64::from(numerator / denominator.max(1));
        if shown == 0 {
            return false;
        }
        let image = frame.into_buffer();
        while shown > 0 {
            let Some((pixels, _)) = frames.get(at) else { return false };
            if !same_pixels(pixels, channels, image.as_raw()) {
                return false;
            }
            let step = shown.min(left);
            shown -= step;
            left -= step;
            if left == 0 {
                at += 1;
                left = time(at);
            }
        }
    }
    at == frames.len()
}
