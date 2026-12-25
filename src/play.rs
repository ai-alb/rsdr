//! Animated pictures on the canvas. Each has one texture that the renderer copies into its
//! atlas again whenever the frame changes, so the atlas does not fill up with old frames.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::{egui_wgpu::RenderState, wgpu};
use vello::peniko::{Blob, ImageAlphaType, ImageData, ImageFormat};

use crate::picture::film::Film;
use crate::picture::Pixels;

/// A decoded copy as the canvas keeps it.
#[derive(Clone)]
pub enum Decoded {
    Still(ImageData),
    Moving(Arc<Film>),
}

pub fn keep(p: Pixels) -> Decoded {
    match p.film {
        Some(film) => Decoded::Moving(Arc::new(film)),
        None => Decoded::Still(ImageData { data: Blob::from(p.rgba), format: ImageFormat::Rgba8, alpha_type: ImageAlphaType::Alpha, width: p.width, height: p.height }),
    }
}

struct Player {
    film: Arc<Film>,
    texture: wgpu::Texture,
    image: ImageData,
    /// The frame in the texture.
    frame: Option<usize>,
    since: Instant,
}

/// The animations in view, by picture id.
#[derive(Default)]
pub struct Players {
    held: HashMap<u64, Player>,
    /// When the next frame of any of them is due.
    due: Option<Instant>,
}

impl Players {
    /// Forget when frames are due: the frame about to be drawn says it anew.
    pub fn begin(&mut self) {
        self.due = None;
    }

    /// How long until a picture changes.
    pub fn wait(&self) -> Option<Duration> {
        self.due.map(|due| due.saturating_duration_since(Instant::now()))
    }

    /// The image to draw for picture `id` now.
    pub fn image(&mut self, rs: &RenderState, renderer: &mut vello::Renderer, id: u64, film: &Arc<Film>) -> ImageData {
        let now = Instant::now();
        // another size of the same animation goes on from where this one is
        let mut since = now;
        if self.held.get(&id).is_some_and(|p| !Arc::ptr_eq(&p.film, film)) {
            if let Some(old) = self.held.remove(&id) {
                since = old.since;
                renderer.unregister_texture(old.image);
            }
        }
        let player = self.held.entry(id).or_insert_with(|| {
            let texture = rs.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("animation"),
                size: wgpu::Extent3d { width: film.width, height: film.height, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            let image = renderer.register_texture(texture.clone());
            Player { film: film.clone(), texture, image, frame: None, since }
        });
        let (at, wait) = player.film.at(u64::try_from(now.duration_since(player.since).as_millis()).unwrap_or(u64::MAX));
        if player.frame != Some(at) {
            if let Some(pixels) = player.film.frames.get(at) {
                rs.queue.write_texture(
                    player.texture.as_image_copy(),
                    pixels,
                    wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(player.film.width * 4), rows_per_image: None },
                    player.texture.size(),
                );
                renderer.mark_override_image_dirty(&player.image);
                player.frame = Some(at);
            }
        }
        if let Some(wait) = wait {
            let due = now + Duration::from_millis(wait);
            self.due = Some(self.due.map_or(due, |d| d.min(due)));
        }
        player.image.clone()
    }

    /// Let go of the animations that are not in view.
    pub fn keep_only(&mut self, renderer: &mut vello::Renderer, shown: &HashMap<u64, u32>) {
        let gone: Vec<u64> = self.held.keys().filter(|id| !shown.contains_key(*id)).copied().collect();
        for id in gone {
            if let Some(old) = self.held.remove(&id) {
                renderer.unregister_texture(old.image);
            }
        }
    }
}
