#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod bench;
mod canvas;
mod shapes;

use eframe::egui;

fn message(text: String) {
    rfd::MessageDialog::new().set_level(rfd::MessageLevel::Error).set_title("rsdraw").set_description(text).show();
}

fn main() -> eframe::Result {
    std::panic::set_hook(Box::new(|p| message(format!("rsdraw crashed.\n\n{p}"))));
    let mut wgpu_cfg = eframe::egui_wgpu::WgpuConfiguration::default();
    if let eframe::egui_wgpu::WgpuSetup::CreateNew(c) = &mut wgpu_cfg.wgpu_setup {
        c.instance_descriptor.backends = eframe::wgpu::Backends::DX12;
    }
    let viewport = egui::ViewportBuilder::default().with_title("rsdraw").with_inner_size([1280.0, 800.0]);
    let opts = eframe::NativeOptions { viewport, wgpu_options: wgpu_cfg, ..Default::default() };
    let result = eframe::run_native("rsdraw", opts, Box::new(|cc| Ok(Box::new(app::App::new(cc)))));
    if let Err(e) = &result {
        message(format!("rsdraw could not start. It needs a DirectX 12 graphics card.\n\n{e}"));
    }
    result
}
