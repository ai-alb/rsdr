//! AVIF pictures: size and turn from the file's boxes, pixels from `avif-decode`.
//! No `egui` here, so it can be tested on its own.

use image::metadata::Orientation;
use image::{DynamicImage, ImageBuffer};

/// Whether the first bytes are those of an AVIF file (still or animated).
pub fn is_avif(start: &[u8]) -> bool {
    start.get(4..8) == Some(b"ftyp".as_slice()) && matches!(start.get(8..12), Some(b"avif" | b"avis"))
}

/// Width and height as stored, and how to turn them. Nothing is decoded.
pub fn header(bytes: &[u8]) -> Result<(u32, u32, Orientation), String> {
    if bytes.get(8..12) == Some(b"avis".as_slice()) {
        return Err("animated AVIF is not supported".into());
    }
    let data = avif_parse::read_avif(&mut &bytes[..]).map_err(|e| e.to_string())?;
    let colour = data.primary_item_metadata().map_err(|e| e.to_string())?;
    let size = (colour.max_frame_width.get(), colour.max_frame_height.get());
    // the see-through part is decoded too: it must not be larger than what was checked
    if let Some(alpha) = data.alpha_item_metadata().map_err(|e| e.to_string())? {
        if (alpha.max_frame_width.get(), alpha.max_frame_height.get()) != size {
            return Err("the see-through part of the AVIF has another size".into());
        }
    }
    Ok((size.0, size.1, turn(bytes)))
}

/// The pixels as stored, eight bits for each channel.
pub fn decode(bytes: &[u8]) -> Result<DynamicImage, String> {
    read(bytes, false)
}

/// The pixels as stored; with `deep`, a picture of 10 or 12 bits stays at sixteen.
pub fn read(bytes: &[u8], deep: bool) -> Result<DynamicImage, String> {
    use avif_decode::Image;

    let image = avif_decode::Decoder::from_avif(bytes).and_then(avif_decode::Decoder::to_image).map_err(|e| e.to_string())?;
    match image {
        Image::Rgb8(i) => flat(i.width(), i.height(), i.pixels().flat_map(|p| [p.r, p.g, p.b])).map(DynamicImage::ImageRgb8),
        Image::Rgb16(i) if deep => flat(i.width(), i.height(), i.pixels().flat_map(|p| [p.r, p.g, p.b])).map(DynamicImage::ImageRgb16),
        Image::Rgb16(i) => flat(i.width(), i.height(), i.pixels().flat_map(|p| [high(p.r), high(p.g), high(p.b)])).map(DynamicImage::ImageRgb8),
        Image::Rgba8(i) => flat(i.width(), i.height(), i.pixels().flat_map(|p| [p.r, p.g, p.b, p.a])).map(DynamicImage::ImageRgba8),
        Image::Rgba16(i) if deep => flat(i.width(), i.height(), i.pixels().flat_map(|p| [p.r, p.g, p.b, p.a])).map(DynamicImage::ImageRgba16),
        Image::Rgba16(i) => flat(i.width(), i.height(), i.pixels().flat_map(|p| [high(p.r), high(p.g), high(p.b), high(p.a)])).map(DynamicImage::ImageRgba8),
        Image::Gray8(i) => flat(i.width(), i.height(), i.pixels().map(|p| p.value())).map(DynamicImage::ImageLuma8),
        Image::Gray16(i) if deep => flat(i.width(), i.height(), i.pixels().map(|p| p.value())).map(DynamicImage::ImageLuma16),
        Image::Gray16(i) => flat(i.width(), i.height(), i.pixels().map(|p| high(p.value()))).map(DynamicImage::ImageLuma8),
    }
}

/// The colour profile of the main picture (`colr` of type `prof` or `rICC`), if it has one.
pub fn profile(bytes: &[u8]) -> Option<Vec<u8>> {
    main_properties(bytes)?.into_iter().find_map(|(name, content)| {
        let profile = name == b"colr" && matches!(content.get(..4), Some(b"prof" | b"rICC"));
        profile.then(|| content[4..].to_vec())
    })
}

/// The upper eight of sixteen bits.
fn high(v: u16) -> u8 {
    (v >> 8) as u8
}

fn flat<P: image::Pixel>(width: usize, height: usize, samples: impl Iterator<Item = P::Subpixel>) -> Result<ImageBuffer<P, Vec<P::Subpixel>>, String> {
    ImageBuffer::from_raw(width as u32, height as u32, samples.collect()).ok_or_else(|| "the decoded AVIF is incomplete".into())
}

/// The boxes in `data`: name and content. Stops at the first one that does not fit.
fn boxes(mut data: &[u8]) -> impl Iterator<Item = (&[u8], &[u8])> {
    std::iter::from_fn(move || {
        let size = number(data, 0, 4)?;
        let name = data.get(4..8)?;
        let (from, size) = match size {
            0 => (8, data.len()),
            1 => (16, number(data, 8, 8)?),
            n => (8, n),
        };
        let content = data.get(from..size)?;
        data = &data[size..];
        Some((name, content))
    })
}

fn child<'a>(data: &'a [u8], name: &[u8]) -> Option<&'a [u8]> {
    boxes(data).find(|(n, _)| *n == name).map(|(_, content)| content)
}

/// `length` bytes at `at` as a big-endian number.
fn number(data: &[u8], at: usize, length: usize) -> Option<usize> {
    let bytes = data.get(at..at.checked_add(length)?)?;
    usize::try_from(bytes.iter().fold(0_u64, |n, &b| (n << 8) | u64::from(b))).ok()
}

/// The turn (`irot`) and mirroring (`imir`) of the main picture; none where they cannot be read.
fn turn(bytes: &[u8]) -> Orientation {
    let (angle, axis) = transforms(bytes).unwrap_or((0, None));
    orientation(angle, axis)
}

fn transforms(bytes: &[u8]) -> Option<(u8, Option<u8>)> {
    let (mut angle, mut axis) = (0, None);
    for (name, content) in main_properties(bytes)? {
        match name {
            b"irot" => angle = content.first()? & 3,
            b"imir" => axis = Some(content.first()? & 1),
            _ => {}
        }
    }
    Some((angle, axis))
}

/// The property boxes of the main picture, name and content.
fn main_properties(bytes: &[u8]) -> Option<Vec<(&[u8], &[u8])>> {
    // `meta` starts with four bytes of version and flags
    let meta = child(bytes, b"meta")?.get(4..)?;
    let pitm = child(meta, b"pitm")?;
    let main = number(pitm, 4, if *pitm.first()? == 0 { 2 } else { 4 })?;
    let iprp = child(meta, b"iprp")?;
    let properties: Vec<_> = boxes(child(iprp, b"ipco")?).collect();
    let mut own = Vec::new();
    for (_, ipma) in boxes(iprp).filter(|(name, _)| *name == b"ipma") {
        let id_bytes = if *ipma.first()? == 0 { 2 } else { 4 };
        let index_bytes = if ipma.get(3)? & 1 == 0 { 1 } else { 2 };
        let mut at = 8;
        for _ in 0..number(ipma, 4, 4)? {
            let id = number(ipma, at, id_bytes)?;
            let count = number(ipma, at + id_bytes, 1)?;
            at += id_bytes + 1;
            for _ in 0..count {
                // the top bit says whether the property is essential
                let index = number(ipma, at, index_bytes)? & ((1 << (8 * index_bytes - 1)) - 1);
                at += index_bytes;
                if id != main || index == 0 {
                    continue;
                }
                if let Some(&property) = properties.get(index - 1) {
                    own.push(property);
                }
            }
        }
    }
    Some(own)
}

/// `angle` quarter turns against the clock, then the mirroring: axis 0 exchanges top and
/// bottom, axis 1 left and right.
fn orientation(angle: u8, axis: Option<u8>) -> Orientation {
    use Orientation::*;

    let clockwise = usize::from((4 - angle % 4) % 4);
    let mirrored = [FlipHorizontal, Rotate90FlipH, FlipVertical, Rotate270FlipH];
    match axis {
        None => [NoTransforms, Rotate90, Rotate180, Rotate270][clockwise],
        Some(1) => mirrored[clockwise],
        // top to bottom is a half turn and then left to right
        Some(_) => mirrored[(clockwise + 2) % 4],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn boxed(name: &[u8], content: &[u8]) -> Vec<u8> {
        let mut out = (content.len() as u32 + 8).to_be_bytes().to_vec();
        out.extend_from_slice(name);
        out.extend_from_slice(content);
        out
    }

    /// The boxes of a file whose item 1 has the given turn and mirroring.
    fn file(angle: u8, axis: u8) -> Vec<u8> {
        let pitm = boxed(b"pitm", &[0, 0, 0, 0, 0, 1]);
        let ipco = boxed(b"ipco", &[boxed(b"irot", &[angle]), boxed(b"imir", &[axis])].concat());
        // one entry: item 1 with two properties, the first marked essential
        let ipma = boxed(b"ipma", &[0, 0, 0, 0, 0, 0, 0, 1, 0, 1, 2, 0x81, 2]);
        let iprp = boxed(b"iprp", &[ipco, ipma].concat());
        boxed(b"meta", &[vec![0; 4], pitm, iprp].concat())
    }

    #[test]
    fn turn_and_mirroring_of_the_main_picture_are_read() {
        assert_eq!(transforms(&file(1, 0)), Some((1, Some(0))));
        assert_eq!(transforms(&file(3, 1)), Some((3, Some(1))));
        assert_eq!(transforms(b"short"), None);
        assert_eq!(turn(&[0, 0, 0, 3, 0, 0, 0, 0]), Orientation::NoTransforms);
    }

    #[test]
    fn orientations_follow_exif_numbers() {
        // libavif: Exif 2 = axis 1, 3 = angle 2, 4 = axis 0, 6 = angle 3, 8 = angle 1
        assert_eq!(orientation(0, Some(1)), Orientation::FlipHorizontal);
        assert_eq!(orientation(2, None), Orientation::Rotate180);
        assert_eq!(orientation(0, Some(0)), Orientation::FlipVertical);
        assert_eq!(orientation(3, None), Orientation::Rotate90);
        assert_eq!(orientation(1, None), Orientation::Rotate270);
    }

    #[test]
    fn avif_is_told_by_its_first_bytes() {
        assert!(is_avif(b"\0\0\0\x1cftypavif"));
        assert!(!is_avif(b"\0\0\0\x1cftypheic"));
        assert!(!is_avif(b"short"));
    }
}
