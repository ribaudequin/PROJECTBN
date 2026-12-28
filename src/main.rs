mod game;
mod ai;
mod ui;

use crate::ui::app::App;

fn main() -> eframe::Result {
    eframe::run_native(
        "Operação Maré Alta",
        eframe::NativeOptions::default(),
        Box::new(|_cc| Ok(Box::<App>::default())),
    )
}
