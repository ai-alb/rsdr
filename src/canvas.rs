//! Renderer spike: `vello_gpu` draws into a texture that egui shows.

use std::time::Instant;

use eframe::{egui, egui_wgpu::RenderState, wgpu};
use vello_common::kurbo::{Affine, BezPath, Ellipse, Rect, Shape, Stroke};
use vello_common::peniko::Color;

use crate::bench::Sample;

struct Target {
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
    last: Option<(Affine, usize)>,
    /// Times of the last drawn frame (`interval` is left at 0).
    pub times: Sample,
}

impl Canvas {
    pub fn draw(&mut self, rs: &RenderState, size: (u16, u16), view: Affine, count: usize, always: bool) -> Option<egui::TextureId> {
        if self.target.as_ref().map_or(true, |t| t.size != size) {
            if let Some(old) = self.target.take() {
                rs.renderer.write().free_texture(&old.id);
            }
            self.target = Some(new_target(rs, size));
            self.last = None;
        }
        let t = self.target.as_mut()?;
        if always || self.last != Some((view, count)) {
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
            self.times = Sample {
                shapes: (shaped - start).as_secs_f32() * 1000.0,
                scene: (built - shaped).as_secs_f32() * 1000.0,
                render: built.elapsed().as_secs_f32() * 1000.0,
                interval: 0.0,
            };
            if let Err(e) = done {
                panic!("render failed: {e:?}");
            }
            self.last = Some((view, count));
        }
        Some(t.id)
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
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    let view = texture.create_view(&Default::default());
    let config = vello_gpu::RenderTargetConfig { format, width: size.0, height: size.1 };
    let (renderer, resources) = vello_gpu::Renderer::new(&rs.device, &rs.queue, &config);
    let id = rs.renderer.write().register_native_texture(&rs.device, &view, wgpu::FilterMode::Linear);
    Target { renderer, resources, scene: vello_gpu::Scene::new(size.0, size.1), view, id, size }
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
