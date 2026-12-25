//! The drawing carried inside an exported picture, so that the picture can be opened and edited
//! again: a `tEXt` chunk in a PNG, a `<metadata>` element in an SVG. Excalidraw's exports carry
//! theirs the same way, packed with zlib; those are read, never written. No `egui` here.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use crate::doc::Element;
use crate::format;
use crate::picture::Picture;

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";
/// The chunk's keyword, with the zero that ends it.
const KEY: &[u8] = b"rsdraw\0";
const OPEN: &str = "<metadata id=\"rsdraw\">";
const CLOSE: &str = "</metadata>";
/// The closing chunk of a PNG: length, name and check sum.
const END: usize = 12;
/// Excalidraw's keyword in a PNG and its payload mark in an SVG.
const THEIRS: &str = "application/vnd.excalidraw+json";
/// The most a packed scene may unpack to: a small file must not fill the memory.
const MOST: usize = 256 * 1024 * 1024;

pub(crate) fn crc(bytes: &[u8]) -> u32 {
    !bytes.iter().fold(!0u32, |crc, &b| (0..8).fold(crc ^ u32::from(b), |c, _| (c >> 1) ^ (0xEDB8_8320 & (c & 1).wrapping_neg())))
}

/// The elements as they go into an exported picture: a cropped picture as the part that shows,
/// and no picture with its EXIF, text or file name. The number is of animations too large to
/// cut as such, which have only their first frame.
pub fn clean(elements: &[Arc<Element>]) -> Result<(Vec<Arc<Element>>, usize), String> {
    let mut stills = 0;
    let mut made: HashMap<(u64, Option<[u64; 4]>), (Arc<Picture>, bool)> = HashMap::new();
    let shapes = elements
        .iter()
        .map(|e| {
            let Some(picture) = &e.picture else { return Ok(e.clone()) };
            let key = (picture.id, e.crop.map(|window| window.map(f64::to_bits)));
            let (new, cut) = match made.get(&key) {
                Some(done) => Clone::clone(done),
                None => {
                    let (new, cut, stilled) = cleaned(picture, e.crop).map_err(|why| format!("{}: {why}", picture.label()))?;
                    stills += usize::from(stilled);
                    let done = (new, cut);
                    made.insert(key, done.clone());
                    done
                }
            };
            let mut element = Element::clone(e);
            element.picture = Some(new);
            if cut {
                element.crop = None;
            }
            Ok(Arc::new(element))
        })
        .collect::<Result<_, String>>()?;
    Ok((shapes, stills))
}

/// An animation and the window it was cut to, what came out, and whether only a still did.
type Kept = ((u64, [u64; 4]), Arc<Picture>, bool);

/// `Picture::cleaned`, keeping the last few cut animations: the export window makes the file
/// over and over to learn its size.
fn cleaned(picture: &Picture, window: Option<[f64; 4]>) -> Result<(Arc<Picture>, bool, bool), String> {
    static CUTS: Mutex<Vec<Kept>> = Mutex::new(Vec::new());
    let Some(moving) = window.filter(|_| picture.stays_moving()) else {
        let (new, cut, stilled) = picture.cleaned(window)?;
        return Ok((Arc::new(new), cut, stilled));
    };
    // held while cutting, so only one thread at a time holds all those frames
    let mut cuts = CUTS.lock().unwrap_or_else(PoisonError::into_inner);
    let key = (picture.id, moving.map(f64::to_bits));
    if let Some((_, new, stilled)) = cuts.iter().find(|kept| kept.0 == key) {
        return Ok((new.clone(), true, *stilled));
    }
    let (new, cut, stilled) = picture.cleaned(window)?;
    let new = Arc::new(new);
    if cuts.len() >= 4 {
        cuts.remove(0);
    }
    cuts.push((key, new.clone(), stilled));
    Ok((new, cut, stilled))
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

/// The text of the PNG's `tEXt` chunk named `key` (the keyword with its closing zero).
fn chunk<'a>(mut rest: &'a [u8], key: &[u8]) -> Option<&'a [u8]> {
    loop {
        let length = u32::from_be_bytes(rest.get(..4)?.try_into().ok()?) as usize;
        let chunk = rest.get(4..length.checked_add(8)?)?;
        if let Some(data) = chunk.strip_prefix(b"tEXt").and_then(|c| c.strip_prefix(key)) {
            return Some(data);
        }
        rest = rest.get(length.checked_add(12)?..)?;
    }
}

/// The drawing inside a picture file, if it carries one: ours, or an Excalidraw scene.
pub fn find(bytes: &[u8]) -> Option<String> {
    if let Some(rest) = bytes.strip_prefix(PNG) {
        if let Some(data) = chunk(rest, KEY) {
            return plain(std::str::from_utf8(data).ok()?);
        }
        let key = [THEIRS.as_bytes(), &[0]].concat();
        // a `tEXt` chunk holds Latin-1: each byte is the character of the same number
        return unpack(&latin(chunk(rest, &key)?));
    }
    let text = std::str::from_utf8(bytes).ok()?;
    if let Some(at) = text.find(OPEN) {
        let after = &text[at + OPEN.len()..];
        return plain(&after[..after.find(CLOSE)?]);
    }
    if !text.contains(&format!("payload-type:{THEIRS}")) {
        return None;
    }
    let after = text.split_once("<!-- payload-start -->")?.1;
    let data = format::unbase64(after.split_once("<!-- payload-end -->")?.0.trim())?;
    // version 2 holds a byte a character, version 1 (unmarked) holds UTF-8
    let json = if text.contains("<!-- payload-version:2 -->") { latin(&data) } else { String::from_utf8(data).ok()? };
    unpack(&json)
}

fn plain(data: &str) -> Option<String> {
    String::from_utf8(format::unbase64(data.trim())?).ok()
}

fn latin(bytes: &[u8]) -> String {
    bytes.iter().map(|&b| char::from(b)).collect()
}

/// Excalidraw's wrapper (`data/encode.ts`): `encoded` holds a byte a character, zlib when
/// `compressed`. Its oldest files hold the scene itself, unwrapped.
fn unpack(json: &str) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(json).ok()?;
    let Some(encoded) = value.get("encoded") else {
        return (value.get("type")?.as_str()? == "excalidraw").then(|| json.to_string());
    };
    if value.get("encoding")?.as_str()? != "bstring" {
        return None;
    }
    let bytes: Vec<u8> = encoded.as_str()?.chars().map(u8::try_from).collect::<Result<_, _>>().ok()?;
    let bytes = if value.get("compressed")?.as_bool()? { miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(&bytes, MOST).ok()? } else { bytes };
    String::from_utf8(bytes).ok()
}
