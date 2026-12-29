mod app;
mod discord_rpc;
mod theme;

use app::LeptonApp;
use eframe::egui;
use std::sync::Arc;

/// Embedded transparent-corner Lepton Launcher icon PNG.
pub const APP_ICON_PNG: &[u8] = include_bytes!("../../../assets/icon.png");

fn load_window_icon() -> Option<Arc<egui::IconData>> {
    let img = image::load_from_memory(APP_ICON_PNG).ok()?.into_rgba8();
    let (width, height) = img.dimensions();
    Some(Arc::new(egui::IconData {
        rgba: img.into_raw(),
        width,
        height,
    }))
}

fn main() -> eframe::Result<()> {
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Lepton Launcher")
        .with_inner_size([1080.0, 680.0])
        .with_min_inner_size([860.0, 560.0]);

    if let Some(icon) = load_window_icon() {
        viewport = viewport.with_icon(icon);
    }

    let options = eframe::NativeOptions {
        viewport,
        centered: true,
        ..Default::default()
    };

    eframe::run_native(
        "Lepton Launcher",
        options,
        Box::new(|cc| {
            theme::apply_modern_theme(&cc.egui_ctx);
            Ok(Box::new(LeptonApp::new(&cc.egui_ctx)))
        }),
    )
}
