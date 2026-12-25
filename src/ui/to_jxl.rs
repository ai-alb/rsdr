//! Converting the chosen pictures to JPEG XL, from the right-click menu or the picture card.
//! A picture that is kept says why, with how much larger the JXL would have been.

use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;

use eframe::egui;

use super::reencode::swapped;
use crate::app::App;
use crate::mode::Mode;
use crate::picture::encode::{self, Jxl};
use crate::picture::{self, size_text, Picture};

#[derive(Default)]
pub(crate) struct ToJxl {
    running: Option<Running>,
    /// What was said of a picture that was kept, by its id: for `Lossy`, then `Lossless`.
    kept: HashMap<u64, [Option<String>; 2]>,
}

impl ToJxl {
    /// A conversion under way is not taken in.
    pub(super) fn stop(&mut self) {
        self.running = None;
    }

    /// The lines the picture card shows under its buttons.
    pub(crate) fn kept(&self, picture: u64) -> impl Iterator<Item = &str> {
        self.kept.get(&picture).into_iter().flatten().filter_map(|line| line.as_deref())
    }
}

struct Running {
    drawing: u64,
    mode: Jxl,
    from: Receiver<Vec<Outcome>>,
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
        match std::thread::Builder::new().name(picture::THREAD.into()).spawn(work) {
            Ok(_) => {
                self.files.note = "Converting to JXL\u{2026}".into();
                self.chrome.to_jxl.running = Some(Running { drawing: self.book.current, mode, from, done: None });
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
                    return;
                }
            }
        }
        if running.done.is_none() || self.busy() || self.typing.is_some() || self.mode == Mode::View {
            self.chrome.to_jxl.running = Some(running);
            return;
        }
        let Some(outcomes) = running.done else { return };
        if running.drawing != self.book.current {
            self.files.note = "Not converted: another drawing was opened meanwhile".into();
            return;
        }
        let slot = usize::from(running.mode == Jxl::Lossless);
        let mut new = HashMap::new();
        for o in &outcomes {
            match &o.result {
                Ok(picture) => {
                    new.insert(o.old, picture.clone());
                }
                Err((why, would)) => {
                    self.chrome.to_jxl.kept.entry(o.old).or_default()[slot] = Some(kept_line(running.mode, o.now, why, *would));
                }
            }
        }
        if !new.is_empty() {
            self.edit(|_, drawing| {
                drawing.elements = Arc::new(swapped(&drawing.elements, &new));
                true
            });
        }
        self.files.note = summary(running.mode, &outcomes);
    }
}
