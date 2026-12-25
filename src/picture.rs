//! Pictures: the bytes as they came in, and the smaller copies that are drawn.
//! No `egui` here.

use std::collections::{HashMap, HashSet};
use std::io::Cursor;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;

mod anim;
mod avif;
mod cut;
pub mod encode;
pub mod film;
mod jxl;
mod moving;
pub mod origin;
mod scrub;
pub mod svg;
mod webp;

use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader};

use origin::Origin;

/// The database cannot hold a much larger value, and a save that always fails loses work.
pub const MOST_BYTES: usize = 500 * 1024 * 1024;
/// Most pixels of a picture that is taken in: more would not fit in memory when decoded.
const MOST_PIXELS: u64 = 120_000_000;
/// Decodes running at once: half the processor's threads, within these. Each can hold a whole
/// decoded picture, so not all of them.
fn most_running() -> usize {
    static MOST: std::sync::LazyLock<usize> = std::sync::LazyLock::new(|| std::thread::available_parallelism().map_or(2, |n| n.get() / 2).clamp(2, 6));
    *MOST
}
/// Name of the threads that read pictures.
pub const THREAD: &str = "picture";

/// What the last panic on a picture thread said. It is caught there, so this is the only
/// place where the reason can be seen.
static CRASH: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

thread_local! {
    /// How many `caught` calls this thread is inside.
    static CATCHING: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// `catch_unwind` that tells the panic hook the app goes on.
pub fn caught<T>(run: impl FnOnce() -> T + std::panic::UnwindSafe) -> std::thread::Result<T> {
    CATCHING.set(CATCHING.get() + 1);
    let done = std::panic::catch_unwind(run);
    CATCHING.set(CATCHING.get() - 1);
    done
}

pub fn catching() -> bool {
    CATCHING.get() > 0
}

pub fn note_crash(text: String) {
    if let Ok(mut last) = CRASH.lock() {
        *last = text;
    }
}

pub fn last_crash() -> String {
    CRASH.lock().map(|last| last.clone()).unwrap_or_default()
}

/// A picture as it came in. Never altered; elements, undo steps and tabs share it.
pub struct Picture {
    /// From the bytes and the origin, so the same picture from the same file is stored once.
    pub id: u64,
    pub bytes: Vec<u8>,
    /// Pixels, the way up it is shown.
    pub width: u32,
    pub height: u32,
    /// The file it came from, if it came from one.
    pub origin: Option<Origin>,
    /// An SVG: copies can be larger than its stated size.
    vector: bool,
}

impl PartialEq for Picture {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id && self.bytes.len() == other.bytes.len()
    }
}

impl std::fmt::Debug for Picture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Picture({}, {} x {}, {} bytes)", self.id, self.width, self.height, self.bytes.len())
    }
}

/// Whether the first bytes of a file are those of a kind of picture that can be read.
pub fn known(start: &[u8]) -> bool {
    avif::is_avif(start) || jxl::is_jxl(start) || svg::is_svg(start) || matches!(image::guess_format(start), Ok(ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::WebP | ImageFormat::Gif))
}

/// A number for the bytes (FNV-1a), the same on every run, below 2^53 as other ids are.
fn number(bytes: &[u8]) -> u64 {
    let hash = bytes.iter().fold(0xcbf2_9ce4_8422_2325_u64, |h, &b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3));
    (hash >> 11).max(1)
}

fn decoder(bytes: &[u8]) -> Result<(impl ImageDecoder + '_, Orientation), String> {
    let reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format().map_err(|e| e.to_string())?;
    let mut decoder = reader.into_decoder().map_err(|e| e.to_string())?;
    // a turn that cannot be read is no turn
    let turn = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    Ok((decoder, turn))
}

/// Whether the turn swaps width and height.
fn sideways(turn: Orientation) -> bool {
    matches!(turn, Orientation::Rotate90 | Orientation::Rotate270 | Orientation::Rotate90FlipH | Orientation::Rotate270FlipH)
}

impl Picture {
    /// Take in the bytes of a picture file. Only the header is read here.
    pub fn new(bytes: Vec<u8>) -> Result<Self, String> {
        if bytes.len() > MOST_BYTES {
            return Err("the picture is over 500 MB".into());
        }
        if !known(&bytes) {
            return Err("not a PNG, JPG, WebP, GIF, AVIF, JXL or SVG picture".into());
        }
        let vector = svg::is_svg(&bytes);
        let header = || -> Result<(u32, u32, Orientation), String> {
            Ok(if vector {
                let (w, h) = svg::size(&bytes)?;
                (w, h, Orientation::NoTransforms)
            } else if avif::is_avif(&bytes) {
                avif::header(&bytes)?
            } else if jxl::is_jxl(&bytes) {
                let (w, h) = jxl::size(&bytes)?;
                (w, h, Orientation::NoTransforms)
            } else {
                let (decoder, turn) = decoder(&bytes)?;
                let (w, h) = decoder.dimensions();
                (w, h, turn)
            })
        };
        // a reader that panics on a bad file must not close the app
        let (w, h, turn) = caught(std::panic::AssertUnwindSafe(header)).map_err(|_| "the picture could not be read")??;
        let (width, height) = if sideways(turn) { (h, w) } else { (w, h) };
        if width == 0 || height == 0 || u64::from(width) * u64::from(height) > MOST_PIXELS {
            return Err(format!("the picture is {width} x {height} pixels, which cannot be shown"));
        }
        Ok(Self { id: number(&bytes), bytes, width, height, origin: None, vector })
    }

    /// The same picture, remembered as coming from this file. An empty name is no origin.
    pub fn from_file(mut self, origin: Origin) -> Self {
        if !origin.name.is_empty() {
            let mut key = self.bytes.len().to_le_bytes().to_vec();
            // still the number of the bytes, as `new` made it: not worked out a second time
            key.extend(self.id.to_le_bytes());
            key.extend(origin.modified.to_le_bytes());
            key.extend(origin.created.to_le_bytes());
            key.extend(origin.name.as_bytes());
            self.id = number(&key);
            self.origin = Some(origin);
        }
        self
    }

    /// What to call it in a message.
    pub fn label(&self) -> String {
        match &self.origin {
            Some(origin) => origin.name.clone(),
            None => format!("{} picture of {} x {}", self.kind(), self.width, self.height),
        }
    }

    /// The kind of file the bytes are.
    pub fn kind(&self) -> &'static str {
        if self.vector {
            return "SVG";
        }
        if avif::is_avif(&self.bytes) {
            return "AVIF";
        }
        if jxl::is_jxl(&self.bytes) {
            return "JXL";
        }
        match image::guess_format(&self.bytes) {
            Ok(ImageFormat::Png) => "PNG",
            Ok(ImageFormat::Jpeg) => "JPG",
            Ok(ImageFormat::WebP) => "WebP",
            Ok(ImageFormat::Gif) => "GIF",
            _ => "Unknown",
        }
    }

    /// The longest side a copy can have: an SVG is not held to its stated size.
    fn longest_copy(&self) -> u32 {
        if self.vector { svg::LARGEST } else { self.width.max(self.height) }
    }

    /// An SVG as an element to put in an exported SVG, as large as the picture, with `prefix`
    /// before its ids. `None` for any other picture: that goes in as `for_export` gives it.
    pub fn as_vectors(&self, prefix: &str) -> Option<Result<String, String>> {
        self.vector.then(|| svg::nested(&self.bytes, self.width, self.height, prefix))
    }

    /// The bytes of a picture of pixels to put in an exported file, and their image type: PNG
    /// and JPEG that need no turning go without their metadata, a JXL made from such a JPEG as
    /// that JPEG again. Everything else becomes PNG.
    pub fn for_export(&self) -> Result<(&'static str, std::borrow::Cow<'_, [u8]>), String> {
        caught(std::panic::AssertUnwindSafe(|| self.exported())).unwrap_or_else(|_| Err("the picture could not be read".into()))
    }

    fn exported(&self) -> Result<(&'static str, std::borrow::Cow<'_, [u8]>), String> {
        let upright = || matches!(decoder(&self.bytes), Ok((_, Orientation::NoTransforms)));
        let kind = self.kind();
        if matches!(kind, "PNG" | "JPG") && upright() {
            if let Some(bytes) = scrub::bare(&self.bytes) {
                return Ok((if kind == "PNG" { "png" } else { "jpeg" }, bytes));
            }
        }
        if kind == "JXL" {
            if let Some(jpeg) = jxl::rebuilt_jpeg(&self.bytes) {
                let fits = decoder(&jpeg).is_ok_and(|(d, turn)| turn == Orientation::NoTransforms && d.dimensions() == (self.width, self.height));
                if let Some(bytes) = fits.then(|| scrub::bare(&jpeg)).flatten() {
                    return Ok(("jpeg", bytes.into_owned().into()));
                }
            }
        }
        let (w, h, pixels) = self.pixels(u32::MAX)?;
        let image = image::RgbaImage::from_raw(w, h, pixels).ok_or("a picture could not be read")?;
        let mut png = Cursor::new(Vec::new());
        image.write_to(&mut png, ImageFormat::Png).map_err(|e| e.to_string())?;
        Ok(("png", png.into_inner().into()))
    }

    /// What the canvas draws: every frame of an animation, else the pixels.
    fn copy(&self, side: u32, most: usize) -> Result<Pixels, String> {
        if let Some(film) = film::read(&self.bytes, side, most) {
            return Ok(Pixels { width: film.width, height: film.height, rgba: Vec::new(), film: Some(film) });
        }
        let (width, height, rgba) = self.pixels(side)?;
        Ok(Pixels { width, height, rgba, film: None })
    }

    /// The first frame of an animation, to draw until all frames are read. `None` for a still
    /// picture, which is as quick to read whole.
    fn preview(&self, side: u32) -> Option<Pixels> {
        if !matches!(self.kind(), "GIF" | "JXL" | "WebP") || !self.moves() {
            return None;
        }
        let (width, height, rgba) = self.pixels(side).ok()?;
        Some(Pixels { width, height, rgba, film: None })
    }

    /// The pixels as drawn: turned as the file says, neither side over `side`, four bytes
    /// each. A GIF gives its first frame. An SVG is drawn with its longest side at `side`.
    pub fn pixels(&self, side: u32) -> Result<(u32, u32, Vec<u8>), String> {
        if self.vector {
            return svg::pixels(&self.bytes, self.width, self.height, side);
        }
        let (mut image, turn, profile) = if avif::is_avif(&self.bytes) {
            let (_, _, turn) = avif::header(&self.bytes)?;
            (avif::decode(&self.bytes)?, turn, avif::profile(&self.bytes))
        } else if jxl::is_jxl(&self.bytes) {
            // the decoder gives sRGB already
            (jxl::decode(&self.bytes)?, Orientation::NoTransforms, None)
        } else {
            let (mut decoder, turn) = decoder(&self.bytes)?;
            // a profile that cannot be read is no profile
            let profile = decoder.icc_profile().ok().flatten();
            (DynamicImage::from_decoder(decoder).map_err(|e| e.to_string())?, turn, profile)
        };
        image.apply_orientation(turn);
        if image.width() > side || image.height() > side {
            image = image.thumbnail(side, side);
        }
        // the screen and the exports are sRGB; a profile that does not fit is left aside
        if let Some(srgb) = profile.and_then(|icc| encode::to_srgb(&image, &icc)) {
            image = srgb;
        }
        let image = image.into_rgba8();
        Ok((image.width(), image.height(), image.into_raw()))
    }
}

/// A file size in words, in steps of 1024 as Explorer counts.
pub fn size_text(bytes: usize) -> String {
    let kb = bytes as f64 / 1024.0;
    if bytes < 1024 {
        format!("{bytes} bytes")
    } else if kb < 1024.0 {
        format!("{kb:.0} KB")
    } else {
        format!("{:.1} MB", kb / 1024.0)
    }
}

/// The sizes copies are made in, by their longest side; each step doubles.
const SMALLEST: u32 = 256;
const LARGEST: u32 = 4096;
/// Pixels the copies on screen may have together: half the renderer's 8192 x 8192 atlas, as one
/// that does not fit is silently not drawn.
const ATLAS_ROOM: u64 = 8192 * 8192 / 2;
/// Bytes of decoded copies kept before those off screen are dropped.
pub const MOST_HELD: usize = 512 * 1024 * 1024;

/// The step for a picture that is `screen` pixels long, when the copy asked for before had
/// the side `held`. One step up is kept until the picture is clearly smaller, so zooming to
/// and fro over a boundary does not decode again and again.
fn step_for(screen: f64, held: u32) -> u32 {
    let mut step = SMALLEST;
    while step < LARGEST && f64::from(step) < screen {
        step *= 2;
    }
    if held == step * 2 && screen > f64::from(step) * 0.75 { held } else { step }
}

/// Pixels of a copy of `picture` with neither side over `side`.
fn area(picture: &Picture, side: u32) -> u64 {
    let long = u64::from(picture.width.max(picture.height));
    let side = u64::from(side.min(picture.longest_copy()));
    let short = (u64::from(picture.width.min(picture.height)) * side).div_ceil(long);
    side * short
}

/// A decoded copy.
pub struct Pixels {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    /// An animation: its frames, and `rgba` is empty.
    pub film: Option<film::Film>,
}

struct Held<T> {
    /// The side asked for last.
    side: u32,
    copy: Option<T>,
    busy: bool,
    /// Bytes of `copy`.
    bytes: usize,
    /// `copy` is an animation.
    film: bool,
    /// The frame the copy was last asked for.
    used: u64,
}

/// Picture id, side, pixels, and whether the decode is over: an animation sends its first frame
/// ahead of the rest.
type Done = (u64, u32, Option<Pixels>, bool);

/// Decoded copies, made on other threads. `T` is what the renderer keeps for one.
pub struct Copies<T> {
    held: HashMap<u64, Held<T>>,
    sent: Sender<Done>,
    done: Receiver<Done>,
    running: usize,
    /// Goes up with every frame that `sides` plans.
    frame: u64,
    /// Pictures already read ahead: once each, so one dropped for room is not read again
    /// until it is wanted.
    early: HashSet<u64>,
    /// Called from a decoding thread when there is something to pick up.
    wake: Arc<dyn Fn() + Send + Sync>,
}

impl<T> Default for Copies<T> {
    fn default() -> Self {
        let (sent, done) = mpsc::channel();
        Self { held: HashMap::new(), sent, done, running: 0, frame: 0, early: HashSet::new(), wake: Arc::new(|| {}) }
    }
}

impl<T: Clone> Copies<T> {
    pub fn wake_with(&mut self, wake: impl Fn() + Send + Sync + 'static) {
        self.wake = Arc::new(wake);
    }

    /// The longest side to ask of each picture on screen, by its id. `shown` has one entry
    /// for each place a picture is drawn, with its longest side there in pixels. All are
    /// capped lower when together they would not fit in the atlas.
    pub fn sides(&mut self, shown: &[(Arc<Picture>, f64)]) -> HashMap<u64, u32> {
        self.frame += 1;
        let mut longest: HashMap<u64, (&Picture, f64)> = HashMap::new();
        for (picture, screen) in shown {
            let entry = longest.entry(picture.id).or_insert((picture.as_ref(), 0.0));
            entry.1 = entry.1.max(*screen);
        }
        let wanted: Vec<(&Picture, u32)> = longest
            .into_values()
            .map(|(picture, screen)| {
                let held = self.held.get(&picture.id).map_or(0, |h| h.side);
                (picture, step_for(screen, held))
            })
            .collect();
        let mut cap = LARGEST;
        while cap > 32 && wanted.iter().map(|&(p, step)| area(p, step.min(cap))).sum::<u64>() > ATLAS_ROOM {
            cap /= 2;
        }
        // never above the original; an SVG has none
        wanted.into_iter().map(|(p, step)| (p.id, step.min(cap).min(p.longest_copy()))).collect()
    }

    /// While the copies take more than `most` bytes, drop those not `shown`, the longest
    /// unused first. They are decoded again when they come into view.
    pub fn trim(&mut self, shown: &HashMap<u64, u32>, most: usize) {
        let mut total: usize = self.held.values().map(|h| h.bytes).sum();
        if total <= most {
            return;
        }
        let mut idle: Vec<(u64, u64, usize)> = self.held.iter().filter(|(id, h)| !h.busy && h.bytes > 0 && !shown.contains_key(*id)).map(|(&id, h)| (h.used, id, h.bytes)).collect();
        idle.sort_unstable();
        for (_, id, bytes) in idle {
            if total <= most {
                break;
            }
            self.held.remove(&id);
            total -= bytes;
        }
    }

    /// The copy of `picture`, if there is one yet. Starts a decode if there is none of this
    /// size; a copy of another size serves until then.
    pub fn get(&mut self, picture: &Arc<Picture>, side: u32) -> Option<T> {
        // what the other animations on screen (this frame or the one before) leave over
        let most = if self.held.get(&picture.id).is_some_and(|h| h.side == side || h.busy) {
            // nothing is decoded now
            0
        } else {
            let others: usize = self.held.iter().filter(|(id, h)| **id != picture.id && h.film && h.used + 1 >= self.frame).map(|(_, h)| h.bytes).sum();
            film::ALL_BYTES.saturating_sub(others).clamp(film::LEAST_BYTES, film::MOST_BYTES)
        };
        let held = self.held.entry(picture.id).or_insert(Held { side: 0, copy: None, busy: false, bytes: 0, film: false, used: 0 });
        held.used = self.frame;
        if held.side != side && !held.busy && self.running < most_running() {
            (held.side, held.busy) = (side, true);
            self.running += 1;
            let (picture, sent, wake) = (picture.clone(), self.sent.clone(), self.wake.clone());
            let work = move || {
                // something to see while the other frames are read
                if let Ok(Some(first)) = caught(|| picture.preview(side)) {
                    let _ = sent.send((picture.id, side, Some(first), false));
                    wake();
                }
                // a decoder that panics on a bad file must still answer
                let pixels = caught(|| picture.copy(side, most)).ok().and_then(Result::ok);
                // nobody is listening if the app has closed
                let _ = sent.send((picture.id, side, pixels, true));
                wake();
            };
            // no thread to be had: try again at the next frame
            if std::thread::Builder::new().name(THREAD.into()).spawn(work).is_err() {
                (held.side, held.busy) = (0, false);
                self.running -= 1;
            }
        }
        held.copy.clone()
    }

    /// Read, small, pictures that are not on screen, so that something is there at once when
    /// they come into view. One decode is left free for what is on screen.
    pub fn ahead<'a>(&mut self, all: impl Iterator<Item = &'a Arc<Picture>>) {
        for picture in all {
            if self.running + 1 >= most_running() {
                break;
            }
            if !self.held.contains_key(&picture.id) && self.early.insert(picture.id) {
                self.get(picture, SMALLEST.min(picture.longest_copy()));
            }
        }
    }

    /// Pick up finished decodes. True if there were any, so the canvas is drawn again.
    pub fn poll(&mut self, keep: impl Fn(Pixels) -> T) -> bool {
        let mut any = false;
        while let Ok((id, side, pixels, over)) = self.done.try_recv() {
            any = true;
            if over {
                self.running -= 1;
            }
            if let Some(held) = self.held.get_mut(&id) {
                if over {
                    held.busy = false;
                }
                // after a failure the copy before, or the grey box, stays: `side` is kept, so it
                // is not tried again. A first frame never replaces a copy that already plays.
                if held.side == side && (over || held.copy.is_none()) {
                    if let Some(pixels) = pixels {
                        held.bytes = pixels.rgba.len() + pixels.film.as_ref().map_or(0, film::Film::bytes);
                        held.film = pixels.film.is_some();
                        held.copy = Some(keep(pixels));
                    }
                }
            }
        }
        any
    }
}
