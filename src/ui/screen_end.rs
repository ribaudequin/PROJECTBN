/// Ecrã de fim de partida: vitória ou derrota, com motivo e botões de ação.

use egui::Vec2;

use crate::ui::theme::Theme;
use crate::game::objectives::{GameResult, EndReason};

pub struct EndScreen;

#[derive(Default)]
pub enum EndAction {
    #[default]
    None,
    Restart,
    Quit,
}

impl EndScreen {
    pub fn ui(
        &mut self,
        ui: &mut egui::Ui,
        result: GameResult,
        reason: EndReason,
    ) -> EndAction {
        let size = ui.available_size();

        ui.with_layout(egui::Layout::top_down(egui::Align::Center), |ui| {
            ui.add_space(size.y * 0.2);

            // Título do resultado.
            let (title, title_color) = match result {
                GameResult::PlayerWins => ("VITÓRIA", Theme::ALLIED),
                GameResult::EnemyWins => ("DERROTA", Theme::ENEMY),
                GameResult::Ongoing => ("EM CURSO", Theme::TEXT_MUTED),
            };

            ui.heading(egui::RichText::new(title)
                .color(title_color)
                .size(56.0)
                .strong());

            ui.add_space(12.0);

            // Motivo.
            let reason_text = match reason {
                EndReason::CarrierSunk => "Porta-aviões afundado",
                EndReason::AllShipsLost => "Todos os navios perdidos",
            };

            ui.label(egui::RichText::new(reason_text)
                .color(Theme::TEXT_MUTED)
                .size(20.0));

            ui.add_space(40.0);

            // Botões.
            let btn_size = Vec2::new(220.0, 44.0);
            let mut action = EndAction::None;

            if ui.add_sized(btn_size, egui::Button::new("Jogar novamente")).clicked() {
                action = EndAction::Restart;
            }
            ui.add_space(12.0);
            if ui.add_sized(btn_size, egui::Button::new("Sair")).clicked() {
                action = EndAction::Quit;
            }

            // Estatísticas no canto inferior.
            ui.add_space(40.0);
            ui.separator();
            ui.add_space(12.0);
            ui.label(egui::RichText::new("Operação Maré Alta")
                .color(Theme::TEXT_MUTED)
                .size(12.0)
                .monospace());

            action
        }).inner
    }
}
