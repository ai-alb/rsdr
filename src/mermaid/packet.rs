//! A Mermaid `packet` / `packet-beta` as ordinary shapes: fields as boxes in rows of 32 bits, a
//! field that runs past a row's end going on in the next. All one group.

use vello_common::kurbo::Point;

use super::{label, sheet::Sheet};
use crate::doc::{Fill, Shape, Style};

const ROW_BITS: usize = 32;
/// Bits in the whole packet.
const MOST_BITS: usize = 4096;
const BIT: f64 = 24.0;
const HIGH: f64 = 44.0;
const APART: f64 = 30.0;

/// `0-15: "Name"`, `16: "Name"` or `+8: "Name"` (8 bits from where the last one ended):
/// first bit, last bit, name.
fn field(line: &str, next: usize) -> Option<(usize, usize, String)> {
    let (bits, name) = line.split_once(':')?;
    let bits = bits.trim();
    let number = |t: &str| t.trim().parse::<usize>().ok().filter(|&n| n <= MOST_BITS);
    let (first, last) = if let Some(count) = bits.strip_prefix('+') {
        (next, next + number(count)?.checked_sub(1)?)
    } else if let Some((first, last)) = bits.split_once('-') {
        (number(first)?, number(last)?)
    } else {
        let one = number(bits)?;
        (one, one)
    };
    (first <= last && last < MOST_BITS).then(|| (first, last, label(name)))
}

pub(super) fn shapes<'a>(lines: impl Iterator<Item = &'a str>, style: Style) -> Result<(Sheet, bool), &'static str> {
    let mut title = String::new();
    let mut fields = Vec::new();
    let (mut next, mut lost) = (0, false);
    for line in lines {
        if let Some(rest) = line.strip_prefix("title ") {
            title = label(rest);
        } else if let Some((first, last, name)) = field(line, next).filter(|f| f.0 >= next) {
            // bits do not overlap, so their number bounds the number of fields
            next = last + 1;
            fields.push((first, last, name));
        } else {
            lost = true;
        }
    }
    if fields.is_empty() {
        return Err("there are no fields in it");
    }
    let mut sheet = Sheet::new(style);
    let plain = sheet.plain();
    if !title.is_empty() {
        sheet.text(&title, Point::new(BIT * ROW_BITS as f64 / 2.0, -APART - 10.0), (0.5, 0.5), 20.0);
    }
    for (n, (first, last, name)) in fields.iter().enumerate() {
        let own = Style { fill: Fill::Solid, fill_color: super::sheet::colour(n), ..plain };
        for row in first / ROW_BITS..=last / ROW_BITS {
            let from = (*first).max(row * ROW_BITS);
            let to = (*last).min(row * ROW_BITS + ROW_BITS - 1);
            let y = row as f64 * (HIGH + APART);
            let x0 = (from % ROW_BITS) as f64 * BIT;
            let x1 = (to % ROW_BITS + 1) as f64 * BIT;
            sheet.boxed(name, Point::new(x0, y), Point::new(x1, y + HIGH), own);
            sheet.text(&from.to_string(), Point::new(x0 + 2.0, y - 2.0), (0.0, 1.0), 12.0);
            if to > from {
                sheet.text(&to.to_string(), Point::new(x1 - 2.0, y - 2.0), (1.0, 1.0), 12.0);
            }
        }
    }
    Ok((sheet, lost))
}
