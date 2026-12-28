/// Gestão de ecrãs da aplicação e ligação ao mundo headless.

use crate::ai::behavior::Ai;
use crate::game::objectives::{EndReason, GameResult, Objectives};
use crate::game::world::World;
use crate::ui::screen_battle::BattleScreen;
use crate::ui::screen_end::{EndAction, EndScreen};
use crate::ui::screen_start::{StartScreen, StartAction};

#[derive(Default)]
pub enum Screen {
    #[default]
    Start,
    Battle,
    End,
}

pub struct App {
    screen: Screen,
    start: StartScreen,
    battle: BattleScreen,
    end: EndScreen,
    ai: Ai,
    world: World,
    objectives: Objectives,
    /// Resultado do fim de jogo (preenchido quando o jogo termina).
    end_result: Option<(GameResult, EndReason)>,
    /// Tempo acumulado em segundos (para animações).
    time: f32,
}

impl Default for App {
    fn default() -> Self {
        Self {
            screen: Screen::Start,
            start: StartScreen,
            battle: BattleScreen::new(),
            end: EndScreen,
            ai: Ai::new(),
            world: World::new(),
            objectives: Objectives::default_scenario(),
            end_result: None,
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
                            self.world = World::default_scenario();
                            self.ai = Ai::new();
                            self.objectives = Objectives::default_scenario();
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

                    // Verificar se o jogo terminou.
                    match self.objectives.check_result(&self.world) {
                        GameResult::Ongoing => {
                            self.battle.ui(ui, &self.world, self.time);
                        }
                        GameResult::PlayerWins => {
                            let reason = if self.objectives.enemy_carrier_destroyed(&self.world) {
                                EndReason::CarrierSunk
                            } else {
                                EndReason::AllShipsLost
                            };
                            self.screen = Screen::End;
                            // Guardamos o resultado para o ecrã de fim.
                            self.end_result = Some((GameResult::PlayerWins, reason));
                        }
                        GameResult::EnemyWins => {
                            let reason = if self.objectives.player_carrier_destroyed(&self.world) {
                                EndReason::CarrierSunk
                            } else {
                                EndReason::AllShipsLost
                            };
                            self.screen = Screen::End;
                            self.end_result = Some((GameResult::EnemyWins, reason));
                        }
                    }
                }
                Screen::End => {
                    if let Some((result, reason)) = self.end_result {
                        match self.end.ui(ui, result, reason) {
                            EndAction::Restart => {
                                self.world = World::default_scenario();
                                self.ai = Ai::new();
                                self.objectives = Objectives::default_scenario();
                                self.end_result = None;
                                self.screen = Screen::Battle;
                            }
                            EndAction::Quit => {
                                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                            }
                            EndAction::None => {}
                        }
                    }
                }
            }
        });
    }
}
