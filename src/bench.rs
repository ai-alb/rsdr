//! Benchmark sweep on a 4K canvas: many shapes and one huge path, every renderer, then one text report.
//! No `egui` here, so it can be tested on its own.

use crate::shapes::{Content, Load};

/// The canvas the benchmark draws, whatever the window size.
pub const CANVAS: (u16, u16) = (3840, 2160);
const GRID_COUNTS: [usize; 4] = [5_000, 10_000, 20_000, 50_000];
/// 25 % is just above the size where shapes turn simple: the most full-detail shapes on screen.
const GRID_ZOOMS: [f64; 3] = [0.1, 0.25, 1.1];
/// Curve segments of the huge path.
const HUGE_COUNTS: [usize; 5] = [10_000, 50_000, 100_000, 200_000, 500_000];
/// At 800 % most of the path is off screen but still has to be processed.
const HUGE_ZOOMS: [f64; 2] = [1.0, 8.0];
const WARMUP: usize = 5;
const SAMPLES: usize = 30;
/// Slow cases (frames longer than `SLOW_MS`) stop at this many samples.
const SLOW_SAMPLES: usize = 10;
const SLOW_MS: f32 = 200.0;
/// Red channel values above this are clearly empty.
const BLANK: u8 = 230;
const GRID_SCENES: usize = GRID_COUNTS.len() * GRID_ZOOMS.len();
/// Each scene is drawn by both benchmarked renderers before the next one.
const CASES: usize = (GRID_SCENES + HUGE_COUNTS.len() * HUGE_ZOOMS.len()) * Kind::BENCH.len();

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    /// `vello_gpu`: paths prepared on the CPU.
    Gpu,
    /// Compute `vello`: paths prepared on the GPU.
    Vello,
    /// Compute `vello`, each shape encoded once and only moved / zoomed after.
    Reuse,
    /// `Reuse` that reads the buffer counters back later, grows what overflowed and draws again.
    Grow,
}

impl Kind {
    pub const ALL: [Kind; 4] = [Kind::Gpu, Kind::Vello, Kind::Reuse, Kind::Grow];
    /// Compute `vello` only: as it comes, and with growing buffers.
    pub const BENCH: [Kind; 2] = [Kind::Reuse, Kind::Grow];

    pub fn name(self) -> &'static str {
        match self {
            Kind::Gpu => "vello_gpu",
            Kind::Vello => "vello",
            Kind::Reuse => "vello reuse",
            Kind::Grow => "vello grow",
        }
    }
}

/// One frame, all in milliseconds.
#[derive(Clone, Copy, Default)]
pub struct Sample {
    /// Finding the shapes on screen.
    pub cull: f32,
    /// How many were on screen.
    pub shown: usize,
    /// Handing the paths to the renderer's scene.
    pub scene: f32,
    /// Encoding and submitting the GPU work.
    pub render: f32,
    /// Wait for the GPU to finish after submitting.
    pub gpu: f32,
    /// Time since the previous frame.
    pub interval: f32,
    /// The rest is `Kind::Grow` only, and tells about earlier frames.
    /// Overflow bits of the newest frame reported.
    pub failed: u32,
    /// 1 if an overflow was answered with bigger buffers.
    pub grew: u32,
    /// An overflow that bigger buffers cannot solve.
    pub stuck: bool,
    /// Total size of the bump buffers.
    pub buffer_bytes: u64,
}

impl Sample {
    pub fn cpu(&self) -> f32 {
        self.cull + self.scene + self.render
    }
}

pub struct Bench {
    case: usize,
    frame: usize,
    samples: Vec<Sample>,
    report: String,
    ink: Option<f32>,
    /// Counted over every frame of the case, warm-up included.
    grows: u32,
    stuck: bool,
}

impl Bench {
    pub fn new(header: String) -> Self {
        let report = format!(
            "{header}\ngrid = heavy shapes (count = shapes). path = one huge filled + outlined path (count = curve segments).\n\
             Median ms of {SAMPLES} frames ({SLOW_SAMPLES} if over {SLOW_MS:.0} ms). worst = longest frame interval.\n\
             ink = part of the canvas drawn on; 0.0% = blank.\n\
             vello reuse: default buffers, no check. vello grow: grows = overflows answered with bigger buffers,\n\
             MB = size of those buffers, failed = flag of the last frame (0x0 = fitted), stuck = cannot grow enough.\n\
             renderer    load   count  zoom  |  shown |   cull  scene  render    cpu    gpu | interval  worst |    ink grows    MB failed\n"
        );
        Self {
            case: 0,
            frame: 0,
            samples: Vec::with_capacity(SAMPLES),
            report,
            ink: None,
            grows: 0,
            stuck: false,
        }
    }

    /// Renderer, content and zoom to draw now.
    pub fn case(&self) -> (Kind, Content, f64) {
        case_at(self.case.min(CASES - 1))
    }

    /// Which case is running, for the status bar: (current, total).
    pub fn progress(&self) -> (usize, usize) {
        (self.case + 1, CASES)
    }

    /// The rows finished so far, and the case about to run (the one to blame if the app ends).
    pub fn partial(&self) -> String {
        let (kind, content, zoom) = self.case();
        format!("{}running: {} {} {} {:.0}%\n", self.report, kind.name(), load_name(content.load), content.count, zoom * 100.0)
    }

    /// True on the last warm-up frame of a case, where the picture is checked: by then the
    /// buffers have had time to grow.
    pub fn wants_pixels(&self) -> bool {
        self.frame == WARMUP - 1
    }

    /// The red channel of the picture just drawn for the current case.
    pub fn set_pixels(&mut self, pixels: Option<Vec<u8>>) {
        self.ink = pixels.map(|p| percent(p.iter().filter(|&&v| v < BLANK).count(), p.len()));
    }

    /// Record the frame just drawn. Returns the report after the last case.
    pub fn push(&mut self, sample: Sample) -> Option<String> {
        self.frame += 1;
        self.grows += sample.grew;
        self.stuck |= sample.stuck;
        if self.frame <= WARMUP {
            return None;
        }
        self.samples.push(sample);
        let slow = self.samples.len() >= SLOW_SAMPLES && sample.interval > SLOW_MS;
        if self.samples.len() < SAMPLES && !slow {
            return None;
        }
        let (kind, content, zoom) = self.case();
        let median = |value: fn(&Sample) -> f32| {
            let mut all: Vec<f32> = self.samples.iter().map(value).collect();
            all.sort_by(f32::total_cmp);
            (all[(all.len() - 1) / 2] + all[all.len() / 2]) / 2.0
        };
        let worst = self.samples.iter().map(|s| s.interval).fold(0.0, f32::max);
        let (grows, megabytes, failed) = if kind == Kind::Grow {
            let last = self.samples.last().copied().unwrap_or_default();
            let failed = if self.stuck { "stuck".into() } else { format!("{:#x}", last.failed) };
            (self.grows.to_string(), format!("{:.0}", last.buffer_bytes as f64 / f64::from(1 << 20)), failed)
        } else {
            ("-".into(), "-".into(), "-".into())
        };
        let row = format!(
            "{:<11} {:<4} {:>7}  {:>3.0}%  | {:>6} | {:>6.2} {:>6.2} {:>7.2} {:>6.2} {:>6.2} | {:>8.1} {worst:>6.1} | {:>6} {grows:>5} {megabytes:>5} {failed:>6}\n",
            kind.name(),
            load_name(content.load),
            content.count,
            zoom * 100.0,
            self.samples[0].shown,
            median(|s| s.cull),
            median(|s| s.scene),
            median(|s| s.render),
            median(Sample::cpu),
            median(|s| s.gpu),
            median(|s| s.interval),
            self.ink.map_or("?".into(), |v| format!("{v:.1}%")),
        );
        self.report.push_str(&row);
        self.samples.clear();
        self.ink = None;
        self.grows = 0;
        self.stuck = false;
        self.frame = 0;
        self.case += 1;
        (self.case == CASES).then(|| std::mem::take(&mut self.report))
    }
}

fn case_at(case: usize) -> (Kind, Content, f64) {
    let kind = Kind::BENCH[case % Kind::BENCH.len()];
    let scene = case / Kind::BENCH.len();
    let (load, count, zoom) = if scene < GRID_SCENES {
        (Load::Grid, GRID_COUNTS[scene / GRID_ZOOMS.len()], GRID_ZOOMS[scene % GRID_ZOOMS.len()])
    } else {
        let huge = scene - GRID_SCENES;
        (Load::Huge, HUGE_COUNTS[huge / HUGE_ZOOMS.len()], HUGE_ZOOMS[huge % HUGE_ZOOMS.len()])
    };
    (kind, Content { load, count, heavy: true }, zoom)
}

fn load_name(load: Load) -> &'static str {
    match load {
        Load::Grid => "grid",
        Load::Huge => "path",
    }
}

fn percent(part: usize, whole: usize) -> f32 {
    if whole == 0 {
        0.0
    } else {
        part as f32 * 100.0 / whole as f32
    }
}
