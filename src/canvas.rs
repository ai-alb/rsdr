//! Renderer spike: `vello_gpu` or compute `vello` draws into a texture that egui shows.

use std::time::Instant;

use eframe::{egui, egui_wgpu::RenderState, wgpu};
use vello_common::kurbo::{Affine, Rect, Stroke};
use vello_common::peniko::Color;

use crate::bench::{Kind, Sample};
use crate::shapes::{elements, is_simple, visible, Content, Element, Item, Paint, Rgb};

struct Target {
    texture: wgpu::Texture,
    renderer: vello_gpu::Renderer,
    resources: vello_gpu::Resources,
    scene: vello_gpu::Scene,
    view: wgpu::TextureView,
    id: egui::TextureId,
    size: (u16, u16),
}

#[derive(Default)]
pub struct Canvas {
    target: Option<Target>,
    last: Option<(Kind, Affine, Content)>,
    /// Compute `vello`: built on first use (compiles shaders).
    vello: Option<vello::Renderer>,
    frame: vello::Scene,
    /// The test drawing, built once per content.
    elements: Vec<Element>,
    loaded: Option<Content>,
    /// For `Kind::Reuse`: each element encoded once, full and simple form.
    pieces: Vec<[Option<vello::Scene>; 2]>,
    /// Times of the last drawn frame (`interval` is left at 0).
    pub times: Sample,
}

impl Canvas {
    /// `wait`: also time how long the GPU takes to finish (benchmark only, it stalls the frame).
    /// `clear`: wipe the canvas before compute `vello`, so a frame it fails to draw shows as blank.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(&mut self, rs: &RenderState, size: (u16, u16), kind: Kind, view: Affine, content: Content, always: bool, wait: bool, clear: bool) -> Option<egui::TextureId> {
        if self.target.as_ref().map_or(true, |t| t.size != size) {
            if let Some(old) = self.target.take() {
                rs.renderer.write().free_texture(&old.id);
            }
            self.target = Some(new_target(rs, size));
            self.last = None;
        }
        let id = self.target.as_ref()?.id;
        if !always && self.last == Some((kind, view, content)) {
            return Some(id);
        }
        if clear && kind != Kind::Gpu {
            self.clear(rs);
        }
        if self.loaded != Some(content) {
            self.elements = elements(content);
            self.pieces = std::iter::repeat_with(Default::default).take(self.elements.len()).collect();
            self.loaded = Some(content);
        }
        self.times = match kind {
            Kind::Gpu => self.draw_gpu(rs, view),
            Kind::Vello | Kind::Reuse => self.draw_vello(rs, kind, view),
            Kind::Check => {
                let first = self.draw_vello(rs, kind, view);
                if first.failed == 0 {
                    first
                } else {
                    let again = self.draw_gpu(rs, view);
                    Sample {
                        cull: first.cull + again.cull,
                        scene: first.scene + again.scene,
                        render: first.render + again.render,
                        failed: first.failed,
                        ..again
                    }
                }
            }
        };
        if wait {
            let start = Instant::now();
            finish(rs);
            self.times.gpu = millis(start);
        }
        self.last = Some((kind, view, content));
        Some(id)
    }

    fn clear(&self, rs: &RenderState) {
        let Some(t) = self.target.as_ref() else { return };
        let (width, height) = (u32::from(t.size.0), u32::from(t.size.1));
        let white = vec![255u8; width as usize * height as usize * 4];
        rs.queue.write_texture(
            t.texture.as_image_copy(),
            &white,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(width * 4), rows_per_image: None },
            t.texture.size(),
        );
    }

    fn draw_gpu(&mut self, rs: &RenderState, view: Affine) -> Sample {
        let Some(t) = self.target.as_mut() else { return Sample::default() };
        let start = Instant::now();
        let shown = visible(&self.elements, view, t.size.0.into(), t.size.1.into());
        let culled = Instant::now();
        let simple = is_simple(view);
        build(&mut t.scene, view, shown.iter().flat_map(|&i| self.elements[i].items(simple)));
        let built = Instant::now();
        let mut encoder = rs.device.create_command_encoder(&Default::default());
        let done = t.renderer.render(
            &t.scene,
            &mut t.resources,
            &mut encoder,
            vello_gpu::RenderTarget { view: &t.view, depth_view: None },
            &vello_gpu::TextureBindings::new(),
            vello_gpu::RenderOptions::default(),
        );
        rs.queue.submit([encoder.finish()]);
        if let Err(e) = done {
            panic!("render failed: {e:?}");
        }
        Sample { cull: (culled - start).as_secs_f32() * 1000.0, scene: (built - culled).as_secs_f32() * 1000.0, render: millis(built), shown: shown.len(), ..Default::default() }
    }

    fn draw_vello(&mut self, rs: &RenderState, kind: Kind, view: Affine) -> Sample {
        let Some(t) = self.target.as_ref() else { return Sample::default() };
        let renderer = self.vello.get_or_insert_with(|| {
            let options = vello::RendererOptions { antialiasing_support: vello::AaSupport::area_only(), ..Default::default() };
            vello::Renderer::new(&rs.device, options).unwrap_or_else(|e| panic!("vello could not start: {e}"))
        });
        let start = Instant::now();
        self.frame.reset();
        let shown = visible(&self.elements, view, t.size.0.into(), t.size.1.into());
        let culled = Instant::now();
        let simple = is_simple(view);
        for &i in &shown {
            let items = self.elements[i].items(simple);
            if kind != Kind::Vello {
                let piece = self.pieces[i][usize::from(simple)].get_or_insert_with(|| {
                    let mut scene = vello::Scene::new();
                    encode(&mut scene, Affine::IDENTITY, items);
                    scene
                });
                self.frame.append(piece, Some(view));
            } else {
                encode(&mut self.frame, view, items);
            }
        }
        let built = Instant::now();
        let params = vello::RenderParams {
            base_color: Color::from_rgb8(255, 255, 255),
            width: t.size.0.into(),
            height: t.size.1.into(),
            antialiasing_method: vello::AaConfig::Area,
        };
        let mut failed = 0;
        if kind == Kind::Check {
            // waits for the GPU between its two halves, to read the counters
            #[allow(deprecated)]
            let job = renderer.render_to_texture_async(&rs.device, &rs.queue, &self.frame, &t.view, &params, vello::low_level::DebugLayers::none());
            match vello::util::block_on_wgpu(&rs.device, job) {
                // no counters = cannot tell, so treat as failed
                Ok(counters) => failed = counters.map_or(u32::MAX, |c| c.failed),
                Err(e) => panic!("render failed: {e}"),
            }
        } else if let Err(e) = renderer.render_to_texture(&rs.device, &rs.queue, &self.frame, &t.view, &params) {
            panic!("render failed: {e}");
        }
        Sample { cull: (culled - start).as_secs_f32() * 1000.0, scene: (built - culled).as_secs_f32() * 1000.0, render: millis(built), shown: shown.len(), failed, ..Default::default() }
    }

    /// The red channel of every canvas pixel. Compute `vello` has fixed GPU buffers and can
    /// silently leave shapes out, so the benchmark compares what each renderer really drew.
    pub fn pixels(&self, rs: &RenderState) -> Option<Vec<u8>> {
        let t = self.target.as_ref()?;
        let (width, height) = (u32::from(t.size.0), u32::from(t.size.1));
        let row = (width * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let buffer = rs.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("ink"),
            size: u64::from(row) * u64::from(height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = rs.device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            t.texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: None },
            },
            t.texture.size(),
        );
        rs.queue.submit([encoder.finish()]);
        buffer.slice(..).map_async(wgpu::MapMode::Read, |_| {});
        finish(rs);
        let data = buffer.slice(..).get_mapped_range().ok()?;
        let pixels = data
            .chunks_exact(row as usize)
            .flat_map(|line| line[..width as usize * 4].chunks_exact(4).map(|p| p[0]))
            .collect();
        Some(pixels)
    }
}

fn millis(since: Instant) -> f32 {
    since.elapsed().as_secs_f32() * 1000.0
}

/// Block until the GPU has done all submitted work.
fn finish(rs: &RenderState) {
    if let Err(e) = rs.device.poll(wgpu::PollType::wait_indefinitely()) {
        panic!("GPU wait failed: {e}");
    }
}

fn color(c: Rgb) -> Color {
    Color::from_rgb8(c[0], c[1], c[2])
}

fn encode(scene: &mut vello::Scene, view: Affine, items: &[Item]) {
    for item in items {
        match item.paint {
            Paint::Fill => scene.fill(vello::peniko::Fill::NonZero, view, color(item.color), None, &item.path),
            Paint::Stroke(width) => scene.stroke(&Stroke::new(width), view, color(item.color), None, &item.path),
        }
    }
}

fn new_target(rs: &RenderState, size: (u16, u16)) -> Target {
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let texture = rs.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("canvas"),
        size: wgpu::Extent3d { width: size.0.into(), height: size.1.into(), depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::STORAGE_BINDING
            | wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_SRC
            | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let view = texture.create_view(&Default::default());
    let config = vello_gpu::RenderTargetConfig { format, width: size.0, height: size.1 };
    let (renderer, resources) = vello_gpu::Renderer::new(&rs.device, &rs.queue, &config);
    let id = rs.renderer.write().register_native_texture(&rs.device, &view, wgpu::FilterMode::Linear);
    Target { texture, renderer, resources, scene: vello_gpu::Scene::new(size.0, size.1), view, id, size }
}

/// The caller passes only what is on screen.
fn build<'a>(scene: &mut vello_gpu::Scene, view: Affine, items: impl Iterator<Item = &'a Item>) {
    scene.reset();
    scene.set_transform(Affine::IDENTITY);
    scene.set_paint(Color::from_rgb8(255, 255, 255));
    scene.fill_rect(&Rect::new(0.0, 0.0, 8192.0, 8192.0));
    scene.set_transform(view);
    for item in items {
        scene.set_paint(color(item.color));
        match item.paint {
            Paint::Fill => scene.fill_path(&item.path),
            Paint::Stroke(width) => {
                scene.set_stroke(Stroke::new(width));
                scene.stroke_path(&item.path);
            }
        }
    }
}
