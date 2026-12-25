//! Pictures that go out inside an export: nothing about the camera, the place or the file goes
//! along, and no hidden part of a cropped one.

use std::borrow::Cow;

use image::metadata::Orientation;

use super::{decoder, jxl, Picture};

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";

impl Picture {
    /// The same picture without EXIF, text and file name, cut to `window` if there is one.
    /// The first flag says whether it was cut, the second that it was an animation too large to
    /// cut as one. An SVG stays as it is.
    pub fn cleaned(&self, window: Option<[f64; 4]>) -> Result<(Self, bool, bool), String> {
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
        let bytes = match bare(source) {
            Some(bytes) => bytes.into_owned(),
            // one that cannot be walked through would take its metadata along: pixels only
            None if jpeg.is_some() || matches!(self.kind(), "JPG" | "PNG") => self.cut([0.0, 0.0, 1.0, 1.0])?,
            None => self.bytes.clone(),
        };
        Ok((Self::new(bytes)?, false, false))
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

/// Without APP1 (EXIF, XMP), APP13, comments, and anything after the end of the picture.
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
                if !matches!(marker, 0xE1 | 0xED | 0xFE) {
                    out.extend_from_slice(segment);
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

/// Without text, EXIF and time chunks, and anything after the end.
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
        if !matches!(name, b"tEXt" | b"zTXt" | b"iTXt" | b"eXIf" | b"tIME") {
            out.extend_from_slice(chunk);
        }
        if name == b"IEND" {
            return Some(out);
        }
        at = end;
    }
}
