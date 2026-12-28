/// Gestão de ecrãs da aplicação.

use crate::ui::screen_start::StartScreen;
use crate::ui::screen_battle::BattleScreen;

#[derive(Default)]
pub enum Screen {
    #[default]
    Start,
    Battle,
}

pub struct App {
    screen: Screen,
    start: StartScreen,
    battle: BattleScreen,
}

impl Default for App {
    fn default() -> Self {
        Self {
            screen: Screen::Start,
            start: StartScreen,
            battle: BattleScreen,
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default().show(ctx, |ui| {
            match self.screen {
                Screen::Start => self.start.ui(ui),
                Screen::Battle => self.battle.ui(ui),
            }
        });
    }
}
