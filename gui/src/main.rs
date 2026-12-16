//! `steelmc`: the app's window.

use eframe::egui::ViewportBuilder;
use std::process::ExitCode;

fn main() -> ExitCode {
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_title("SteelMC")
            .with_app_id("net.local.steelmc")
            .with_inner_size([1285.0, 944.0])
            .with_min_inner_size([1100.0, 800.0]),
        ..Default::default()
    };
    let opened = eframe::run_native(
        "SteelMC",
        options,
        Box::new(|cc| Ok(Box::new(steelmc_app::App::new(&cc.egui_ctx, steelmc_app::Devices::real())))),
    );
    match opened {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("steelmc: can't open the window: {why}");
            ExitCode::FAILURE
        }
    }
}
