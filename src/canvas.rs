//! Compute `vello` (buffers grow as needed; `vello_gpu` when they cannot) draws into a texture
//! that egui shows.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

use eframe::{egui, egui_wgpu::RenderState, wgpu};
use vello_common::kurbo::{Affine, BezPath, Rect, Stroke};
use vello::OverflowState;
use vello_common::peniko::Color;
use vello::peniko::ImageBrush;

use crate::doc::{self, Document};
use crate::picture::{self, Copies};
use crate::play::{self, Decoded, Players};
use crate::sketch;
use crate::theme;
use crate::view::grid_lines;
use crate::shapes::{visible, Element, Item, Paint, Rgb};

struct Target {
    texture: wgpu::Texture,
    renderer: vello_gpu::Renderer,
    resources: vello_gpu::Resources,
    scene: vello_gpu::Scene,
    view: wgpu::TextureView,
    id: egui::TextureId,
    size: (u16, u16),
}

/// The box drawn where a picture is not ready, or cannot be drawn by the fallback renderer.
const WAITING: Rgb = [128, 128, 128];

/// See `Canvas::settle`.
const SETTLE: u8 = 3;

fn unit() -> Rect {
    Rect::new(0.0, 0.0, 1.0, 1.0)
}

/// The last drawn frame, for the menu.
#[derive(Clone, Copy, Default)]
pub struct Times {
    /// Shapes on screen.
    pub shown: usize,
    /// CPU time spent on the canvas, in milliseconds.
    pub cpu: f32,
}

#[derive(Default)]
pub struct Canvas {
    target: Option<Target>,
    /// Colours are mapped for a dark canvas.
    dark: bool,
    /// The canvas colour of the last drawn frame.
    paper: [u8; 3],
    /// View, drawing revision and grid of the last drawn frame.
    last: Option<(Affine, usize, bool)>,
    /// Compute `vello`: built on first use (compiles shaders).
    vello: Option<vello::Renderer>,
    frame: vello::Scene,
    /// The drawing's elements that `elements` were built from, to rebuild only what changed.
    sources: Vec<Arc<doc::Element>>,
    /// What is drawn.
    elements: Vec<Element>,
    /// The drawing revision that `elements` show.
    loaded: Option<usize>,
    /// Each element encoded once.
    pieces: Vec<Option<vello::Scene>>,
    pub times: Times,
    /// View and drawing revision that compute `vello` cannot draw even with grown buffers.
    stuck: Option<(Affine, usize)>,
    /// The last frame was drawn with `vello_gpu` for that reason.
    pub fallback: bool,
    /// Decoded pictures.
    pub pictures: Copies<Decoded>,
    /// The animations among those in view.
    players: Players,
    /// The pictures drawn in the last frame and the side asked of each.
    drawn: HashMap<u64, u32>,
    /// Frames still to draw after the pictures changed. The atlas frees an old copy only after
    /// some frames without it, and until then a new one may not fit.
    settle: u8,
}

impl Canvas {
    /// Draw if anything changed: the drawing and the shape being dragged out. `revision` goes
    /// up with every change to them.
    /// `grid`: pixels per screen point if the background grid is shown.
    /// `dark`: draw for a dark canvas.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(&mut self, rs: &RenderState, size: (u16, u16), view: Affine, revision: usize, drawing: &Document, draft: Option<&Arc<doc::Element>>, grid: Option<f64>, dark: bool) -> Option<egui::TextureId> {
        if self.dark != dark || self.paper != theme::background(dark) {
            self.dark = dark;
            self.paper = theme::background(dark);
            // encoded pieces hold the old colours
            self.pieces.iter_mut().for_each(|p| *p = None);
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
        if let Some(state) = report {
            match state {
                OverflowState::Fit => {}
                OverflowState::Grew => redraw = true,
                OverflowState::Stuck => {
                    if let Some((drawn_view, drawn, _)) = self.last {
                        self.stuck = Some((drawn_view, drawn));
                        redraw = true;
                    }
                }
            }
        }
        if self.settle > 0 {
            self.settle -= 1;
            redraw = true;
        }
        if self.pictures.poll(play::keep) {
            self.settle = SETTLE;
            redraw = true;
        }
        // the next frame of an animation is due
        redraw |= self.players.wait().is_some_and(|wait| wait.is_zero());
        if !redraw && self.last == Some((view, revision, grid.is_some())) {
            return Some(id);
        }
        self.fallback = self.stuck.is_some_and(|(at, what)| what == revision && near(at, view, size));
        if self.loaded != Some(revision) {
            self.follow(drawing, draft);
            self.loaded = Some(revision);
        }
        let lines = grid.and_then(|ppp| grid_lines(view, size.0.into(), size.1.into(), ppp).map(|path| (path, ppp)));
        self.times = if self.fallback { self.draw_gpu(rs, view, lines) } else { self.draw_vello(rs, view, lines) };
        self.last = Some((view, revision, grid.is_some()));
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
                    self.pieces[n] = None;
                } else {
                    self.sources.push(source.clone());
                    self.elements.push(element);
                    self.pieces.push(None);
                }
            }
            n += 1;
        }
        self.sources.truncate(n);
        self.elements.truncate(n);
        self.pieces.truncate(n);
        // copies of pictures that left the drawing stay until `trim` wants the memory, so that
        // another tab, or undo, does not decode them again
    }

    /// Whether another frame is needed: an overflow answer is still on its way, or the
    /// pictures changed a moment ago.
    pub fn pending(&self) -> bool {
        self.settle > 0 || self.vello.as_ref().is_some_and(|r| r.overflow_pending())
    }

    /// How long until an animation in view changes.
    pub fn wait(&self) -> Option<std::time::Duration> {
        self.players.wait()
    }

    /// Number of elements in the drawing.
    pub fn total(&self) -> usize {
        self.elements.len()
    }

    /// The box around the drawing, for zoom to fit.
    pub fn bounds(&self) -> Option<Rect> {
        self.elements.iter().map(|e| e.bounds()).reduce(|all, r| all.union(r))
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

    fn draw_gpu(&mut self, rs: &RenderState, view: Affine, lines: Option<(BezPath, f64)>) -> Times {
        // pictures are grey boxes here: nothing moves
        self.players.begin();
        let Some(t) = self.target.as_mut() else { return Times::default() };
        let start = Instant::now();
        let shown = visible(&self.elements, view, t.size.0.into(), t.size.1.into());
        let cuts = crate::frames::cuts(&self.sources);
        build(&mut t.scene, self.dark, view, lines, shown.iter().map(|&i| (cuts(&self.sources[i]), &self.elements[i])));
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
        Times { shown: shown.len(), cpu: millis(start) }
    }

    fn draw_vello(&mut self, rs: &RenderState, view: Affine, lines: Option<(BezPath, f64)>) -> Times {
        let Some(t) = self.target.as_ref() else { return Times::default() };
        let dark = self.dark;
        let renderer = self.vello.get_or_insert_with(|| {
            let options = vello::RendererOptions { antialiasing_support: vello::AaSupport::area_only(), ..Default::default() };
            vello::Renderer::new(&rs.device, options).unwrap_or_else(|e| panic!("vello could not start: {e}"))
        });
        let start = Instant::now();
        self.frame.reset();
        let shown = visible(&self.elements, view, t.size.0.into(), t.size.1.into());
        let area = view.inverse().transform_rect_bbox(Rect::new(0.0, 0.0, t.size.0.into(), t.size.1.into()));
        if let Some((path, width)) = &lines {
            self.frame.stroke(&Stroke::new(*width), Affine::IDENTITY, color(theme::grid(dark)), None, path);
        }
        let pictures: Vec<_> = shown
            .iter()
            .filter_map(|&i| {
                let element = &self.elements[i];
                let (picture, frame) = element.picture.as_ref()?;
                let [a, b, c, d, ..] = (element.transform(view) * *frame).as_coeffs();
                Some((picture.clone(), a.hypot(b).max(c.hypot(d))))
            })
            .collect();
        let sides = self.pictures.sides(&pictures);
        self.players.begin();
        self.players.keep_only(renderer, &sides);
        let cuts = crate::frames::cuts(&self.sources);
        for &i in &shown {
            let at = self.elements[i].transform(view);
            let cut = cuts(&self.sources[i]);
            if let Some(path) = &cut {
                self.frame.push_clip_layer(vello::peniko::Fill::NonZero, view, path);
            }
            'one: {
            if let Some((picture, frame)) = &self.elements[i].picture {
                match self.pictures.get(picture, sides[&picture.id]) {
                    Some(copy) => {
                        let image = match copy {
                            Decoded::Still(image) => image,
                            Decoded::Moving(film) => self.players.image(rs, renderer, picture.id, &film),
                        };
                        let (wide, high) = (f64::from(image.width), f64::from(image.height));
                        let pixels = Affine::scale_non_uniform(1.0 / wide, 1.0 / high);
                        let brush = ImageBrush::new(image).multiply_alpha(self.elements[i].alpha);
                        let w = self.elements[i].window;
                        let part = vello_common::kurbo::Rect::new(w.x0 * wide, w.y0 * high, w.x1 * wide, w.y1 * high);
                        self.frame.fill(vello::peniko::Fill::NonZero, at * *frame * pixels, brush.as_ref(), None, &part);
                    }
                    None => self.frame.fill(vello::peniko::Fill::NonZero, at * *frame, color(WAITING), None, &self.elements[i].window),
                }
                break 'one;
            }
            // a huge element reaching past the view is cut down and encoded anew for this view
            if let Some(cut) = self.elements[i].clipped(area) {
                encode(&mut self.frame, at, &cut, self.elements[i].alpha, dark);
                break 'one;
            }
            let (items, alpha) = (self.elements[i].items(), self.elements[i].alpha);
            let piece = self.pieces[i].get_or_insert_with(|| {
                let mut scene = vello::Scene::new();
                encode(&mut scene, Affine::IDENTITY, items, alpha, dark);
                scene
            });
            self.frame.append(piece, Some(at));
            }
            if cut.is_some() {
                self.frame.pop_layer();
            }
        }
        let params = vello::RenderParams {
            base_color: color(theme::background(dark)),
            width: t.size.0.into(),
            height: t.size.1.into(),
            antialiasing_method: vello::AaConfig::Area,
        };
        if sides != self.drawn {
            self.settle = if sides.is_empty() { 0 } else { SETTLE };
        }
        // after those on screen have had their turn
        self.pictures.ahead(self.elements.iter().filter_map(|e| e.picture.as_ref().map(|(picture, _)| picture)));
        self.pictures.trim(&sides, picture::MOST_HELD);
        self.drawn = sides;
        let done = renderer.render_tracked(&rs.device, &rs.queue, &self.frame, &t.view, &params);
        if let Err(e) = done {
            panic!("render failed: {e}");
        }
        Times { shown: shown.len(), cpu: millis(start) }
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

fn color(c: Rgb) -> Color {
    Color::from_rgb8(c[0], c[1], c[2])
}

/// The colour to draw an item with.
fn paint(item: &Item, alpha: f32, dark: bool) -> Color {
    color(theme::shown(item.color, item.paint.role(), dark)).multiply_alpha(alpha)
}

fn encode(scene: &mut vello::Scene, view: Affine, items: &[Item], alpha: f32, dark: bool) {
    for item in items {
        match item.paint {
            Paint::Fill | Paint::Solid | Paint::Paper | Paint::Shade | Paint::Label(_) => scene.fill(vello::peniko::Fill::NonZero, view, paint(item, alpha, dark), None, &item.path),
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
fn build<'a>(scene: &mut vello_gpu::Scene, dark: bool, view: Affine, lines: Option<(BezPath, f64)>, elements: impl Iterator<Item = (Option<BezPath>, &'a Element)>) {
    scene.reset();
    scene.set_transform(Affine::IDENTITY);
    scene.set_paint(color(theme::background(dark)));
    scene.fill_rect(&Rect::new(0.0, 0.0, 8192.0, 8192.0));
    if let Some((path, width)) = lines {
        scene.set_paint(color(theme::grid(dark)));
        scene.set_stroke(Stroke::new(width));
        scene.stroke_path(&path);
    }
    for (cut, element) in elements {
        if let Some(path) = &cut {
            scene.set_transform(view);
            scene.push_clip_layer(path);
        }
        scene.set_transform(element.transform(view));
        if let Some((_, frame)) = &element.picture {
            scene.set_transform(element.transform(view) * *frame);
            scene.set_paint(color(WAITING));
            scene.fill_rect(&unit());
        }
        for item in element.items() {
            scene.set_paint(paint(item, element.alpha, dark));
            match item.paint {
                Paint::Fill | Paint::Solid | Paint::Paper | Paint::Shade | Paint::Label(_) => scene.fill_path(&item.path),
                Paint::Stroke(width) => {
                    scene.set_stroke(Stroke::new(width));
                    scene.stroke_path(&item.path);
                }
            }
        }
        if cut.is_some() {
            scene.pop_layer();
        }
    }
}
