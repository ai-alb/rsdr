//! Metadata out of JPEG XL and AVIF files, the coded picture left as it is. Both are made of
//! boxes: a length, a name of four letters, the content.

use std::ops::Range;

struct Atom {
    name: [u8; 4],
    all: Range<usize>,
    content: Range<usize>,
}

/// `length` bytes at `at` as a big-endian number; no bytes are 0.
fn number(bytes: &[u8], at: usize, length: usize) -> Option<usize> {
    let digits = bytes.get(at..at.checked_add(length)?)?;
    usize::try_from(digits.iter().fold(0_u64, |n, &b| (n << 8) | u64::from(b))).ok()
}

/// The boxes that fill `within`. `None` if they do not fill it exactly.
fn atoms(bytes: &[u8], within: Range<usize>) -> Option<Vec<Atom>> {
    let mut found = Vec::new();
    let mut at = within.start;
    while at < within.end {
        let (from, size) = match number(bytes, at, 4)? {
            0 => (8, within.end - at),
            1 => (16, number(bytes, at + 8, 8)?),
            n => (8, n),
        };
        let name = bytes.get(at + 4..at + 8)?.try_into().ok()?;
        let end = at.checked_add(size)?;
        if size < from || end > within.end || end > bytes.len() {
            return None;
        }
        found.push(Atom { name, all: at..end, content: at + from..end });
        at = end;
    }
    Some(found)
}

/// A JPEG XL file with only the boxes that draw it: no Exif, XMP, content credentials or
/// JPEG rebuilding data. A bare codestream has no boxes.
pub(super) fn jxl(bytes: &[u8]) -> Option<Vec<u8>> {
    if bytes.starts_with(&[0xFF, 0x0A]) {
        return Some(bytes.to_vec());
    }
    let mut out = Vec::new();
    for atom in atoms(bytes, 0..bytes.len())? {
        if matches!(&atom.name, b"JXL " | b"ftyp" | b"jxll" | b"jxlc" | b"jxlp") {
            out.extend_from_slice(&bytes[atom.all]);
        }
    }
    Some(out)
}

/// Turn a box into an empty one of the same length, so that nothing after it moves.
fn free(out: &mut [u8], atom: &Atom) {
    out[atom.all.start + 4..atom.all.start + 8].copy_from_slice(b"free");
    out[atom.content.clone()].fill(0);
}

/// A still AVIF with everything that is not picture data blanked where it stands (parts are
/// found by their place in the file). `None` if it cannot be followed.
pub(super) fn avif(bytes: &[u8]) -> Option<Vec<u8>> {
    let mut out = bytes.to_vec();
    let mut meta = None;
    for atom in atoms(bytes, 0..bytes.len())? {
        match &atom.name {
            b"ftyp" | b"mdat" => {}
            b"meta" => meta = Some(atom.content),
            // an animation
            b"moov" => return None,
            // XMP or content credentials in a `uuid` box, and whatever else
            _ => free(&mut out, &atom),
        }
    }
    let meta = meta?;
    // four bytes of version and flags come first
    let parts = atoms(bytes, meta.start.checked_add(4)?..meta.end)?;
    for atom in &parts {
        if !matches!(&atom.name, b"hdlr" | b"pitm" | b"iloc" | b"iinf" | b"iprp" | b"iref" | b"idat" | b"dinf" | b"grpl") {
            free(&mut out, atom);
        }
    }
    let part = |name: &[u8]| parts.iter().find(|atom| atom.name.as_slice() == name).map(|atom| atom.content.clone());

    // descriptions among the properties: emptied, but kept, as properties are counted
    if let Some(properties) = part(b"iprp") {
        for container in atoms(bytes, properties)?.iter().filter(|atom| &atom.name == b"ipco") {
            for property in atoms(bytes, container.content.clone())? {
                if matches!(&property.name, b"udes" | b"uuid") {
                    out[property.content].fill(0);
                }
            }
        }
    }

    // the items that are no picture: Exif, XMP
    let list = part(b"iinf")?;
    let count_length = if *bytes.get(list.start)? == 0 { 2 } else { 4 };
    let mut hidden = Vec::new();
    for entry in atoms(bytes, list.start.checked_add(4 + count_length)?..list.end)? {
        let at = entry.content.start;
        let id_length = match *bytes.get(at)? {
            2 => 2,
            3 => 4,
            _ => return None,
        };
        let id = number(bytes, at + 4, id_length)?;
        let kind = at + 4 + id_length + 2;
        if !matches!(bytes.get(kind..kind + 4)?, b"av01" | b"grid" | b"iovl" | b"iden" | b"tmap") {
            hidden.push(id);
        }
        // a name may be that of a file
        for b in out.get_mut(kind + 4..entry.content.end)?.iter_mut().take_while(|b| **b != 0) {
            *b = b' ';
        }
    }

    // where the items are
    let inside = part(b"idat");
    let table = part(b"iloc")?;
    let version = *bytes.get(table.start)?;
    if version > 2 {
        return None;
    }
    let (first, second) = (*bytes.get(table.start + 4)?, *bytes.get(table.start + 5)?);
    let (offset_length, length_length, base_length) = (usize::from(first >> 4), usize::from(first & 15), usize::from(second >> 4));
    let index_length = if version == 0 { 0 } else { usize::from(second & 15) };
    let id_length = if version < 2 { 2 } else { 4 };
    let mut at = table.start + 6;
    let mut take = |length: usize| -> Option<usize> {
        let value = number(bytes, at, length)?;
        at += length;
        (at <= table.end).then_some(value)
    };
    let (mut drawn, mut blank) = (Vec::new(), Vec::new());
    for _ in 0..take(id_length)? {
        let id = take(id_length)?;
        let method = if version == 0 { 0 } else { take(2)? & 15 };
        // another file
        if take(2)? != 0 {
            return None;
        }
        let base = take(base_length)?;
        for _ in 0..take(2)? {
            take(index_length)?;
            let offset = take(offset_length)?;
            let length = take(length_length)?;
            let space = match method {
                0 => 0..bytes.len(),
                1 => inside.clone()?,
                _ => return None,
            };
            let from = space.start.checked_add(base)?.checked_add(offset)?;
            let end = from.checked_add(length)?;
            // no length means all the rest
            if length == 0 || end > space.end {
                return None;
            }
            let list = if hidden.contains(&id) { &mut blank } else { &mut drawn };
            list.push(from..end);
        }
    }
    // never at the cost of the picture
    if blank.iter().any(|a: &Range<usize>| drawn.iter().any(|b: &Range<usize>| a.start < b.end && b.start < a.end)) {
        return None;
    }
    for range in blank {
        out[range].fill(0);
    }
    Some(out)
}
