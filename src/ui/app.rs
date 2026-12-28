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
    /// Tempo acumulado em segundos (para animações: varrimento de radar, pulsos, etc.).
    time: f32,
}

impl Default for App {
    fn default() -> Self {
        Self {
            screen: Screen::Start,
            start: StartScreen,
            battle: BattleScreen::new(),
            time: 0.0,
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Incrementa o tempo com base no delta de frame.
        self.time += ctx.input(|i| i.unstable_dt).max(0.0);

        // Pede repaint contínuo para animações do radar.
        ctx.request_repaint_after(std::time::Duration::from_millis(16));

        egui::CentralPanel::default().show(ctx, |ui| {
            match self.screen {
                Screen::Start => self.start.ui(ui),
                Screen::Battle => self.battle.ui(ui, self.time),
            }
        });
    }
}
