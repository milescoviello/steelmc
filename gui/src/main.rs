//! `steelmc`: the app's window.

use eframe::egui::ViewportBuilder;

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_title("SteelMC")
            .with_app_id("net.local.steelmc")
            .with_inner_size([1285.0, 944.0])
            .with_min_inner_size([1100.0, 800.0]),
        ..Default::default()
    };
    eframe::run_native(
        "SteelMC",
        options,
        Box::new(|cc| Ok(Box::new(steelmc_app::App::new(&cc.egui_ctx, steelmc_app::Devices::real())))),
    )
}
