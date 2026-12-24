//! JPEG XL pictures, read with `jxl-oxide`.

use image::{DynamicImage, GrayAlphaImage, GrayImage, ImageBuffer, RgbImage, RgbaImage};
use jxl_oxide::{AllocTracker, EnumColourEncoding, InitializeResult, JxlImage, RenderingIntent};

/// The most the decoder may hold: the largest picture that is taken in, with room to work.
const MOST_MEMORY: usize = 6 * 1024 * 1024 * 1024;

/// A bare codestream or the boxed file.
pub fn is_jxl(start: &[u8]) -> bool {
    start.starts_with(&[0xFF, 0x0A]) || start.starts_with(&[0, 0, 0, 0x0C, b'J', b'X', b'L', b' ', 0x0D, 0x0A, 0x87, 0x0A])
}

/// The whole file is fed in. `JxlImage::builder().read` stops where the picture data ends, and
/// the Exif and XMP boxes that a JPEG is rebuilt from can come after it.
fn open(bytes: &[u8]) -> Result<JxlImage, String> {
    let bad = |e: Box<dyn std::error::Error + Send + Sync>| format!("the JXL cannot be read: {e}");
    let builder = JxlImage::builder().alloc_tracker(AllocTracker::with_limit(MOST_MEMORY));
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
    let image = open(bytes)?;
    let render = image.render_frame(0).map_err(|e| format!("the JXL cannot be drawn: {e}"))?;
    let mut stream = render.stream();
    let (width, height, channels) = (stream.width(), stream.height(), stream.channels());
    let mut pixels = vec![0u16; width as usize * height as usize * channels as usize];
    stream.write_to_buffer(&mut pixels);
    let made = match channels {
        1 => ImageBuffer::from_raw(width, height, pixels).map(DynamicImage::ImageLuma16),
        2 => ImageBuffer::from_raw(width, height, pixels).map(DynamicImage::ImageLumaA16),
        3 => ImageBuffer::from_raw(width, height, pixels).map(DynamicImage::ImageRgb16),
        4 => ImageBuffer::from_raw(width, height, pixels).map(DynamicImage::ImageRgba16),
        _ => return Err("this kind of JXL colour is not supported".into()),
    };
    made.ok_or_else(|| "the decoded JXL is incomplete".into())
}

fn render(bytes: &[u8], screen: bool) -> Result<DynamicImage, String> {
    let mut image = open(bytes)?;
    if screen && !image.pixel_format().is_grayscale() {
        image.request_color_encoding(EnumColourEncoding::srgb(RenderingIntent::Relative));
    }
    let render = image.render_frame(0).map_err(|e| format!("the JXL cannot be drawn: {e}"))?;
    let mut stream = render.stream();
    let (width, height, channels) = (stream.width(), stream.height(), stream.channels());
    let length = width as usize * height as usize * channels as usize;
    let mut pixels = vec![0u8; length];
    stream.write_to_buffer(&mut pixels);
    let made = match channels {
        1 => GrayImage::from_raw(width, height, pixels).map(DynamicImage::ImageLuma8),
        2 => GrayAlphaImage::from_raw(width, height, pixels).map(DynamicImage::ImageLumaA8),
        3 => RgbImage::from_raw(width, height, pixels).map(DynamicImage::ImageRgb8),
        4 => RgbaImage::from_raw(width, height, pixels).map(DynamicImage::ImageRgba8),
        _ => return Err("this kind of JXL colour is not supported".into()),
    };
    made.ok_or_else(|| "the decoded JXL is incomplete".into())
}
