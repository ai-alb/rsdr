//! Benchmark sweep: every renderer, shape count and zoom, then one text report.
//! No `egui` here, so it can be tested on its own.

pub const COUNTS: [usize; 3] = [1_000, 10_000, 50_000];
pub const ZOOMS: [f64; 3] = [0.1, 1.1, 8.0];
const WARMUP: usize = 5;
const SAMPLES: usize = 30;
const CASES: usize = Kind::ALL.len() * COUNTS.len() * ZOOMS.len();

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    /// `vello_gpu`: paths prepared on the CPU.
    Gpu,
    /// Compute `vello`: paths prepared on the GPU.
    Vello,
    /// Compute `vello`, shapes encoded once and only moved / zoomed after.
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
    /// Building the shape paths.
    pub shapes: f32,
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
        self.shapes + self.scene + self.render
    }
}

pub struct Bench {
    case: usize,
    frame: usize,
    samples: Vec<Sample>,
    report: String,
    ink: Option<f32>,
}

impl Bench {
    pub fn new(header: String) -> Self {
        let report = format!(
            "{header}\nMedian ms of {SAMPLES} frames. worst = longest frame interval.\n\
             renderer    shapes  zoom  | shapes  scene  render    cpu    gpu | interval  worst |  ink\n"
        );
        Self { case: 0, frame: 0, samples: Vec::with_capacity(SAMPLES), report, ink: None }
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

    /// True on the first frame of a case (a warm-up frame), where the drawn area is measured.
    pub fn wants_ink(&self) -> bool {
        self.frame == 0
    }

    pub fn set_ink(&mut self, ink: Option<f32>) {
        self.ink = ink;
    }

    /// Record the frame just drawn. Returns the report after the last case.
    pub fn push(&mut self, sample: Sample) -> Option<String> {
        self.frame += 1;
        if self.frame <= WARMUP {
            return None;
        }
        self.samples.push(sample);
        if self.samples.len() < SAMPLES {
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
            "{:<11} {count:>6}  {:>3.0}%  | {:>6.2} {:>6.2} {:>7.2} {:>6.2} {:>6.2} | {:>8.1} {worst:>6.1} | {}\n",
            kind.name(),
            zoom * 100.0,
            median(|s| s.shapes),
            median(|s| s.scene),
            median(|s| s.render),
            median(Sample::cpu),
            median(|s| s.gpu),
            median(|s| s.interval),
            self.ink.map_or("?".into(), |v| format!("{v:.1}%")),
        );
        self.report.push_str(&row);
        self.samples.clear();
        self.frame = 0;
        self.case += 1;
        (self.case == CASES).then(|| std::mem::take(&mut self.report))
    }
}
