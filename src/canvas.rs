//! Renderer spike: `vello_gpu` or compute `vello` draws into a texture that egui shows.

use std::time::Instant;

use eframe::{egui, egui_wgpu::RenderState, wgpu};
use vello_common::kurbo::{Affine, BezPath, Ellipse, Rect, Shape, Stroke};
use vello_common::peniko::Color;

use crate::bench::{Kind, Sample};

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
    last: Option<(Kind, Affine, usize)>,
    /// Compute `vello`: built on first use (compiles shaders).
    vello: Option<vello::Renderer>,
    frame: vello::Scene,
    /// Shapes encoded once in drawing coordinates, for `Kind::Reuse`.
    cache: Option<(usize, vello::Scene)>,
    /// Times of the last drawn frame (`interval` is left at 0).
    pub times: Sample,
}

impl Canvas {
    /// `wait`: also time how long the GPU takes to finish (benchmark only, it stalls the frame).
    pub fn draw(&mut self, rs: &RenderState, size: (u16, u16), kind: Kind, view: Affine, count: usize, always: bool, wait: bool) -> Option<egui::TextureId> {
        if self.target.as_ref().map_or(true, |t| t.size != size) {
            if let Some(old) = self.target.take() {
                rs.renderer.write().free_texture(&old.id);
            }
            self.target = Some(new_target(rs, size));
            self.last = None;
        }
        let id = self.target.as_ref()?.id;
        if !always && self.last == Some((kind, view, count)) {
            return Some(id);
        }
        self.times = match kind {
            Kind::Gpu => self.draw_gpu(rs, view, count),
            Kind::Vello | Kind::Reuse => self.draw_vello(rs, kind, view, count),
        };
        if wait {
            let start = Instant::now();
            finish(rs);
            self.times.gpu = millis(start);
        }
        self.last = Some((kind, view, count));
        Some(id)
    }

    fn draw_gpu(&mut self, rs: &RenderState, view: Affine, count: usize) -> Sample {
        let Some(t) = self.target.as_mut() else { return Sample::default() };
        let start = Instant::now();
        let paths = shapes(count);
        let shaped = Instant::now();
        build(&mut t.scene, view, &paths);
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
        Sample { shapes: (shaped - start).as_secs_f32() * 1000.0, scene: (built - shaped).as_secs_f32() * 1000.0, render: millis(built), ..Default::default() }
    }

    fn draw_vello(&mut self, rs: &RenderState, kind: Kind, view: Affine, count: usize) -> Sample {
        let Some(t) = self.target.as_ref() else { return Sample::default() };
        let renderer = self.vello.get_or_insert_with(|| {
            let options = vello::RendererOptions { antialiasing_support: vello::AaSupport::area_only(), ..Default::default() };
            vello::Renderer::new(&rs.device, options).unwrap_or_else(|e| panic!("vello could not start: {e}"))
        });
        let start = Instant::now();
        let mut shaped = start;
        self.frame.reset();
        if kind == Kind::Reuse {
            if self.cache.as_ref().map_or(true, |c| c.0 != count) {
                let paths = shapes(count);
                shaped = Instant::now();
                let mut scene = vello::Scene::new();
                encode(&mut scene, Affine::IDENTITY, &paths);
                self.cache = Some((count, scene));
            }
            if let Some((_, scene)) = &self.cache {
                self.frame.append(scene, Some(view));
            }
        } else {
            let paths = shapes(count);
            shaped = Instant::now();
            encode(&mut self.frame, view, &paths);
        }
        let built = Instant::now();
        let params = vello::RenderParams {
            base_color: Color::from_rgb8(255, 255, 255),
            width: t.size.0.into(),
            height: t.size.1.into(),
            antialiasing_method: vello::AaConfig::Area,
        };
        if let Err(e) = renderer.render_to_texture(&rs.device, &rs.queue, &self.frame, &t.view, &params) {
            panic!("render failed: {e}");
        }
        Sample { shapes: (shaped - start).as_secs_f32() * 1000.0, scene: (built - shaped).as_secs_f32() * 1000.0, render: millis(built), ..Default::default() }
    }

    /// Percent of canvas pixels that are not background. Compute `vello` has fixed GPU buffers and
    /// can silently leave shapes out, so the report shows how much each renderer really drew.
    pub fn ink(&self, rs: &RenderState) -> Option<f32> {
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
        let inked: usize = data
            .chunks_exact(row as usize)
            .map(|line| line[..width as usize * 4].chunks_exact(4).filter(|p| p[..3] != [255, 255, 255]).count())
            .sum();
        Some(inked as f32 * 100.0 / (width as f32 * height as f32))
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

fn encode(scene: &mut vello::Scene, view: Affine, paths: &[BezPath]) {
    let stroke = Stroke::new(2.0);
    for path in paths {
        scene.fill(vello::peniko::Fill::NonZero, view, Color::from_rgb8(165, 216, 255), None, path);
        scene.stroke(&stroke, view, Color::from_rgb8(30, 30, 30), None, path);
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
            | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = texture.create_view(&Default::default());
    let config = vello_gpu::RenderTargetConfig { format, width: size.0, height: size.1 };
    let (renderer, resources) = vello_gpu::Renderer::new(&rs.device, &rs.queue, &config);
    let id = rs.renderer.write().register_native_texture(&rs.device, &view, wgpu::FilterMode::Linear);
    Target { texture, renderer, resources, scene: vello_gpu::Scene::new(size.0, size.1), view, id, size }
}

/// A grid of rectangles and ellipses.
fn shapes(count: usize) -> Vec<BezPath> {
    let columns = (count as f64).sqrt().ceil() as usize;
    (0..count)
        .map(|i| {
            let x = (i % columns) as f64 * 90.0 + 20.0;
            let y = (i / columns) as f64 * 70.0 + 20.0;
            let r = Rect::new(x, y, x + 70.0, y + 50.0);
            if i % 2 == 0 { r.to_path(0.1) } else { Ellipse::from_rect(r).to_path(0.1) }
        })
        .collect()
}

/// Filled and outlined. Everything is sent each time (no culling yet).
fn build(scene: &mut vello_gpu::Scene, view: Affine, paths: &[BezPath]) {
    scene.reset();
    scene.set_transform(Affine::IDENTITY);
    scene.set_paint(Color::from_rgb8(255, 255, 255));
    scene.fill_rect(&Rect::new(0.0, 0.0, 8192.0, 8192.0));
    scene.set_transform(view);
    scene.set_stroke(Stroke::new(2.0));
    for path in paths {
        scene.set_paint(Color::from_rgb8(165, 216, 255));
        scene.fill_path(path);
        scene.set_paint(Color::from_rgb8(30, 30, 30));
        scene.stroke_path(path);
    }
}
