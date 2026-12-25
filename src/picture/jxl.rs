//! JPEG XL pictures, read with `jxl-oxide`.

use std::sync::{Arc, OnceLock};

use image::{DynamicImage, GrayAlphaImage, GrayImage, ImageBuffer, RgbImage, RgbaImage};
use jxl_oxide::{AllocTracker, EnumColourEncoding, InitializeResult, JxlImage, JxlThreadPool, RenderingIntent};

/// The most the decoder may hold: the largest picture that is taken in, with room to work.
const MOST_MEMORY: usize = 6 * 1024 * 1024 * 1024;

/// Threads that decode parts of one picture at once. Named as the picture threads, so that a
/// panic caught there stays silent. Without them a picture is decoded on one thread.
fn pool() -> JxlThreadPool {
    static POOL: OnceLock<Option<Arc<rayon::ThreadPool>>> = OnceLock::new();
    let pool = POOL.get_or_init(|| rayon::ThreadPoolBuilder::new().thread_name(|_| super::THREAD.into()).build().ok().map(Arc::new));
    pool.clone().map_or_else(JxlThreadPool::none, JxlThreadPool::with_rayon_thread_pool)
}

/// A bare codestream or the boxed file.
pub fn is_jxl(start: &[u8]) -> bool {
    start.starts_with(&[0xFF, 0x0A]) || start.starts_with(&[0, 0, 0, 0x0C, b'J', b'X', b'L', b' ', 0x0D, 0x0A, 0x87, 0x0A])
}

/// The whole file is fed in. `JxlImage::builder().read` stops where the picture data ends, and
/// the Exif and XMP boxes that a JPEG is rebuilt from can come after it.
fn open(bytes: &[u8]) -> Result<JxlImage, String> {
    let bad = |e: Box<dyn std::error::Error + Send + Sync>| format!("the JXL cannot be read: {e}");
    let builder = JxlImage::builder().pool(pool()).alloc_tracker(AllocTracker::with_limit(MOST_MEMORY));
    let mut start = builder.build_uninit();
    let used = start.feed_bytes(bytes).map_err(bad)?;
    let InitializeResult::Initialized(mut image) = start.try_init().map_err(bad)? else {
        return Err("the JXL is incomplete".into());
    };
    image.feed_bytes(&bytes[used..]).map_err(bad)?;
    image.finalize().map_err(bad)?;
    Ok(image)
}

/// Width and height as shown: the turn the file asks for is already made.
pub fn size(bytes: &[u8]) -> Result<(u32, u32), String> {
    let image = open(bytes)?;
    Ok((image.width(), image.height()))
}

/// The JPEG file a repacked JPEG was made from.
pub fn rebuilt_jpeg(bytes: &[u8]) -> Option<Vec<u8>> {
    let mut jpeg = Vec::new();
    open(bytes).ok()?.reconstruct_jpeg(&mut jpeg).ok()?;
    Some(jpeg)
}

/// Whether every frame reads back as given, with its time: `channels` bytes for each pixel.
pub fn same_frames(bytes: &[u8], frames: &[(Vec<u8>, u32)], channels: u32) -> bool {
    let Ok(image) = open(bytes) else { return false };
    image.num_loaded_keyframes() == frames.len()
        && frames.iter().enumerate().all(|(at, (pixels, time))| {
            let Ok(render) = image.render_frame(at) else { return false };
            let mut stream = render.stream();
            let length = stream.width() as usize * stream.height() as usize * stream.channels() as usize;
            if render.duration() != *time || stream.channels() != channels || length != pixels.len() {
                return false;
            }
            let mut back = vec![0u8; length];
            stream.write_to_buffer(&mut back);
            back == *pixels
        })
}

/// The first frame, eight bits for each channel, in the colours of the screen.
pub fn decode(bytes: &[u8]) -> Result<DynamicImage, String> {
    render(bytes, true)
}

/// The first frame in the colours it is stored in.
pub fn stored(bytes: &[u8]) -> Result<DynamicImage, String> {
    render(bytes, false)
}

/// The first frame in the colours it is stored in, sixteen bits for each channel.
pub fn stored_deep(bytes: &[u8]) -> Result<DynamicImage, String> {
    draw(&open(bytes)?, 0, true).map(|d| d.0)
}

/// The first frame at the depth of the source, and the profile that says what its samples
/// mean. Without a profile of its own or wide primaries it comes in sRGB, as it is shown.
pub fn full(bytes: &[u8]) -> Result<(DynamicImage, Option<Vec<u8>>), String> {
    let mut image = open(bytes)?;
    let deep = image.image_header().metadata.bit_depth.bits_per_sample() > 8;
    // CICP primaries 1 are those of sRGB
    let own = image.original_icc().is_some() || image.rendered_cicp().is_some_and(|c| c[0] != 1);
    if !own && !image.pixel_format().is_grayscale() {
        image.request_color_encoding(EnumColourEncoding::srgb(RenderingIntent::Relative));
    }
    let profile = own.then(|| image.rendered_icc());
    Ok((draw(&image, 0, deep)?.0, profile))
}

/// Whether there is more than one frame.
pub fn moves(bytes: &[u8]) -> bool {
    open(bytes).is_ok_and(|image| image.num_loaded_keyframes() > 1)
}

fn render(bytes: &[u8], screen: bool) -> Result<DynamicImage, String> {
    let mut image = open(bytes)?;
    if screen && !image.pixel_format().is_grayscale() {
        image.request_color_encoding(EnumColourEncoding::srgb(RenderingIntent::Relative));
    }
    draw(&image, 0, false).map(|d| d.0)
}

/// Every frame of an animation in the colours of the screen, with its time in milliseconds,
/// given to `take` until it says no. Returns the plays, 0 for ever; `None` for a still picture.
pub fn frames(bytes: &[u8], take: &mut dyn FnMut(DynamicImage, u64) -> bool) -> Option<u32> {
    let mut image = open(bytes).ok()?;
    let count = image.num_loaded_keyframes();
    if count < 2 {
        return None;
    }
    let animation = image.image_header().metadata.animation.as_ref()?;
    let (per_second, over, plays) = (u64::from(animation.tps_numerator.max(1)), u64::from(animation.tps_denominator), animation.num_loops);
    if !image.pixel_format().is_grayscale() {
        image.request_color_encoding(EnumColourEncoding::srgb(RenderingIntent::Relative));
    }
    for at in 0..count {
        let Ok((frame, ticks)) = draw(&image, at, false) else { break };
        // as for a GIF, a time of next to nothing is a tenth of a second
        let ms = u64::from(ticks).saturating_mul(1000).saturating_mul(over) / per_second;
        if !take(frame, if ms <= 10 { 100 } else { ms }) {
            break;
        }
    }
    Some(plays)
}

/// One frame and how many ticks it is shown.
fn draw(image: &JxlImage, at: usize, deep: bool) -> Result<(DynamicImage, u32), String> {
    let render = image.render_frame(at).map_err(|e| format!("the JXL cannot be drawn: {e}"))?;
    let mut stream = render.stream();
    let (width, height, channels) = (stream.width(), stream.height(), stream.channels());
    let length = width as usize * height as usize * channels as usize;
    let made = if deep {
        let mut pixels = vec![0u16; length];
        stream.write_to_buffer(&mut pixels);
        match channels {
            1 => ImageBuffer::from_raw(width, height, pixels).map(DynamicImage::ImageLuma16),
            2 => ImageBuffer::from_raw(width, height, pixels).map(DynamicImage::ImageLumaA16),
            3 => ImageBuffer::from_raw(width, height, pixels).map(DynamicImage::ImageRgb16),
            4 => ImageBuffer::from_raw(width, height, pixels).map(DynamicImage::ImageRgba16),
            _ => return Err("this kind of JXL colour is not supported".into()),
        }
    } else {
        let mut pixels = vec![0u8; length];
        stream.write_to_buffer(&mut pixels);
        match channels {
            1 => GrayImage::from_raw(width, height, pixels).map(DynamicImage::ImageLuma8),
            2 => GrayAlphaImage::from_raw(width, height, pixels).map(DynamicImage::ImageLumaA8),
            3 => RgbImage::from_raw(width, height, pixels).map(DynamicImage::ImageRgb8),
            4 => RgbaImage::from_raw(width, height, pixels).map(DynamicImage::ImageRgba8),
            _ => return Err("this kind of JXL colour is not supported".into()),
        }
    };
    let made = made.ok_or("the decoded JXL is incomplete")?;
    Ok((made, render.duration()))
}
