//! Headless: draws the benchmark's test scenes with compute `vello` and prints its GPU buffer counters.
//! A frame with `failed` != 0 is blank. Counters of stages after the first failed one can be too low.

#[allow(dead_code)]
#[path = "../../src/shapes.rs"]
mod shapes;

use std::io::Write;

use shapes::{elements, is_simple, visible, Content, Load, Paint};
use vello::kurbo::{Affine, Stroke};
use vello::low_level::DebugLayers;
use vello::peniko::{Color, Fill};

const SIZE: (u32, u32) = (3840, 2160);
/// Buffer capacities hard-coded in `vello_encoding` 0.12.1, in entries.
const BIN_DATA: u32 = 1 << 18;
const CAP: u32 = 1 << 21;
const PTCL: u32 = 1 << 23;

#[allow(deprecated)]
fn main() {
    let instance = wgpu::Instance::default();
    let adapter = pollster::block_on(instance.request_adapter(&Default::default())).expect("no adapter");
    println!("adapter: {:?}", adapter.get_info());
    let (device, queue) = pollster::block_on(adapter.request_device(&Default::default())).expect("no device");
    let options = vello::RendererOptions { antialiasing_support: vello::AaSupport::area_only(), ..Default::default() };
    let mut renderer = vello::Renderer::new(&device, options).expect("vello");
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("canvas"),
        size: wgpu::Extent3d { width: SIZE.0, height: SIZE.1, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = texture.create_view(&Default::default());

    let mut cases = Vec::new();
    for count in [5_000, 10_000, 20_000, 50_000] {
        for zoom in [0.1, 0.25, 1.1] {
            cases.push((Load::Grid, count, zoom));
        }
    }
    for count in [10_000, 50_000, 100_000, 200_000, 500_000] {
        for zoom in [1.0, 8.0] {
            cases.push((Load::Huge, count, zoom));
        }
    }

    println!("values = percent of capacity; over 100 overflows");
    println!("load  count  zoom  shown failed |  binning   lines    tile seg_cnt segment    ptcl   blend");
    for (load, count, zoom) in cases {
        let all = elements(Content { load, count, heavy: true });
        let transform = Affine::scale(zoom);
        let shown = visible(&all, transform, SIZE.0.into(), SIZE.1.into());
        let simple = is_simple(transform);
        let mut scene = vello::Scene::new();
        for &i in &shown {
            for item in all[i].items(simple) {
                let color = Color::from_rgb8(item.color[0], item.color[1], item.color[2]);
                match item.paint {
                    Paint::Fill => scene.fill(Fill::NonZero, transform, color, None, &item.path),
                    Paint::Stroke(width) => scene.stroke(&Stroke::new(width), transform, color, None, &item.path),
                }
            }
        }
        let params = vello::RenderParams {
            base_color: Color::from_rgb8(255, 255, 255),
            width: SIZE.0,
            height: SIZE.1,
            antialiasing_method: vello::AaConfig::Area,
        };
        let name = if load == Load::Grid { "grid" } else { "path" };
        print!("{name} {count:>6} {zoom:>5} {:>6} ", shown.len());
        std::io::stdout().flush().ok();
        let job = renderer.render_to_texture_async(&device, &queue, &scene, &view, &params, DebugLayers::none());
        let bump = vello::util::block_on_wgpu(&device, job).expect("render").expect("no counters");
        let pct = |used: u32, cap: u32| f64::from(used) * 100.0 / f64::from(cap);
        println!(
            "{:>#6x} | {:>8.1} {:>7.1} {:>7.1} {:>7.1} {:>7.1} {:>7.1} {:>7.1}",
            bump.failed,
            pct(bump.binning, BIN_DATA),
            pct(bump.lines, CAP),
            pct(bump.tile, CAP),
            pct(bump.seg_counts, CAP),
            pct(bump.segments, CAP),
            pct(bump.ptcl, PTCL),
            pct(bump.blend, 1 << 20),
        );
    }
    println!("failed bits: 1 binning, 2 tile alloc, 4 flatten (lines), 8 path count, 0x10 coarse");
}
