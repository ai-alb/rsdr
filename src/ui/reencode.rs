//! The window that re-encodes the pictures already in a drawing, and shows what that saves
//! before anything is changed.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;

use eframe::egui::{self, pos2, vec2, Rect, Sense};

use super::glyphs::Glyph;
use super::sheet;
use super::widgets::{self, colors};
use crate::app::App;
use crate::doc::Element;
use crate::picture::encode::{self, Jxl};
use crate::picture::{self, Picture};

const WIDTH: f32 = 320.0;

/// What the window holds while it is open.
pub(crate) struct Reencode {
    drawing: u64,
    job: Option<Job>,
}

/// One run over the pictures. Dropping it stops the run after the picture in hand.
struct Job {
    mode: Jxl,
    total: usize,
    done: Arc<AtomicUsize>,
    stop: Arc<AtomicBool>,
    from: Receiver<Outcome>,
    outcome: Option<Outcome>,
}

impl Drop for Job {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

struct Outcome {
    /// The smaller pictures, by the id of the one each replaces.
    new: HashMap<u64, Arc<Picture>>,
    /// How many pictures are kept as they are, by the reason.
    kept: BTreeMap<&'static str, usize>,
    /// Those kept for not being smaller: their bytes now, and as JXL.
    bigger: (usize, usize),
    /// Which picture crashed the encoder last and what was said; empty if none did.
    crash: String,
    /// Bytes of all the pictures, and of them as they would be.
    before: usize,
    after: usize,
}

enum Apply {
    Here,
    Copy,
}

/// The pictures of the drawing, each once.
fn pictures_of(elements: &[Arc<Element>]) -> Vec<Arc<Picture>> {
    let mut seen = HashSet::new();
    elements.iter().filter_map(|e| e.picture.clone()).filter(|p| seen.insert(p.id)).collect()
}

/// The elements with the new pictures in the place of the old ones.
pub(super) fn swapped(elements: &[Arc<Element>], new: &HashMap<u64, Arc<Picture>>) -> Vec<Arc<Element>> {
    elements
        .iter()
        .map(|e| match e.picture.as_ref().and_then(|p| new.get(&p.id)) {
            Some(picture) => {
                let mut changed = Element::clone(e);
                changed.picture = Some(picture.clone());
                Arc::new(changed)
            }
            None => e.clone(),
        })
        .collect()
}

fn start(ctx: &egui::Context, mode: Jxl, pictures: Vec<Arc<Picture>>) -> Result<Job, String> {
    let (sent, from) = mpsc::channel();
    let done = Arc::new(AtomicUsize::new(0));
    let stop = Arc::new(AtomicBool::new(false));
    let total = pictures.len();
    let (count, stopped, ctx) = (done.clone(), stop.clone(), ctx.clone());
    let work = move || {
        let mut outcome = Outcome { new: HashMap::new(), kept: BTreeMap::new(), bigger: (0, 0), crash: String::new(), before: 0, after: 0 };
        for old in pictures {
            if stopped.load(Ordering::Relaxed) {
                return;
            }
            outcome.before += old.bytes.len();
            let mut would = 0;
            match encode::smaller(&old, mode, &mut would) {
                Ok((new, saved)) => {
                    outcome.after += old.bytes.len() - saved;
                    outcome.new.insert(old.id, Arc::new(new));
                }
                Err(why) => {
                    if would > 0 {
                        outcome.bigger.0 += old.bytes.len();
                        outcome.bigger.1 += would;
                    }
                    if why == encode::CRASHED {
                        outcome.crash = format!("{} {} x {}: {}", old.kind(), old.width, old.height, picture::last_crash());
                    }
                    outcome.after += old.bytes.len();
                    *outcome.kept.entry(why).or_default() += 1;
                }
            }
            count.fetch_add(1, Ordering::Relaxed);
            ctx.request_repaint();
        }
        // nobody is listening if the window has closed
        let _ = sent.send(outcome);
        ctx.request_repaint();
    };
    std::thread::Builder::new().name(picture::THREAD.into()).spawn(work).map_err(|e| e.to_string())?;
    Ok(Job { mode, total, done, stop, from, outcome: None })
}

impl App {
    pub(crate) fn open_reencode(&mut self) {
        self.finish_typing();
        self.finish_gesture();
        self.chrome.menu = false;
        self.chrome.reencode = Some(Reencode { drawing: self.book.current, job: None });
    }

    /// Once a frame, over everything else.
    pub(crate) fn reencode_window(&mut self, ctx: &egui::Context) {
        let Some(mut window) = self.chrome.reencode.take() else { return };
        if window.drawing != self.book.current {
            return;
        }
        if let Some(job) = &mut window.job {
            if job.outcome.is_none() {
                job.outcome = job.from.try_recv().ok();
            }
        }
        let dark = self.dark;
        let pictures = pictures_of(&self.drawing.elements);
        let mut close = false;
        let mut wanted = None;
        let mut apply = None;
        let frame = sheet::frame(dark, egui::Margin::symmetric(24, 20));
        let modal = egui::Modal::new(egui::Id::unique("reencode")).frame(frame).show(ctx, |ui| {
            let p = colors(dark);
            ui.set_width(WIDTH);
            let (top, _) = ui.allocate_exact_size(vec2(WIDTH, 32.0), Sense::hover());
            ui.painter().text(top.left_center(), egui::Align2::LEFT_CENTER, "Re-encode pictures", egui::FontId::proportional(20.0), p.accent);
            let cross = Rect::from_min_size(pos2(top.right() - 32.0, top.top()), vec2(32.0, 32.0));
            ui.painter().rect_filled(cross, 8.0, p.button);
            close |= widgets::cross_at(ui, cross, "Close (Esc)").clicked();
            let size: usize = pictures.iter().map(|p| p.bytes.len()).sum();
            let many = if pictures.len() == 1 { "picture" } else { "pictures" };
            ui.label(format!("{} {many}, {}", pictures.len(), picture::size_text(size)));
            ui.add_space(8.0);
            let chosen = window.job.as_ref().map(|j| j.mode);
            ui.horizontal(|ui| {
                for (mode, name, tip) in [
                    (Jxl::Lossy, "JXL", "Visually lossless; a JPEG is repacked without any loss"),
                    (Jxl::Lossless, "Lossless", "Every pixel kept"),
                ] {
                    if widgets::chip(ui, name, 13.0, vec2((WIDTH - 8.0) / 2.0, widgets::BUTTON), chosen == Some(mode), true, tip).clicked() && chosen != Some(mode) {
                        wanted = Some(mode);
                    }
                }
            });
            ui.add_space(8.0);
            let outcome = window.job.as_ref().and_then(|j| j.outcome.as_ref());
            match (&window.job, outcome) {
                (None, _) => ui.label("Choose one to see what it saves. Nothing changes until you apply it."),
                (Some(job), None) => ui.label(format!("Encoding {} of {}\u{2026}", (job.done.load(Ordering::Relaxed) + 1).min(job.total), job.total)),
                (Some(_), Some(o)) if o.new.is_empty() => ui.label("No picture can be made smaller."),
                (Some(job), Some(o)) => ui.label(format!(
                    "{} of {} smaller: {} \u{2192} {}",
                    o.new.len(),
                    job.total,
                    picture::size_text(o.before),
                    picture::size_text(o.after)
                )),
            };
            if let Some(o) = outcome {
                for (why, count) in &o.kept {
                    let sizes = if *why == encode::NOT_SMALLER {
                        format!(" ({} now, {} re-encoded)", picture::size_text(o.bigger.0), picture::size_text(o.bigger.1))
                    } else {
                        String::new()
                    };
                    ui.label(format!("{count} kept: {why}{sizes}"));
                }
            }
            if let Some(o) = outcome.filter(|o| !o.crash.is_empty()) {
                ui.label(&o.crash);
            }
            ui.add_space(12.0);
            ui.add_enabled_ui(outcome.is_some_and(|o| !o.new.is_empty()), |ui| {
                if sheet::big(ui, Glyph::Picture, "Apply to this drawing", true, "Replace the pictures here; Undo brings them back").clicked() {
                    apply = Some(Apply::Here);
                }
                if sheet::big(ui, Glyph::Open, "Copy to a new drawing", false, "Leave this drawing as it is").clicked() {
                    apply = Some(Apply::Copy);
                }
            });
        });
        close |= modal.should_close();
        if let Some(mode) = wanted {
            match start(ctx, mode, pictures) {
                Ok(job) => window.job = Some(job),
                Err(e) => self.files.note = format!("Cannot re-encode: {e}"),
            }
        }
        if let Some(apply) = apply {
            if let Some(job) = &window.job {
                if let Some(outcome) = &job.outcome {
                    match apply {
                        Apply::Here => self.apply_here(&outcome.new),
                        Apply::Copy => self.apply_to_copy(&outcome.new, job.mode),
                    }
                }
            }
            ctx.request_repaint();
        } else if !close {
            self.chrome.reencode = Some(window);
        }
    }

    /// One undo step.
    fn apply_here(&mut self, new: &HashMap<u64, Arc<Picture>>) {
        self.edit(|_, drawing| {
            drawing.elements = Arc::new(swapped(&drawing.elements, new));
            true
        });
        self.files.note = "Pictures re-encoded".into();
    }

    fn apply_to_copy(&mut self, new: &HashMap<u64, Arc<Picture>>, mode: Jxl) {
        let old = self.book.sheet(self.book.current).map_or_else(String::new, |s| s.name.to_string());
        let name: String = format!("{old} (JXL)").chars().take(60).collect();
        let elements = Arc::new(swapped(&self.drawing.elements, new));
        let (zoom, x, y) = (self.view.zoom, self.view.offset.x, self.view.offset.y);
        self.change_book(|book| {
            book.add();
            if let Some(sheet) = book.current_mut() {
                sheet.name = name.into();
                sheet.elements = elements;
                sheet.jxl = mode;
                (sheet.zoom, sheet.x, sheet.y) = (zoom, x, y);
            }
        });
        self.files.note = "Copied to a new drawing".into();
    }
}
