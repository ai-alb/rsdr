//! The frames of an animation (GIF, or the JXL or WebP made from one; any animated WebP), in
//! the size they are drawn.

use std::io::Cursor;

use image::codecs::gif::GifDecoder;
use image::codecs::webp::WebPDecoder;
use image::metadata::LoopCount;
use image::{AnimationDecoder, DynamicImage, ImageDecoder, ImageFormat, RgbaImage};

use super::{encode, jxl, moving};

/// Most bytes of the frames of one animation. A longer one gets smaller frames.
pub const MOST_BYTES: usize = 256 * 1024 * 1024;
/// Bytes that the animations on screen share; one that comes after it is used up still gets
/// `LEAST_BYTES`.
pub const ALL_BYTES: usize = 3 * MOST_BYTES;
pub const LEAST_BYTES: usize = 32 * 1024 * 1024;
/// Frames are not made smaller than this; one still too large shows its first frame only.
const SMALLEST: u32 = 128;

/// Frames of one size, four bytes for each pixel, and when each ends.
pub struct Film {
    pub width: u32,
    pub height: u32,
    pub frames: Vec<Vec<u8>>,
    /// Milliseconds from the start to the end of each frame.
    ends: Vec<u64>,
    /// Times it is played; 0 is for ever.
    plays: u32,
}

impl Film {
    pub fn bytes(&self) -> usize {
        self.frames.iter().map(Vec::len).sum()
    }

    /// The frame to show `ms` after the start, and the milliseconds until the next one.
    /// `None` when the last play is over.
    pub fn at(&self, ms: u64) -> (usize, Option<u64>) {
        let last = self.frames.len().saturating_sub(1);
        let total = self.ends.last().copied().unwrap_or(0);
        if total == 0 || (self.plays > 0 && ms >= total.saturating_mul(u64::from(self.plays))) {
            return (last, None);
        }
        let into = ms % total;
        let at = self.ends.partition_point(|&end| end <= into).min(last);
        (at, self.ends.get(at).map(|end| end - into))
    }
}

/// The frames gathered so far.
struct Reel {
    side: u32,
    /// Most bytes of its frames.
    most: usize,
    film: Film,
    /// The frames do not fit even at the smallest size.
    full: bool,
}

impl Reel {
    /// Add a frame of `ms` milliseconds. When the frames no longer fit, all of them are made
    /// half as large, without reading the file again. False when they cannot be made smaller.
    fn take(&mut self, image: DynamicImage, ms: u64) -> bool {
        // later frames get exactly the size of those held: rounding in two steps can differ
        let mut image = if !self.film.frames.is_empty() {
            let (width, height) = (self.film.width, self.film.height);
            if (image.width(), image.height()) != (width, height) { image.thumbnail_exact(width, height) } else { image }
        } else if image.width() > self.side || image.height() > self.side {
            image.thumbnail(self.side, self.side)
        } else {
            image
        };
        loop {
            let size = image.width() as usize * image.height() as usize * 4;
            if self.film.bytes().saturating_add(size) <= self.most {
                break;
            }
            let side = image.width().max(image.height()) / 2;
            if side < SMALLEST {
                self.full = true;
                return false;
            }
            self.side = side;
            image = image.thumbnail(side, side);
            for frame in &mut self.film.frames {
                // all frames have the size of the one before this
                let Some(old) = RgbaImage::from_raw(self.film.width, self.film.height, std::mem::take(frame)) else { return false };
                *frame = DynamicImage::ImageRgba8(old).thumbnail_exact(image.width(), image.height()).into_rgba8().into_raw();
            }
            (self.film.width, self.film.height) = (image.width(), image.height());
        }
        let image = image.into_rgba8();
        (self.film.width, self.film.height) = image.dimensions();
        self.film.ends.push(self.film.ends.last().copied().unwrap_or(0).saturating_add(ms));
        self.film.frames.push(image.into_raw());
        true
    }
}

/// Give every frame of a GIF to the reel. Returns the plays.
fn gif(bytes: &[u8], reel: &mut Reel) -> Option<u32> {
    let decoder = GifDecoder::new(Cursor::new(bytes)).ok()?;
    let (width, height) = decoder.dimensions();
    let plays = moving::plays(bytes, decoder.loop_count());
    for frame in decoder.into_frames() {
        // a damaged end: what came before still plays
        let Ok(frame) = frame else { break };
        let (numerator, denominator) = frame.delay().numer_denom_ms();
        let image: RgbaImage = frame.into_buffer();
        if image.dimensions() != (width, height) {
            break;
        }
        if !reel.take(DynamicImage::ImageRgba8(image), u64::from(moving::hundredths(numerator, denominator)) * 10) {
            break;
        }
    }
    Some(plays)
}

/// Give every frame of an animated WebP to the reel. Returns the plays.
fn webp(bytes: &[u8], reel: &mut Reel) -> Option<u32> {
    let decoder = WebPDecoder::new(Cursor::new(bytes)).ok()?;
    let plays = match decoder.loop_count() {
        LoopCount::Infinite => 0,
        LoopCount::Finite(n) => n.get(),
    };
    for frame in decoder.into_frames() {
        let Ok(frame) = frame else { break };
        let (numerator, denominator) = frame.delay().numer_denom_ms();
        let ms = u64::from(numerator / denominator.max(1));
        // as for a GIF, a time of next to nothing is a tenth of a second
        if !reel.take(DynamicImage::ImageRgba8(frame.into_buffer()), if ms <= 10 { 100 } else { ms }) {
            break;
        }
    }
    Some(plays)
}

/// The animation in `bytes` with no side of a frame over `side`, and about `most` bytes of
/// frames at most. `None` for a still picture.
pub fn read(bytes: &[u8], side: u32, most: usize) -> Option<Film> {
    let is_gif = matches!(image::guess_format(bytes), Ok(ImageFormat::Gif));
    let is_webp = matches!(image::guess_format(bytes), Ok(ImageFormat::WebP)) && encode::animated_webp(bytes);
    if !is_gif && !is_webp && !jxl::is_jxl(bytes) {
        return None;
    }
    let mut reel = Reel { side, most, film: Film { width: 0, height: 0, frames: Vec::new(), ends: Vec::new(), plays: 0 }, full: false };
    let plays = if is_gif {
        gif(bytes, &mut reel)
    } else if is_webp {
        webp(bytes, &mut reel)
    } else {
        jxl::frames(bytes, &mut |image, ms| reel.take(image, ms))
    }?;
    if reel.full {
        return None;
    }
    reel.film.plays = plays;
    (reel.film.frames.len() > 1).then_some(reel.film)
}
