//! Converting pictures to JPEG XL: the chosen ones, from the right-click menu or the picture
//! card, and new ones of a drawing with a JXL mode, after they have landed.
//! A picture that is kept says why, with how much larger the JXL would have been.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;

use eframe::egui;

use super::reencode::swapped;
use crate::app::App;
use crate::doc::Element;
use crate::mode::Mode;
use crate::picture::encode::{self, Jxl};
use crate::picture::{self, size_text, Picture};

#[derive(Default)]
pub(crate) struct ToJxl {
    running: Option<Running>,
    /// New pictures still to convert, one lot at a time.
    waiting: VecDeque<Lot>,
    /// The lot being converted.
    behind: Option<Running>,
    /// Converted, for drawings that are not shown.
    ready: Vec<(u64, Jxl, Vec<Outcome>)>,
    /// What was said of a picture that was kept, by its id: for `Lossy`, then `Lossless`.
    kept: HashMap<u64, [Option<String>; 2]>,
    /// Pictures a conversion was asked for by hand: what comes from behind for them is dropped.
    taken: HashSet<u64>,
    /// What was put in place from behind, by the id of the original, for a copy made before.
    swaps: HashMap<u64, (Jxl, Arc<Picture>)>,
}

impl ToJxl {
    /// A conversion under way is not taken in.
    pub(super) fn stop(&mut self) {
        self.running = None;
        self.waiting.clear();
        self.behind = None;
        self.ready.clear();
        self.taken.clear();
        self.swaps.clear();
    }

    /// Keep what is said of the pictures left as they are; gives back the converted ones.
    fn note_kept(&mut self, mode: Jxl, outcomes: &[Outcome]) -> HashMap<u64, Arc<Picture>> {
        let slot = usize::from(mode == Jxl::Lossless);
        let mut new = HashMap::new();
        for o in outcomes {
            match &o.result {
                Ok(picture) => {
                    new.insert(o.old, picture.clone());
                }
                Err((why, would)) => self.kept.entry(o.old).or_default()[slot] = Some(kept_line(mode, o.now, why, *would)),
            }
        }
        new
    }

    /// Convert these new pictures of `drawing` when their turn comes.
    pub(crate) fn later(&mut self, drawing: u64, mode: Jxl, pictures: Vec<Arc<Picture>>) {
        for picture in &pictures {
            self.taken.remove(&picture.id);
        }
        if mode != Jxl::Original && !pictures.is_empty() {
            self.waiting.push_back(Lot { drawing, mode, pictures });
        }
    }

    /// A conversion by hand takes over from the one behind. Gives back what that one still
    /// had to do with these pictures.
    fn take_over(&mut self, pictures: &[Arc<Picture>]) -> Vec<Lot> {
        let ids: HashSet<u64> = pictures.iter().map(|p| p.id).collect();
        let mut owed = Vec::new();
        for lot in &mut self.waiting {
            let (theirs, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut lot.pictures).into_iter().partition(|p| ids.contains(&p.id));
            lot.pictures = rest;
            owed.push(Lot { drawing: lot.drawing, mode: lot.mode, pictures: theirs });
        }
        self.waiting.retain(|lot| !lot.pictures.is_empty());
        if let Some(behind) = &self.behind {
            let theirs = behind.asked.iter().filter(|p| ids.contains(&p.id)).cloned().collect();
            owed.push(Lot { drawing: behind.drawing, mode: behind.mode, pictures: theirs });
        }
        for (drawing, mode, outcomes) in &self.ready {
            let theirs = pictures.iter().filter(|p| outcomes.iter().any(|o| o.old == p.id)).cloned().collect();
            owed.push(Lot { drawing: *drawing, mode: *mode, pictures: theirs });
        }
        owed.retain(|lot| !lot.pictures.is_empty());
        self.taken.extend(ids);
        owed
    }

    /// The conversion by hand did not replace these: the drawing's own mode gets them again.
    /// Not where it would only try the same once more.
    fn give_back(&mut self, owed: Vec<Lot>, tried: Jxl, replaced: &HashMap<u64, Arc<Picture>>, dropped: bool) {
        for Lot { drawing, mode, pictures } in owed {
            if dropped || mode != tried {
                let back = pictures.into_iter().filter(|p| !replaced.contains_key(&p.id)).collect();
                self.later(drawing, mode, back);
            }
        }
    }

    /// Put in shapes about to be pasted what has since replaced their pictures.
    pub(crate) fn current(&self, mode: Jxl, shapes: &mut [Element]) {
        for shape in shapes {
            if let Some((made, new)) = shape.picture.as_ref().and_then(|p| self.swaps.get(&p.id)) {
                if *made == mode {
                    shape.picture = Some(new.clone());
                }
            }
        }
    }

    /// The lines the picture card shows under its buttons.
    pub(crate) fn kept(&self, picture: u64) -> impl Iterator<Item = &str> {
        self.kept.get(&picture).into_iter().flatten().filter_map(|line| line.as_deref())
    }
}

struct Lot {
    drawing: u64,
    mode: Jxl,
    pictures: Vec<Arc<Picture>>,
}

struct Running {
    drawing: u64,
    mode: Jxl,
    from: Receiver<Vec<Outcome>>,
    /// Behind: the pictures being converted.
    asked: Vec<Arc<Picture>>,
    /// By hand: what was taken over from behind.
    owed: Vec<Lot>,
    /// Waits here while the mouse or the keyboard is in the middle of a change.
    done: Option<Vec<Outcome>>,
}

struct Outcome {
    old: u64,
    now: usize,
    /// The new picture, or why the old one is kept and, if that is the size, the smallest size tried.
    result: Result<Arc<Picture>, (&'static str, usize)>,
}

/// "1.2 MB, 340 KB (39 %) larger than the 865 KB now".
fn larger(now: usize, would: usize) -> String {
    let more = would.saturating_sub(now);
    if more == 0 {
        return format!("{}, no smaller than now", size_text(would));
    }
    let percent = 100.0 * more as f64 / now.max(1) as f64;
    format!("{}, {} ({percent:.1} %) larger than the {} now", size_text(would), size_text(more), size_text(now))
}

fn kept_line(mode: Jxl, now: usize, why: &str, would: usize) -> String {
    // a moving GIF may have been tried as WebP too, so the mode is named, not the file kind
    let what = if mode == Jxl::Lossless { "Lossless" } else { "Visually lossless" };
    if would > 0 {
        format!("{what}: would be {}", larger(now, would))
    } else {
        format!("{what}: {why}")
    }
}

/// What the message at the bottom says.
fn summary(mode: Jxl, outcomes: &[Outcome]) -> String {
    if let [one] = outcomes {
        return match &one.result {
            Ok(new) => format!("Converted to {}: {} \u{2192} {}", new.kind(), size_text(one.now), size_text(new.bytes.len())),
            Err((why, would)) => format!("Not converted. {}", kept_line(mode, one.now, why, *would)),
        };
    }
    let (mut done, mut before, mut after) = (0, 0, 0);
    let (mut big, mut now, mut would_be) = (0, 0, 0);
    let mut other = Vec::new();
    for o in outcomes {
        match &o.result {
            Ok(new) => {
                done += 1;
                before += o.now;
                after += new.bytes.len();
            }
            Err((_, would)) if *would > 0 => {
                big += 1;
                now += o.now;
                would_be += *would;
            }
            Err((why, _)) => {
                if !other.contains(why) {
                    other.push(*why);
                }
            }
        }
    }
    let mut text = format!("{done} of {} converted", outcomes.len());
    if done > 0 {
        text += &format!(": {} \u{2192} {}", size_text(before), size_text(after));
    }
    if big > 0 {
        text += &format!("; {big} kept, would be {}", larger(now, would_be));
    }
    if !other.is_empty() {
        text += &format!("; kept: {}", other.join(", "));
    }
    text
}

/// Convert on a thread of its own.
fn start(ctx: &egui::Context, mode: Jxl, pictures: Vec<Arc<Picture>>) -> Result<Receiver<Vec<Outcome>>, std::io::Error> {
    let (sent, from) = mpsc::channel();
    let ctx = ctx.clone();
    let work = move || {
        let outcomes: Vec<Outcome> = pictures
            .iter()
            .map(|old| {
                let mut would = 0;
                let result = match encode::smaller(old, mode, &mut would) {
                    Ok((new, _)) => Ok(Arc::new(new)),
                    Err(why) => Err((why, would)),
                };
                Outcome { old: old.id, now: old.bytes.len(), result }
            })
            .collect();
        // the app may be closing
        let _ = sent.send(outcomes);
        ctx.request_repaint();
    };
    std::thread::Builder::new().name(picture::THREAD.into()).spawn(work).map(|_| from)
}

impl App {
    /// Convert every selected picture. It runs beside the window; `converted` takes it in.
    pub(crate) fn convert_to_jxl(&mut self, ctx: &egui::Context, mode: Jxl) {
        if self.chrome.to_jxl.running.is_some() {
            self.files.note = "Still converting the pictures before".into();
            return;
        }
        let mut seen = HashSet::new();
        let pictures: Vec<Arc<Picture>> = self.selection.elements(&self.drawing).filter_map(|e| e.picture.clone()).filter(|p| seen.insert(p.id)).collect();
        if pictures.is_empty() {
            return;
        }
        let chosen = pictures.clone();
        match start(ctx, mode, pictures) {
            Ok(from) => {
                let owed = self.chrome.to_jxl.take_over(&chosen);
                self.files.note = "Converting to JXL\u{2026}".into();
                self.chrome.to_jxl.running = Some(Running { drawing: self.book.current, mode, from, asked: Vec::new(), owed, done: None });
            }
            Err(e) => self.files.note = format!("Cannot convert: {e}"),
        }
    }

    /// Once a frame: put a finished conversion into the drawing, as one undo step.
    pub(crate) fn converted(&mut self) {
        let Some(mut running) = self.chrome.to_jxl.running.take() else { return };
        if running.done.is_none() {
            match running.from.try_recv() {
                Ok(outcomes) => running.done = Some(outcomes),
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.files.note = "Not converted: the encoder stopped".into();
                    self.chrome.to_jxl.give_back(running.owed, running.mode, &HashMap::new(), true);
                    return;
                }
            }
        }
        // a cut or the re-encode window under way looks for the picture it started from
        let held = self.chrome.cropping.is_some() || self.chrome.reencode.is_some();
        if running.done.is_none() || held || self.busy() || self.typing.is_some() || self.mode == Mode::View {
            self.chrome.to_jxl.running = Some(running);
            return;
        }
        let Some(outcomes) = running.done else { return };
        if running.drawing != self.book.current {
            self.files.note = "Not converted: another drawing was opened meanwhile".into();
            self.chrome.to_jxl.give_back(running.owed, running.mode, &HashMap::new(), true);
            return;
        }
        let new = self.chrome.to_jxl.note_kept(running.mode, &outcomes);
        self.chrome.to_jxl.give_back(running.owed, running.mode, &new, false);
        if !new.is_empty() {
            self.edit(|_, drawing| {
                drawing.elements = Arc::new(swapped(&drawing.elements, &new));
                true
            });
        }
        self.files.note = summary(running.mode, &outcomes);
    }

    /// Once a frame: convert new pictures and put them in place of the originals. This is no
    /// undo step: undo and redo show the converted picture too.
    pub(crate) fn convert_behind(&mut self, ctx: &egui::Context) {
        if let Some(running) = self.chrome.to_jxl.behind.take() {
            match running.from.try_recv() {
                Ok(outcomes) => self.chrome.to_jxl.ready.push((running.drawing, running.mode, outcomes)),
                Err(mpsc::TryRecvError::Empty) => self.chrome.to_jxl.behind = Some(running),
                Err(mpsc::TryRecvError::Disconnected) => self.files.note = "Not converted: the encoder stopped".into(),
            }
        }
        if self.chrome.to_jxl.behind.is_none() {
            if let Some(Lot { drawing, mode, pictures }) = self.chrome.to_jxl.waiting.pop_front() {
                let asked = pictures.clone();
                match start(ctx, mode, pictures) {
                    Ok(from) => self.chrome.to_jxl.behind = Some(Running { drawing, mode, from, asked, owed: Vec::new(), done: None }),
                    Err(e) => self.files.note = format!("Cannot convert: {e}"),
                }
            }
        }
        let book = &self.book;
        self.chrome.to_jxl.ready.retain(|(drawing, ..)| book.sheet(*drawing).is_some());
        // a cut or the re-encode window under way looks for the picture it started from
        if self.busy() || self.typing.is_some() || self.mode == Mode::View || self.chrome.cropping.is_some() || self.chrome.reencode.is_some() {
            return;
        }
        let current = self.book.current;
        let Some(at) = self.chrome.to_jxl.ready.iter().position(|(drawing, ..)| *drawing == current) else { return };
        let (_, mode, mut outcomes) = self.chrome.to_jxl.ready.remove(at);
        outcomes.retain(|o| !self.chrome.to_jxl.taken.contains(&o.old));
        let new = self.chrome.to_jxl.note_kept(mode, &outcomes);
        if new.is_empty() {
            return;
        }
        // only what is on screen now is reported: the rest may have been removed since
        let present: HashSet<u64> = self.drawing.elements.iter().filter_map(|e| e.picture.as_ref().map(|p| p.id)).collect();
        let saved: usize = outcomes.iter().filter(|o| present.contains(&o.old)).filter_map(|o| o.result.as_ref().ok().map(|p| o.now.saturating_sub(p.bytes.len()))).sum();
        let shown = outcomes.iter().any(|o| present.contains(&o.old) && o.result.is_ok());
        self.chrome.to_jxl.swaps.extend(new.iter().map(|(&old, picture)| (old, (mode, picture.clone()))));
        self.history.rewrite(|elements| swapped(elements, &new));
        self.drawing.elements = Arc::new(swapped(&self.drawing.elements, &new));
        self.revision += 1;
        if shown {
            // after what is still shown, which may say that a file was not added
            let said = format!("Re-encoding saved {}", size_text(saved));
            self.files.note = if self.files.note.is_empty() { said } else { format!("{}; {said}", self.files.note) };
        }
        ctx.request_repaint();
    }
}
