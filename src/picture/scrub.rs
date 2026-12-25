//! Pictures that go out inside an export: nothing about the camera, the place or the file goes
//! along, and no hidden part of a cropped one.

use std::borrow::Cow;

use image::metadata::Orientation;

use super::{decoder, jxl, Picture};

mod boxes;

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";

impl Picture {
    /// The same picture without EXIF, text and file name, cut to `window` if there is one.
    /// The first flag says whether it was cut, the second that it was an animation too large to
    /// cut as one. An SVG stays as it is, whole.
    pub fn cleaned(&self, window: Option<[f64; 4]>) -> Result<(Self, bool, bool), String> {
        // a decoder that panics on a bad file must end as a message
        super::caught(std::panic::AssertUnwindSafe(|| self.clean(window))).unwrap_or_else(|_| Err("the picture could not be read".into()))
    }

    fn clean(&self, window: Option<[f64; 4]>) -> Result<(Self, bool, bool), String> {
        if self.vector {
            return Ok((Self::new(self.bytes.clone())?, false, false));
        }
        if let Some(window) = window {
            let (bytes, stilled) = self.cut_moving(window)?;
            return Ok((Self::new(bytes)?, true, stilled));
        }
        // a JXL made from a JPEG holds all that the JPEG did
        let jpeg = if jxl::is_jxl(&self.bytes) { jxl::rebuilt_jpeg(&self.bytes) } else { None };
        let source = jpeg.as_deref().unwrap_or(&self.bytes);
        let walked = bare(source).map(Cow::into_owned).or_else(|| match self.kind() {
            "GIF" => gif(source),
            // without its EXIF a still one would lose its turn: pixels then
            "WebP" if self.moves() || matches!(decoder(source), Ok((_, Orientation::NoTransforms))) => webp(source),
            "AVIF" => boxes::avif(&self.bytes),
            "JXL" => boxes::jxl(&self.bytes),
            _ => None,
        });
        let (bytes, stilled) = match walked {
            Some(bytes) => (bytes, false),
            // a file that cannot be walked through would take its metadata along: pixels only
            None => self.cut_moving([0.0, 0.0, 1.0, 1.0])?,
        };
        Ok((Self::new(bytes)?, false, stilled))
    }
}

/// A JPEG or PNG without its metadata, turned as before; the colour profile stays. `None` for
/// any other kind, or a file that cannot be walked through.
pub(super) fn bare(bytes: &[u8]) -> Option<Cow<'_, [u8]>> {
    let turn = decoder(bytes).ok()?.1;
    if bytes.starts_with(&[0xFF, 0xD8]) {
        jpeg(bytes, turn).map(Cow::Owned)
    } else if bytes.starts_with(PNG) {
        png(bytes, turn).map(Cow::Owned)
    } else {
        None
    }
}

/// An EXIF block that says how to turn the picture, and nothing else.
fn exif(turn: Orientation) -> [u8; 26] {
    let mut tiff = [0; 26];
    // header, one entry (tag 0x0112, a short, one of them), no further list
    tiff[..18].copy_from_slice(b"II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0");
    tiff[18] = turn.to_exif();
    tiff
}

/// Only what draws the picture: of the application segments the JFIF header (without its
/// thumbnail), the colour profile and Adobe's colour transform. No comments, and nothing after
/// the end of the picture.
fn jpeg(bytes: &[u8], turn: Orientation) -> Option<Vec<u8>> {
    let mut out = vec![0xFF, 0xD8];
    if turn != Orientation::NoTransforms {
        // the length counts itself, `Exif\0\0` and the block
        out.extend_from_slice(&[0xFF, 0xE1, 0, 34]);
        out.extend_from_slice(b"Exif\0\0");
        out.extend_from_slice(&exif(turn));
    }
    let mut at = 2;
    loop {
        if *bytes.get(at)? != 0xFF {
            return None;
        }
        let marker = *bytes.get(at + 1)?;
        match marker {
            // filling
            0xFF => at += 1,
            0xD9 => {
                out.extend_from_slice(&[0xFF, 0xD9]);
                return Some(out);
            }
            0x01 | 0xD0..=0xD7 => {
                out.extend_from_slice(&[0xFF, marker]);
                at += 2;
            }
            _ => {
                let length = usize::from(u16::from_be_bytes([*bytes.get(at + 2)?, *bytes.get(at + 3)?]));
                let mut end = at.checked_add(2 + length)?;
                let segment = bytes.get(at..end)?;
                match marker {
                    0xE0 => {
                        if segment.len() >= 18 && segment[4..].starts_with(b"JFIF\0") {
                            out.extend_from_slice(&[0xFF, 0xE0, 0, 16]);
                            out.extend_from_slice(&segment[4..16]);
                            out.extend_from_slice(&[0, 0]);
                        }
                    }
                    0xE2 if segment.get(4..).is_some_and(|data| data.starts_with(b"ICC_PROFILE\0")) => out.extend_from_slice(segment),
                    0xEE => out.extend_from_slice(segment),
                    0xE1..=0xEF | 0xFE => {}
                    _ => out.extend_from_slice(segment),
                }
                // picture data follows a scan header, up to the next marker
                if marker == 0xDA {
                    let data = end;
                    while !(*bytes.get(end)? == 0xFF && !matches!(*bytes.get(end + 1)?, 0x00 | 0xD0..=0xD7)) {
                        end += 1;
                    }
                    out.extend_from_slice(&bytes[data..end]);
                }
                at = end;
            }
        }
    }
}

/// Only the chunks that draw the picture (animation included), and nothing after the end.
fn png(bytes: &[u8], turn: Orientation) -> Option<Vec<u8>> {
    let mut out = PNG.to_vec();
    let mut turned = turn == Orientation::NoTransforms;
    let mut at = PNG.len();
    loop {
        let head = bytes.get(at..at + 8)?;
        let length = u32::from_be_bytes([head[0], head[1], head[2], head[3]]) as usize;
        let end = at.checked_add(length)?.checked_add(12)?;
        let chunk = bytes.get(at..end)?;
        let name = &head[4..];
        if name == b"IDAT" && !turned {
            let mut data = b"eXIf".to_vec();
            data.extend_from_slice(&exif(turn));
            out.extend_from_slice(&26u32.to_be_bytes());
            out.extend_from_slice(&data);
            out.extend_from_slice(&crate::embed::crc(&data).to_be_bytes());
            turned = true;
        }
        if matches!(name, b"IHDR" | b"PLTE" | b"IDAT" | b"IEND" | b"tRNS" | b"gAMA" | b"cHRM" | b"sRGB" | b"iCCP" | b"sBIT" | b"cICP" | b"mDCv" | b"cLLi" | b"bKGD" | b"pHYs" | b"acTL" | b"fcTL" | b"fdAT") {
            out.extend_from_slice(chunk);
        }
        if name == b"IEND" {
            return Some(out);
        }
        at = end;
    }
}

/// A GIF without comments, plain text and application blocks other than the loop count and the
/// colour profile. `None` if it cannot be walked through.
fn gif(bytes: &[u8]) -> Option<Vec<u8>> {
    // a colour table follows when the top bit is set; its size is in the low three
    let table = |flags: u8| if flags & 0x80 == 0 { 0 } else { 3usize << ((flags & 7) + 1) };
    // past a chain of sub-blocks, which a zero length ends
    let past = |mut at: usize| -> Option<usize> {
        loop {
            let length = usize::from(*bytes.get(at)?);
            at += 1 + length;
            if length == 0 {
                return Some(at);
            }
        }
    };
    if !bytes.starts_with(b"GIF8") {
        return None;
    }
    let mut at = 13 + table(*bytes.get(10)?);
    let mut out = bytes.get(..at)?.to_vec();
    loop {
        match *bytes.get(at)? {
            0x3B => {
                out.push(0x3B);
                return Some(out);
            }
            0x2C => {
                // the descriptor, its table and the smallest code size, then the data
                let end = past(at + 11 + table(*bytes.get(at + 9)?))?;
                out.extend_from_slice(bytes.get(at..end)?);
                at = end;
            }
            0x21 => {
                let label = *bytes.get(at + 1)?;
                let end = past(at + 2)?;
                let block = bytes.get(at..end)?;
                let name = block.get(3..14);
                let wanted = [b"NETSCAPE2.0", b"ANIMEXTS1.0", b"ICCRGBG1012"].iter().any(|n| name == Some(n.as_slice()));
                if label == 0xF9 || (label == 0xFF && wanted) {
                    out.extend_from_slice(block);
                }
                at = end;
            }
            _ => return None,
        }
    }
}

/// A WebP with only the chunks that draw it: no EXIF, XMP or others. `None` if it cannot be
/// walked through.
fn webp(bytes: &[u8]) -> Option<Vec<u8>> {
    if bytes.get(..4)? != b"RIFF" || bytes.get(8..12)? != b"WEBP" {
        return None;
    }
    let size = u32::from_le_bytes(bytes.get(4..8)?.try_into().ok()?) as usize;
    let end = size.checked_add(8)?.min(bytes.len());
    let mut out = bytes[..12].to_vec();
    let mut at = 12;
    while at + 8 <= end {
        let name = bytes.get(at..at + 4)?;
        let length = u32::from_le_bytes(bytes.get(at + 4..at + 8)?.try_into().ok()?) as usize;
        // chunks start at even places
        let next = at.checked_add(8)?.checked_add(length)?.checked_add(length & 1)?;
        if matches!(name, b"VP8X" | b"ICCP" | b"ANIM" | b"ANMF" | b"ALPH" | b"VP8 " | b"VP8L") {
            let from = out.len();
            out.extend_from_slice(bytes.get(at..at.checked_add(8)?.checked_add(length)?)?);
            if length & 1 == 1 {
                out.push(0);
            }
            if name == b"VP8X" {
                // the flags no longer say EXIF or XMP
                *out.get_mut(from + 8)? &= !0x0C;
            }
        }
        at = next;
    }
    let size = u32::try_from(out.len() - 8).ok()?;
    out[4..8].copy_from_slice(&size.to_le_bytes());
    Some(out)
}
