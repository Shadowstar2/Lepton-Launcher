mod app;
mod theme;

use app::LeptonApp;
use eframe::egui;

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Lepton Launcher")
            .with_inner_size([920.0, 620.0])
            .with_min_inner_size([760.0, 520.0]),
        ..Default::default()
    };

    eframe::run_native(
        "Lepton Launcher",
        options,
        Box::new(|cc| {
            theme::apply_dark_theme(&cc.egui_ctx);
            Ok(Box::new(LeptonApp::new()))
        }),
    )
}
