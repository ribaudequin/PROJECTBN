/// Gestão de ecrãs da aplicação e ligação ao mundo headless.

use crate::ai::behavior::Ai;
use crate::ui::screen_start::{StartScreen, StartAction};
use crate::ui::screen_battle::BattleScreen;
use crate::game::world::World;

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
    ai: Ai,
    world: World,
    /// Tempo acumulado em segundos (para animações).
    time: f32,
}

impl Default for App {
    fn default() -> Self {
        Self {
            screen: Screen::Start,
            start: StartScreen,
            battle: BattleScreen::new(),
            ai: Ai::new(),
            world: World::new(),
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
                Screen::Start => {
                    match self.start.ui(ui) {
                        StartAction::StartScenario => {
                            // Inicia o mundo com unidades de exemplo e muda para o ecrã de batalha.
                            self.world = World::default_scenario();
                            self.ai = Ai::new();
                            self.screen = Screen::Battle;
                        }
                        StartAction::LoadGame => {
                            // TODO: carregar partida guardada.
                        }
                        StartAction::Quit => {
                            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                        StartAction::None => {}
                    }
                }
                Screen::Battle => {
                    // Atualizar a IA adversária antes de renderizar.
                    self.ai.update(&mut self.world, ctx.input(|i| i.unstable_dt).max(0.0));
                    self.battle.ui(ui, &self.world, self.time);
                }
            }
        });
    }
}
