//! Benchmark sweep: every renderer, shape count and zoom, then one text report.
//! No `egui` here, so it can be tested on its own.

pub const COUNTS: [usize; 5] = [1_000, 5_000, 10_000, 20_000, 50_000];
/// 25 % is just above the size where shapes turn simple: the most full-detail shapes on screen.
pub const ZOOMS: [f64; 4] = [0.1, 0.25, 1.1, 8.0];
const WARMUP: usize = 5;
const SAMPLES: usize = 30;
/// Slow cases (frames longer than `SLOW_MS`) stop at this many samples.
const SLOW_SAMPLES: usize = 10;
const SLOW_MS: f32 = 200.0;
/// Red channel values: below `INKED` a pixel is clearly drawn, above `BLANK` clearly empty.
/// The gap between them ignores edge smoothing differences between renderers.
const INKED: u8 = 160;
const BLANK: u8 = 230;
const CASES: usize = Kind::ALL.len() * COUNTS.len() * ZOOMS.len();

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    /// `vello_gpu`: paths prepared on the CPU.
    Gpu,
    /// Compute `vello`: paths prepared on the GPU.
    Vello,
    /// Compute `vello`, each shape encoded once and only moved / zoomed after.
    Reuse,
}

impl Kind {
    pub const ALL: [Kind; 3] = [Kind::Gpu, Kind::Vello, Kind::Reuse];

    pub fn name(self) -> &'static str {
        match self {
            Kind::Gpu => "vello_gpu",
            Kind::Vello => "vello",
            Kind::Reuse => "vello reuse",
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
    /// Percent of the `vello_gpu` drawn pixels missing from this case.
    lost: Option<f32>,
    /// `vello_gpu` pictures per count and zoom: the reference.
    reference: Vec<Option<Vec<u8>>>,
}

impl Bench {
    pub fn new(header: String) -> Self {
        let report = format!(
            "{header}\nHeavy shapes: hachure + double outline. Off-screen skipped, tiny ones simple.\n\
             Median ms of {SAMPLES} frames ({SLOW_SAMPLES} if over {SLOW_MS:.0} ms). worst = longest frame interval.\n\
             lost = part of the vello_gpu picture missing.\n\
             renderer    shapes  zoom  |  shown |   cull  scene  render    cpu    gpu | interval  worst |    ink   lost\n"
        );
        Self {
            case: 0,
            frame: 0,
            samples: Vec::with_capacity(SAMPLES),
            report,
            ink: None,
            lost: None,
            reference: vec![None; COUNTS.len() * ZOOMS.len()],
        }
    }

    /// Renderer, shape count and zoom to draw now.
    pub fn case(&self) -> (Kind, usize, f64) {
        let case = self.case.min(CASES - 1);
        let kind = Kind::ALL[case / (COUNTS.len() * ZOOMS.len())];
        (kind, COUNTS[case / ZOOMS.len() % COUNTS.len()], ZOOMS[case % ZOOMS.len()])
    }

    /// Which case is running, for the status bar: (current, total).
    pub fn progress(&self) -> (usize, usize) {
        (self.case + 1, CASES)
    }

    /// The rows finished so far.
    pub fn report(&self) -> &str {
        &self.report
    }

    /// True on the first frame of a case (a warm-up frame), where the picture is checked.
    pub fn wants_pixels(&self) -> bool {
        self.frame == 0
    }

    /// The red channel of the picture just drawn for the current case.
    pub fn set_pixels(&mut self, pixels: Option<Vec<u8>>) {
        let (kind, _, _) = self.case();
        let slot = self.case % (COUNTS.len() * ZOOMS.len());
        self.ink = pixels.as_ref().map(|p| percent(p.iter().filter(|&&v| v < BLANK).count(), p.len()));
        if kind == Kind::Gpu {
            self.lost = None;
            self.reference[slot] = pixels;
        } else {
            self.lost = match (&self.reference[slot], &pixels) {
                (Some(want), Some(got)) if want.len() == got.len() => {
                    let drawn = want.iter().filter(|&&v| v < INKED).count();
                    let missing = want.iter().zip(got).filter(|(&w, &g)| w < INKED && g > BLANK).count();
                    Some(percent(missing, drawn))
                }
                _ => None,
            };
        }
    }

    /// Record the frame just drawn. Returns the report after the last case.
    pub fn push(&mut self, sample: Sample) -> Option<String> {
        self.frame += 1;
        if self.frame <= WARMUP {
            return None;
        }
        self.samples.push(sample);
        let slow = self.samples.len() >= SLOW_SAMPLES && sample.interval > SLOW_MS;
        if self.samples.len() < SAMPLES && !slow {
            return None;
        }
        let (kind, count, zoom) = self.case();
        let median = |value: fn(&Sample) -> f32| {
            let mut all: Vec<f32> = self.samples.iter().map(value).collect();
            all.sort_by(f32::total_cmp);
            (all[(all.len() - 1) / 2] + all[all.len() / 2]) / 2.0
        };
        let worst = self.samples.iter().map(|s| s.interval).fold(0.0, f32::max);
        let row = format!(
            "{:<11} {count:>6}  {:>3.0}%  | {:>6} | {:>6.2} {:>6.2} {:>7.2} {:>6.2} {:>6.2} | {:>8.1} {worst:>6.1} | {:>6} {:>6}\n",
            kind.name(),
            zoom * 100.0,
            self.samples[0].shown,
            median(|s| s.cull),
            median(|s| s.scene),
            median(|s| s.render),
            median(Sample::cpu),
            median(|s| s.gpu),
            median(|s| s.interval),
            self.ink.map_or("?".into(), |v| format!("{v:.1}%")),
            match self.lost {
                Some(v) => format!("{v:.1}%"),
                None if kind == Kind::Gpu => "ref".into(),
                None => "?".into(),
            },
        );
        self.report.push_str(&row);
        self.samples.clear();
        self.frame = 0;
        self.case += 1;
        (self.case == CASES).then(|| std::mem::take(&mut self.report))
    }
}

fn percent(part: usize, whole: usize) -> f32 {
    if whole == 0 {
        0.0
    } else {
        part as f32 * 100.0 / whole as f32
    }
}
