#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

// the `json!` of a saved shape has more fields than the default limit takes
#![recursion_limit = "256"]

mod app;
mod area;
mod arrange;
mod bindings;
mod book;
mod boxtext;
mod canvas;
mod chart;
mod clip;
mod closed;
mod convert;
mod copy;
mod crop;
mod dnd;
mod doc;
mod draw;
mod editor;
mod elbow;
mod embed;
mod eraser;
mod eyedrop;
mod excalidraw;
mod files;
mod flowchart;
mod fonts;
mod format;
mod frames;
mod geom;
mod history;
mod input;
mod keys;
mod insert;
mod label;
mod library;
mod laser;
mod lasso;
mod link;
mod links;
mod menu;
mod mermaid;
mod mode;
mod minimap;
mod note;
mod overlay;
mod panel;
mod picture;
mod play;
mod png;
mod recognise;
mod pointing;
mod saver;
mod search;
mod select;
mod shapes;
mod sketch;
mod snap;
mod store;
mod svg;
mod tabs;
mod text;
mod theme;
mod tool_extra;
mod tools;
mod ui;
mod vector;
mod holds;
mod view;

use eframe::egui;

fn message(text: String) {
    rfd::MessageDialog::new().set_level(rfd::MessageLevel::Error).set_title("rsdraw").set_description(text).show();
}

/// Ask for the card's own buffer limits, so compute `vello`'s buffers have room to grow.
fn device(adapter: &eframe::wgpu::Adapter) -> eframe::wgpu::DeviceDescriptor<'static> {
    let card = adapter.limits();
    eframe::wgpu::DeviceDescriptor {
        label: Some("rsdraw device"),
        required_limits: eframe::wgpu::Limits {
            // as egui asks: large enough for a 4K+ window
            max_texture_dimension_2d: 8192,
            max_buffer_size: card.max_buffer_size,
            max_storage_buffer_binding_size: card.max_storage_buffer_binding_size,
            ..Default::default()
        },
        ..Default::default()
    }
}

fn main() -> eframe::Result {
    std::panic::set_hook(Box::new(|p| {
        // a panic that is caught, or on a picture thread, leaves the app running
        if picture::catching() || std::thread::current().name() == Some(picture::THREAD) {
            picture::note_crash(p.to_string());
        } else {
            message(format!("rsdraw crashed.\n\n{p}"));
        }
    }));
    let mut wgpu_cfg = eframe::egui_wgpu::WgpuConfiguration::default();
    if let eframe::egui_wgpu::WgpuSetup::CreateNew(c) = &mut wgpu_cfg.wgpu_setup {
        c.instance_descriptor.backends = eframe::wgpu::Backends::DX12;
        c.device_descriptor = std::sync::Arc::new(device);
    }
    // window and taskbar icon: ready pixels, nothing to decode at start
    let icon = egui::IconData { rgba: include_bytes!("../assets/icon128.rgba").to_vec(), width: 128, height: 128 };
    let viewport = egui::ViewportBuilder::default()
        .with_title("rsdraw")
        .with_inner_size([1280.0, 800.0])
        .with_icon(icon)
        // `dnd` has its own drop target
        .with_drag_and_drop(false);
    let opts = eframe::NativeOptions { viewport, wgpu_options: wgpu_cfg, ..Default::default() };
    let result = eframe::run_native("rsdraw", opts, Box::new(|cc| Ok(Box::new(app::App::new(cc)))));
    if let Err(e) = &result {
        message(format!("rsdraw could not start. It needs a DirectX 12 graphics card.\n\n{e}"));
    }
    result
}
