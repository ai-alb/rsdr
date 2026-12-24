//! The sticky note, after Excalidraw's: a square of paper with its date in the bottom right
//! corner. Its letters shrink to stay on it, and once they are as small as they may get the
//! note grows taller.

use vello_common::kurbo::{Point, Rect, Vec2};

use crate::doc::Element;
use crate::shapes::Rgb;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Note {
    /// The day it was made, as year * 10000 + month * 100 + day; 0: not known.
    pub day: u32,
    /// The height it was given. Letters that need more make it taller, only while they do.
    pub base: f64,
}

/// Side of a note put down with a click.
pub const SIDE: f64 = 250.0;
/// Smallest width and height a note is made or resized to.
pub const LEAST: f64 = 75.0;
pub const PAPER: Rgb = [255, 223, 107];
/// Black at 16 % on white.
pub const SHADE: Rgb = [214, 214, 214];
/// How far the shadow lies down and to the right.
pub const SHADOW: f64 = 3.0;
/// The paper's corners, as Excalidraw rounds a note: far less than a rectangle's.
pub fn corner_radius(r: Rect) -> f64 {
    (r.width().min(r.height()) * 0.04).min(16.0)
}

/// Space between the paper's edge and the letters.
pub const PAD: f64 = 16.0;
/// Height of the row the date stands in.
pub const FOOTER: f64 = 20.0;
/// Letters shrink no further than this, or than the size chosen if that is smaller.
const SMALLEST: f64 = 16.0;
const STEP: f64 = 2.0;
/// The date's letter height unless another is chosen, and the range to choose from.
pub const DATE: f64 = 12.0;
pub const DATE_SIZES: (f64, f64) = (8.0, 48.0);

/// Height of the row the date stands in: it grows with larger date letters.
pub fn footer(date: f64) -> f64 {
    FOOTER + (date - DATE).max(0.0) * 1.25
}

/// The size a note's letters are drawn at: the largest step down from the size chosen at which
/// they fit the height the note was given.
pub fn size(e: &Element) -> f64 {
    let chosen = e.style.size;
    let Some(note) = e.note else { return chosen };
    if e.text.is_empty() {
        return chosen;
    }
    let least = SMALLEST.min(chosen);
    let (room, high) = (crate::label::room(e), note.base - 2.0 * PAD - footer(e.style.date_size));
    let at = |step: u32| (chosen - f64::from(step) * STEP).max(least);
    let (mut low, mut top) = (0, ((chosen - least) / STEP).ceil() as u32);
    while low < top {
        let half = (low + top) / 2;
        if crate::text::wrapped_height(&e.text, e.style.face, at(half), room) <= high {
            top = half;
        } else {
            low = half + 1;
        }
    }
    at(low)
}

/// Make the note as tall as its letters need, never lower than it was given, keeping its top
/// edge where it is, turned or not.
pub fn fit(e: &mut Element) {
    let Some(note) = e.note else { return };
    let need = if e.text.is_empty() { 0.0 } else { crate::text::wrapped_height(&e.text, e.style.face, size(e), crate::label::room(e)) + 2.0 * PAD + footer(e.style.date_size) };
    let rect = e.rect();
    let high = need.max(note.base);
    let half = (high - rect.height()) / 2.0;
    if half.abs() < 1e-9 {
        return;
    }
    let centre = rect.center() + Vec2::new(-e.angle.sin() * half, e.angle.cos() * half);
    let new = Rect::from_center_size(centre, (rect.width(), high));
    (e.from, e.to) = (new.origin(), Point::new(new.x1, new.y1));
}

/// A resize by `x` and `y` has been made: the height dragged is the new base, a drag that keeps
/// the proportions scales the letters too, and the note stays big enough to hold them.
pub fn resized(e: &mut Element, x: f64, y: f64) {
    let Some(mut note) = e.note else { return };
    let (x, y) = (x.abs(), y.abs());
    if (x - y).abs() < 1e-9 {
        e.style.size = (e.style.size * x).clamp(crate::doc::TEXT_SIZES.0, crate::doc::TEXT_SIZES.1);
    }
    let rect = e.rect();
    let wide = rect.width().max(LEAST);
    if (y - 1.0).abs() > 1e-9 {
        note.base = rect.height().max(LEAST);
    }
    (e.from, e.to) = (rect.origin(), Point::new(rect.x0 + wide, rect.y1));
    e.note = Some(note);
    fit(e);
}

/// The smallest width and height a drag makes: one line of letters at the size chosen.
pub fn smallest(size: f64, date: f64) -> Vec2 {
    let line = (size * 1.25).ceil();
    Vec2::new(LEAST.max(line + 2.0 * PAD), LEAST.max(line + 2.0 * PAD + footer(date)))
}

pub fn today() -> u32 {
    // SAFETY: takes nothing and only returns the clock
    let now = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    u32::from(now.wYear) * 10_000 + u32::from(now.wMonth) * 100 + u32::from(now.wDay)
}

/// The day `millis` after 1970 (UTC), as `Note::day` counts.
pub fn day_of(millis: f64) -> u32 {
    if !(0.0..=4e14).contains(&millis) {
        return 0;
    }
    // Howard Hinnant's `civil_from_days`
    let z = (millis / 86_400_000.0) as i64 + 719_468;
    let era = z / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    u32::try_from(year * 10_000 + month * 100 + day).unwrap_or(0)
}

/// "24 Dec", with the year when it is not this one. `None`: the day is not known.
fn label(day: u32, this_year: u32) -> Option<String> {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let month = MONTHS.get((day / 100 % 100).checked_sub(1)? as usize)?;
    let (year, date) = (day / 10_000, day % 100);
    Some(if year == this_year { format!("{date} {month}") } else { format!("{date} {month} {year}") })
}

/// The date as it stands on the note: its letters, their top left corner and their height.
pub fn stamp(e: &Element) -> Option<(String, Point, f64)> {
    let rect = e.rect();
    if rect.width() < LEAST || rect.height() < LEAST {
        return None;
    }
    let (day, face, chosen) = (e.note?.day, e.style.date_face, e.style.date_size);
    let room = rect.width() - 2.0 * PAD;
    let mut text = label(day, today() / 10_000)?;
    // a narrow note leaves the year out, as Excalidraw does; letters still too wide shrink
    if crate::text::measure(&text, face, chosen).x > room {
        text = label(day, day / 10_000)?;
    }
    let size = chosen * (room / crate::text::measure(&text, face, chosen).x).min(1.0);
    let wide = crate::text::measure(&text, face, size).x;
    // the baseline lies 14 above the bottom edge, a little more under larger letters
    let up = 14.0 + (size - DATE).max(0.0) * 0.25;
    let baseline = crate::text::lines(&text, face, size, None).0.first().map_or(size, |line| line.1);
    Some((text, Point::new(rect.x1 - PAD - wide, rect.y1 - up - baseline), size))
}

/// The date's letters.
pub fn date_path(e: &Element) -> Option<vello_common::kurbo::BezPath> {
    stamp(e).map(|(text, at, size)| crate::text::outline(&text, e.style.date_face, size, at, 0.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_are_told() {
        assert_eq!(day_of(0.0), 19_700_101);
        assert_eq!(day_of(1_798_070_400_000.0), 20_261_224);
        assert_eq!(label(20_261_224, 2026).as_deref(), Some("24 Dec"));
        assert_eq!(label(20_250_907, 2026).as_deref(), Some("7 Sep 2025"));
        assert_eq!(label(0, 2026), None);
    }
}
