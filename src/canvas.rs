//! Compute `vello` (buffers grow as needed; `vello_gpu` when they cannot) draws into a texture
//! that egui shows.

use std::sync::Arc;
use std::time::Instant;

use eframe::{egui, egui_wgpu::RenderState, wgpu};
use vello_common::kurbo::{Affine, BezPath, Rect, Stroke};
use vello::OverflowState;
use vello_common::peniko::Color;

use crate::bench::Sample;
use crate::doc::{self, Document};
use crate::sketch;
use crate::theme::{self, Role};
use crate::view::grid_lines;
use crate::shapes::{elements, is_simple, visible, Content, Element, Item, Load, Paint, Rgb};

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
    /// Colours are mapped for a dark canvas.
    dark: bool,
    last: Option<(Affine, Content, bool)>,
    /// Compute `vello`: built on first use (compiles shaders).
    vello: Option<vello::Renderer>,
    frame: vello::Scene,
    /// The drawing's elements that `elements` were built from, to rebuild only what changed.
    sources: Vec<Arc<doc::Element>>,
    /// What is drawn, built once per content.
    elements: Vec<Element>,
    loaded: Option<Content>,
    /// Each element encoded once, full and simple form.
    pieces: Vec<[Option<vello::Scene>; 2]>,
    /// Times of the last drawn frame (`interval` is left at 0).
    pub times: Sample,
    /// View and content that compute `vello` cannot draw even with grown buffers.
    stuck: Option<(Affine, Content)>,
    /// The last frame was drawn with `vello_gpu` for that reason.
    pub fallback: bool,
    /// Size of compute `vello`'s bump buffers, as last reported.
    buffer_bytes: u64,
}

impl Canvas {
    /// Draw if anything changed. `drawing` and the shape being dragged out are shown when
    /// `content` is the drawing.
    /// `grid`: pixels per screen point if the background grid is shown.
    /// `dark`: draw for a dark canvas.
    /// `bench`: draw every frame and time the GPU (it stalls the frame). No `vello_gpu` fallback,
    /// so the benchmark shows what compute `vello` alone does.
    /// `clear`: wipe the canvas first, so a frame that is not drawn shows as blank.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(&mut self, rs: &RenderState, size: (u16, u16), view: Affine, content: Content, drawing: &Document, draft: Option<&Arc<doc::Element>>, grid: Option<f64>, dark: bool, bench: bool, clear: bool) -> Option<egui::TextureId> {
        if self.dark != dark {
            self.dark = dark;
            // encoded pieces hold the old colours
            self.pieces.iter_mut().for_each(|p| *p = Default::default());
            self.last = None;
        }
        if self.target.as_ref().map_or(true, |t| t.size != size) {
            if let Some(old) = self.target.take() {
                rs.renderer.write().free_texture(&old.id);
            }
            self.target = Some(new_target(rs, size));
            // a new texture is black, and stays so if the first frame does not fit
            self.clear(rs);
            self.last = None;
        }
        let id = self.target.as_ref()?.id;
        // what the GPU says about earlier frames; never waits
        let report = self.vello.as_mut().and_then(|r| r.poll_overflow(&rs.device));
        let mut redraw = false;
        let (mut grew, mut failed, mut stuck) = (0, 0, false);
        if let Some(report) = report {
            self.buffer_bytes = report.bytes;
            failed = report.failed;
            match report.state {
                OverflowState::Fit => {}
                OverflowState::Grew => {
                    grew = 1;
                    redraw = true;
                }
                OverflowState::Stuck => {
                    stuck = true;
                    if let Some((drawn_view, drawn, _)) = self.last {
                        self.stuck = Some((drawn_view, drawn));
                        redraw = !bench;
                    }
                }
            }
        }
        if !bench && !redraw && self.last == Some((view, content, grid.is_some())) {
            return Some(id);
        }
        self.fallback = !bench && self.stuck.is_some_and(|(at, what)| what == content && near(at, view, size));
        if clear {
            self.clear(rs);
        }
        if self.loaded != Some(content) {
            let was_drawing = self.loaded.is_some_and(|c| c.load == Load::Drawing);
            if content.load != Load::Drawing || !was_drawing {
                self.elements = elements(content);
                self.sources.clear();
                self.pieces = std::iter::repeat_with(Default::default).take(self.elements.len()).collect();
            }
            if content.load == Load::Drawing {
                self.follow(drawing, draft);
            }
            self.loaded = Some(content);
        }
        let lines = grid.and_then(|ppp| grid_lines(view, size.0.into(), size.1.into(), ppp).map(|path| (path, ppp)));
        self.times = if self.fallback { self.draw_gpu(rs, view, lines) } else { self.draw_vello(rs, view, lines) };
        self.times.grew = grew;
        self.times.failed = failed;
        self.times.stuck = stuck;
        self.times.buffer_bytes = self.buffer_bytes;
        if bench {
            let start = Instant::now();
            finish(rs);
            self.times.gpu = millis(start);
        }
        self.last = Some((view, content, grid.is_some()));
        Some(id)
    }

    /// Bring `elements` in line with the drawing. An element never changes in place, so one
    /// that is still the same allocation keeps what was built for it.
    fn follow(&mut self, drawing: &Document, draft: Option<&Arc<doc::Element>>) {
        let mut n = 0;
        for source in drawing.elements.iter().chain(draft) {
            if !self.sources.get(n).is_some_and(|old| Arc::ptr_eq(old, source)) {
                let element = sketch::element(source);
                if n < self.sources.len() {
                    self.sources[n] = source.clone();
                    self.elements[n] = element;
                    self.pieces[n] = Default::default();
                } else {
                    self.sources.push(source.clone());
                    self.elements.push(element);
                    self.pieces.push(Default::default());
                }
            }
            n += 1;
        }
        self.sources.truncate(n);
        self.elements.truncate(n);
        self.pieces.truncate(n);
    }

    /// Whether an overflow answer is still on its way, so another frame is needed to read it.
    pub fn pending(&self) -> bool {
        self.vello.as_ref().is_some_and(|r| r.overflow_pending())
    }

    /// Number of elements in the drawing.
    pub fn total(&self) -> usize {
        self.elements.len()
    }

    /// The box around the drawing, for zoom to fit.
    pub fn bounds(&self) -> Option<Rect> {
        self.elements.iter().map(|e| e.bounds()).reduce(|all, r| all.union(r))
    }

    /// Forget grown buffers, so the next benchmark case starts from the defaults.
    pub fn reset_growth(&mut self) {
        if let Some(renderer) = self.vello.as_mut() {
            renderer.reset_growth();
        }
        self.stuck = None;
        self.buffer_bytes = 0;
        self.last = None;
    }

    fn clear(&self, rs: &RenderState) {
        let Some(t) = self.target.as_ref() else { return };
        let (width, height) = (u32::from(t.size.0), u32::from(t.size.1));
        let [r, g, b] = theme::background(self.dark);
        let fill = [r, g, b, 255].repeat(width as usize * height as usize);
        rs.queue.write_texture(
            t.texture.as_image_copy(),
            &fill,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(width * 4), rows_per_image: None },
            t.texture.size(),
        );
    }

    fn draw_gpu(&mut self, rs: &RenderState, view: Affine, lines: Option<(BezPath, f64)>) -> Sample {
        let Some(t) = self.target.as_mut() else { return Sample::default() };
        let start = Instant::now();
        let shown = visible(&self.elements, view, t.size.0.into(), t.size.1.into());
        let culled = Instant::now();
        let simple = is_simple(view);
        build(&mut t.scene, self.dark, view, lines, shown.iter().map(|&i| (&self.elements[i], simple)));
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

    fn draw_vello(&mut self, rs: &RenderState, view: Affine, lines: Option<(BezPath, f64)>) -> Sample {
        let Some(t) = self.target.as_ref() else { return Sample::default() };
        let dark = self.dark;
        let renderer = self.vello.get_or_insert_with(|| {
            let options = vello::RendererOptions { antialiasing_support: vello::AaSupport::area_only(), ..Default::default() };
            vello::Renderer::new(&rs.device, options).unwrap_or_else(|e| panic!("vello could not start: {e}"))
        });
        let start = Instant::now();
        self.frame.reset();
        let shown = visible(&self.elements, view, t.size.0.into(), t.size.1.into());
        let culled = Instant::now();
        let simple = is_simple(view);
        let area = view.inverse().transform_rect_bbox(Rect::new(0.0, 0.0, t.size.0.into(), t.size.1.into()));
        if let Some((path, width)) = &lines {
            self.frame.stroke(&Stroke::new(*width), Affine::IDENTITY, color(theme::grid(dark)), None, path);
        }
        for &i in &shown {
            let at = self.elements[i].transform(view);
            // a huge element reaching past the view is cut down and encoded anew for this view
            if let Some(cut) = self.elements[i].clipped(area) {
                encode(&mut self.frame, at, &cut, self.elements[i].alpha, dark);
                continue;
            }
            let (items, alpha) = (self.elements[i].items(simple), self.elements[i].alpha);
            let piece = self.pieces[i][usize::from(simple)].get_or_insert_with(|| {
                let mut scene = vello::Scene::new();
                encode(&mut scene, Affine::IDENTITY, items, alpha, dark);
                scene
            });
            self.frame.append(piece, Some(at));
        }
        let built = Instant::now();
        let params = vello::RenderParams {
            base_color: color(theme::background(dark)),
            width: t.size.0.into(),
            height: t.size.1.into(),
            antialiasing_method: vello::AaConfig::Area,
        };
        let done = renderer.render_tracked(&rs.device, &rs.queue, &self.frame, &t.view, &params);
        if let Err(e) = done {
            panic!("render failed: {e}");
        }
        Sample { cull: (culled - start).as_secs_f32() * 1000.0, scene: (built - culled).as_secs_f32() * 1000.0, render: millis(built), shown: shown.len(), ..Default::default() }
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

/// Same zoom and panned at most half a canvas: what is in view is much the same, so a view that
/// could not be drawn is not tried again. Retrying on every pan step would freeze the picture.
fn near(a: Affine, b: Affine, size: (u16, u16)) -> bool {
    let (a, b) = (a.as_coeffs(), b.as_coeffs());
    a[0] == b[0] && (a[4] - b[4]).abs() <= f64::from(size.0) / 2.0 && (a[5] - b[5]).abs() <= f64::from(size.1) / 2.0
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

/// The colour to draw an item with.
fn paint(item: &Item, alpha: f32, dark: bool) -> Color {
    let role = match item.paint {
        Paint::Fill => Role::Fill,
        Paint::Stroke(_) | Paint::Solid => Role::Stroke,
    };
    color(theme::shown(item.color, role, dark)).multiply_alpha(alpha)
}

fn encode(scene: &mut vello::Scene, view: Affine, items: &[Item], alpha: f32, dark: bool) {
    for item in items {
        match item.paint {
            Paint::Fill | Paint::Solid => scene.fill(vello::peniko::Fill::NonZero, view, paint(item, alpha, dark), None, &item.path),
            Paint::Stroke(width) => scene.stroke(&Stroke::new(width), view, paint(item, alpha, dark), None, &item.path),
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
fn build<'a>(scene: &mut vello_gpu::Scene, dark: bool, view: Affine, lines: Option<(BezPath, f64)>, elements: impl Iterator<Item = (&'a Element, bool)>) {
    scene.reset();
    scene.set_transform(Affine::IDENTITY);
    scene.set_paint(color(theme::background(dark)));
    scene.fill_rect(&Rect::new(0.0, 0.0, 8192.0, 8192.0));
    if let Some((path, width)) = lines {
        scene.set_paint(color(theme::grid(dark)));
        scene.set_stroke(Stroke::new(width));
        scene.stroke_path(&path);
    }
    for (element, simple) in elements {
        scene.set_transform(element.transform(view));
        for item in element.items(simple) {
            scene.set_paint(paint(item, element.alpha, dark));
            match item.paint {
                Paint::Fill | Paint::Solid => scene.fill_path(&item.path),
                Paint::Stroke(width) => {
                    scene.set_stroke(Stroke::new(width));
                    scene.stroke_path(&item.path);
                }
            }
        }
    }
}
