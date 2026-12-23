//! Patched in (not upstream): when a frame overflows Vello's fixed GPU buffers, make them bigger
//! for the next draw, and smaller again after a long stretch that does not need them. The counters
//! are read back later, so no frame waits for the GPU.

use std::collections::VecDeque;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use vello_encoding::{BufferSize, BumpAllocators, RenderConfig};
use wgpu::{Device, Queue, TextureView};

use crate::low_level::Render;
use crate::wgpu_engine::ExternalResource;
use crate::{RenderParams, Renderer, Result, Scene};

/// Largest single buffer asked for.
const MAX_BYTES: u64 = 256 << 20;
/// Keeps the indirect dispatches (256 elements per workgroup) within 65535 workgroups.
const MAX_ELEMENTS: u32 = 1 << 23;
/// `PTCL_INITIAL_ALLOC` in `shader/shared/ptcl.wgsl`.
const PTCL_PER_TILE: u32 = 64;
/// Frames whose counters may be on their way back at once.
const MAX_PENDING: usize = 4;
/// A grown buffer shrinks after this many frames in a row that used under 2/5 of it.
const QUIET_FRAMES: u32 = 120;

/// The bump buffers: lines, bin data, tiles, segment counts, segments, blend, ptcl.
const COUNT: usize = 7;
const PTCL: usize = 6;

/// What one frame was given.
#[derive(Clone, Copy, Default)]
pub(crate) struct Used {
    /// Buffer lengths in elements.
    len: [u32; COUNT],
    element_bytes: [u32; COUNT],
    bin_data_start: u32,
    /// Part of `ptcl` taken by the screen tiles before any bump allocation.
    ptcl_static: u32,
}

/// Raise the buffers of `config` to at least `floor` (0 = keep the default).
pub(crate) fn apply(config: &mut RenderConfig, floor: &[u32; COUNT]) -> Used {
    let mut used = Used {
        bin_data_start: config.gpu.layout.bin_data_start,
        ptcl_static: config.gpu.width_in_tiles * config.gpu.height_in_tiles * PTCL_PER_TILE,
        ..Used::default()
    };
    macro_rules! buffer {
        ($i:expr, $field:ident) => {{
            let size = &mut config.buffer_sizes.$field;
            if floor[$i] > size.len() {
                *size = BufferSize::new(floor[$i]);
            }
            used.len[$i] = size.len();
            used.element_bytes[$i] = size.size_in_bytes() / size.len();
        }};
    }
    buffer!(0, lines);
    buffer!(1, bin_data);
    buffer!(2, tiles);
    buffer!(3, seg_counts);
    buffer!(4, segments);
    buffer!(5, blend_spill);
    buffer!(PTCL, ptcl);
    config.gpu.lines_size = used.len[0];
    config.gpu.binning_size = used.len[1] - used.bin_data_start;
    config.gpu.tiles_size = used.len[2];
    config.gpu.seg_counts_size = used.len[3];
    config.gpu.segments_size = used.len[4];
    config.gpu.blend_size = used.len[5];
    config.gpu.ptcl_size = used.len[PTCL];
    used
}

/// What a finished frame turned out to be.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum OverflowState {
    /// Everything fitted.
    Fit,
    /// Something did not fit and was not drawn; the buffers are bigger now, so draw again.
    Grew,
    /// Something did not fit and the buffers cannot grow enough. Use another renderer.
    Stuck,
}

/// The answer for one or more finished frames.
#[derive(Clone, Copy, Debug)]
pub struct Overflow {
    /// Whether to do anything.
    pub state: OverflowState,
    /// The shaders' failure bits.
    pub failed: u32,
    /// Total size of the bump buffers of the newest finished frame.
    pub bytes: u64,
}

struct Pending {
    buffer: wgpu::Buffer,
    ready: Receiver<bool>,
    used: Used,
}

/// Grown sizes and the counters still on their way back.
#[derive(Default)]
pub(crate) struct Growth {
    floor: [u32; COUNT],
    pending: VecDeque<Pending>,
    /// Frames in a row that left a grown buffer mostly unused, and the most one of them needed.
    quiet: [u32; COUNT],
    peak: [u32; COUNT],
}

/// The elements each buffer had to hold for a frame.
fn needs(used: &Used, bump: &BumpAllocators) -> [u32; COUNT] {
    [
        bump.lines,
        used.bin_data_start.saturating_add(bump.binning),
        bump.tile,
        bump.seg_counts,
        bump.segments,
        bump.blend,
        used.ptcl_static.saturating_add(bump.ptcl),
    ]
}

impl Growth {
    /// Lower a grown floor once it has been far too big for a long stretch of frames.
    /// Only for frames that fitted: after an overflow the later counters read low.
    fn shrink(&mut self, need: [u32; COUNT]) {
        for i in 0..COUNT {
            if u64::from(need[i]) * 5 >= u64::from(self.floor[i]) * 2 {
                self.quiet[i] = 0;
                self.peak[i] = 0;
                continue;
            }
            self.quiet[i] += 1;
            self.peak[i] = self.peak[i].max(need[i]);
            if self.quiet[i] >= QUIET_FRAMES {
                // below the default size a floor has no effect
                let want = self.peak[i].saturating_add(self.peak[i] / 2).next_power_of_two();
                self.floor[i] = self.floor[i].min(want);
                self.quiet[i] = 0;
                self.peak[i] = 0;
            }
        }
    }
}

/// Raise `floor` for every buffer the counters show was too small.
/// The counters are checked one by one: `segments` has no failure bit in the shaders.
fn judge(floor: &mut [u32; COUNT], used: &Used, bump: &BumpAllocators, limit: u64) -> OverflowState {
    let need = needs(used, bump);
    let mut over = false;
    for i in 0..COUNT {
        if need[i] <= used.len[i] {
            continue;
        }
        over = true;
        // powers of two, so the buffer pool's size classes never round past the limit
        let fits = (limit.min(MAX_BYTES) / u64::from(used.element_bytes[i])).max(1);
        let mut max = 1_u32 << fits.ilog2();
        if i != PTCL {
            max = max.min(MAX_ELEMENTS);
        }
        if need[i] > max {
            return OverflowState::Stuck;
        }
        let want = need[i].saturating_add(need[i] / 4).min(max).next_power_of_two().min(max);
        floor[i] = floor[i].max(want);
    }
    if over {
        OverflowState::Grew
    } else if bump.failed != 0 {
        OverflowState::Stuck
    } else {
        OverflowState::Fit
    }
}

impl Renderer {
    /// Like `render_to_texture`, with the grown buffer sizes, and with the counters sent back for
    /// [`Renderer::poll_overflow`]. A frame that overflows leaves `texture` unchanged.
    pub fn render_tracked(
        &mut self,
        device: &Device,
        queue: &Queue,
        scene: &Scene,
        texture: &TextureView,
        params: &RenderParams,
    ) -> Result<()> {
        let mut render = Render::new();
        render.floor = self.growth.floor;
        let mut recording = render.render_encoding_coarse(
            scene.encoding(),
            &mut self.resolver,
            &self.shaders,
            &mut self.image_atlas,
            params,
            true,
        );
        let target = render.out_image();
        let bump_buf = render.bump_buf();
        let used = render.used;
        render.record_fine(&self.shaders, &mut recording);
        let external_resources = [ExternalResource::Image(target, texture)];
        self.engine.run_recording(
            device,
            queue,
            &recording,
            &external_resources,
            "render_tracked",
            #[cfg(feature = "wgpu-profiler")]
            &mut self.profiler,
        )?;
        if let Some(buffer) = self.engine.take_download(bump_buf) {
            let (sender, ready) = channel();
            buffer.slice(..).map_async(wgpu::MapMode::Read, move |result| {
                // the receiver is gone if the frame was dropped from the queue
                let _ = sender.send(result.is_ok());
            });
            if self.growth.pending.len() == MAX_PENDING {
                self.growth.pending.pop_front();
            }
            self.growth.pending.push_back(Pending { buffer, ready, used });
        }
        Ok(())
    }

    /// Look at the counters that have arrived. Never waits. `None`: nothing new.
    pub fn poll_overflow(&mut self, device: &Device) -> Option<Overflow> {
        if self.growth.pending.is_empty() {
            return None;
        }
        // only runs the callbacks that are due; a lost device shows up at the next submit
        let _ = device.poll(wgpu::PollType::Poll);
        let limits = device.limits();
        let limit = limits.max_storage_buffer_binding_size.min(limits.max_buffer_size);
        let before = self.growth.floor;
        let mut answer: Option<Overflow> = None;
        while let Some(front) = self.growth.pending.front() {
            let mapped = match front.ready.try_recv() {
                Err(TryRecvError::Empty) => break,
                Ok(ok) => ok,
                Err(TryRecvError::Disconnected) => false,
            };
            let bump: Option<BumpAllocators> = if mapped {
                front
                    .buffer
                    .slice(..)
                    .get_mapped_range()
                    .ok()
                    .map(|data| bytemuck::pod_read_unaligned(&data))
            } else {
                None
            };
            let used = front.used;
            self.growth.pending.pop_front();
            // no counters = cannot tell, so give up on this renderer for the frame
            let (mut state, failed) = match bump {
                Some(bump) => {
                    let state = judge(&mut self.growth.floor, &used, &bump, limit);
                    if state == OverflowState::Fit {
                        self.growth.shrink(needs(&used, &bump));
                    }
                    (state, bump.failed)
                }
                None => (OverflowState::Stuck, u32::MAX),
            };
            // an earlier frame that grew still needs the redraw, even if a later one fitted
            if state == OverflowState::Fit && answer.is_some_and(|a| a.state == OverflowState::Grew)
            {
                state = OverflowState::Grew;
            }
            let bytes = (0..COUNT)
                .map(|i| u64::from(used.len[i]) * u64::from(used.element_bytes[i]))
                .sum();
            answer = Some(Overflow { state, failed, bytes });
        }
        if before != self.growth.floor {
            // the pool never frees by itself: drop the outgrown buffers
            self.engine.clear_pool();
        }
        answer
    }

    /// Whether counters are still on their way, so the caller should poll again soon.
    pub fn overflow_pending(&self) -> bool {
        !self.growth.pending.is_empty()
    }

    /// Go back to the default buffer sizes.
    pub fn reset_growth(&mut self) {
        self.growth = Growth::default();
        self.engine.clear_pool();
    }
}
