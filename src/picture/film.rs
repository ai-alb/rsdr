//! The frames of an animation (GIF, or the JXL made from one), in the size they are drawn.

use std::io::Cursor;

use image::codecs::gif::GifDecoder;
use image::metadata::LoopCount;
use image::{AnimationDecoder, DynamicImage, ImageDecoder, ImageFormat, RgbaImage};

use super::{jxl, moving};

/// Most bytes of the frames of one animation. A longer one gets smaller frames.
const MOST_BYTES: usize = 256 * 1024 * 1024;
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
    film: Film,
    /// The size to try next, set when the frames did not fit.
    smaller: Option<u32>,
}

impl Reel {
    /// Add a frame of `ms` milliseconds. False when the frames no longer fit.
    fn take(&mut self, image: DynamicImage, ms: u64) -> bool {
        let image = if image.width() > self.side || image.height() > self.side { image.thumbnail(self.side, self.side) } else { image };
        let image = image.into_rgba8();
        (self.film.width, self.film.height) = image.dimensions();
        let pixels = image.into_raw();
        if self.film.bytes().saturating_add(pixels.len()) > MOST_BYTES {
            self.smaller = Some(self.film.width.max(self.film.height) / 2);
            return false;
        }
        self.film.ends.push(self.film.ends.last().copied().unwrap_or(0) + ms);
        self.film.frames.push(pixels);
        true
    }
}

/// Give every frame of a GIF to the reel. Returns the plays.
fn gif(bytes: &[u8], reel: &mut Reel) -> Option<u32> {
    let decoder = GifDecoder::new(Cursor::new(bytes)).ok()?;
    let (width, height) = decoder.dimensions();
    let plays = match decoder.loop_count() {
        LoopCount::Infinite => 0,
        LoopCount::Finite(repeats) => repeats.get().saturating_add(1),
    };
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

/// The animation in `bytes` with no side of a frame over `side`. `None` for a still picture.
pub fn read(bytes: &[u8], side: u32) -> Option<Film> {
    let is_gif = matches!(image::guess_format(bytes), Ok(ImageFormat::Gif));
    if !is_gif && !jxl::is_jxl(bytes) {
        return None;
    }
    let mut side = side;
    loop {
        let mut reel = Reel { side, film: Film { width: 0, height: 0, frames: Vec::new(), ends: Vec::new(), plays: 0 }, smaller: None };
        let plays = if is_gif { gif(bytes, &mut reel) } else { jxl::frames(bytes, &mut |image, ms| reel.take(image, ms)) }?;
        match reel.smaller {
            Some(smaller) if smaller >= SMALLEST => side = smaller,
            Some(_) => return None,
            None => {
                reel.film.plays = plays;
                return (reel.film.frames.len() > 1).then_some(reel.film);
            }
        }
    }
}
