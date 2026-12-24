//! The drawing carried inside an exported picture, so that the picture can be opened and edited
//! again: a `tEXt` chunk in a PNG, a `<metadata>` element in an SVG. No `egui` here.

use crate::format;

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";
/// The chunk's keyword, with the zero that ends it.
const KEY: &[u8] = b"rsdraw\0";
const OPEN: &str = "<metadata id=\"rsdraw\">";
const CLOSE: &str = "</metadata>";
/// The closing chunk of a PNG: length, name and check sum.
const END: usize = 12;

fn crc(bytes: &[u8]) -> u32 {
    !bytes.iter().fold(!0u32, |crc, &b| (0..8).fold(crc ^ u32::from(b), |c, _| (c >> 1) ^ (0xEDB8_8320 & (c & 1).wrapping_neg())))
}

/// Put `scene` into the PNG file `bytes`, ahead of its closing chunk.
pub fn png(mut bytes: Vec<u8>, scene: &str) -> Result<Vec<u8>, String> {
    let mut chunk = b"tEXt".to_vec();
    chunk.extend_from_slice(KEY);
    chunk.extend_from_slice(format::base64(scene.as_bytes()).as_bytes());
    let length = u32::try_from(chunk.len() - 4).ok().filter(|&n| n <= i32::MAX as u32).ok_or("the drawing is too large to go into the picture")?;
    let at = bytes.len().checked_sub(END).ok_or("the picture could not be made")?;
    let mut whole = length.to_be_bytes().to_vec();
    let check = crc(&chunk);
    whole.append(&mut chunk);
    whole.extend_from_slice(&check.to_be_bytes());
    bytes.splice(at..at, whole);
    Ok(bytes)
}

/// Put `scene` into the SVG file `text`, right after its first line.
pub fn svg(mut text: String, scene: &str) -> String {
    let at = text.find('\n').map_or(0, |i| i + 1);
    text.insert_str(at, &format!("{OPEN}{}{CLOSE}\n", format::base64(scene.as_bytes())));
    text
}

/// The drawing inside a picture file, if it carries one.
pub fn find(bytes: &[u8]) -> Option<String> {
    let data = if let Some(mut rest) = bytes.strip_prefix(PNG) {
        loop {
            let length = u32::from_be_bytes(rest.get(..4)?.try_into().ok()?) as usize;
            let chunk = rest.get(4..length.checked_add(8)?)?;
            if let Some(data) = chunk.strip_prefix(b"tEXt").and_then(|c| c.strip_prefix(KEY)) {
                break std::str::from_utf8(data).ok()?;
            }
            rest = rest.get(length.checked_add(12)?..)?;
        }
    } else {
        let text = std::str::from_utf8(bytes).ok()?;
        let after = &text[text.find(OPEN)? + OPEN.len()..];
        &after[..after.find(CLOSE)?]
    };
    String::from_utf8(format::unbase64(data.trim())?).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_goes_in_comes_out() {
        let empty = [PNG, &[0, 0, 0, 0], b"IEND", &[0xAE, 0x42, 0x60, 0x82]].concat();
        assert_eq!(find(&empty), None);
        assert_eq!(find(&png(empty, "scene \u{e9}").unwrap()).as_deref(), Some("scene \u{e9}"));
        assert_eq!(find(svg("<svg>\n</svg>\n".into(), "scene").as_bytes()).as_deref(), Some("scene"));
        assert_eq!(crc(b"IEND"), 0xAE42_6082);
    }
}
