mod ai;
mod game;
mod ui;

use crate::ui::app::App;

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--simulate" || a.starts_with("--hp=")) {
        game::sim::run_cli(&args);
        return Ok(());
    }

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([1024.0, 640.0])
            .with_title("Operação Maré Alta"),
        ..Default::default()
    };

    eframe::run_native(
        "Operação Maré Alta",
        options,
        Box::new(|cc| Ok(Box::new(App::new(cc)))),
    )
}
