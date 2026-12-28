/// Ecrã de início: título, subtítulo, botões e radar decorativo.

use egui::{Color32, Pos2, Rect, Vec2, FontId, Align2, Stroke};

use crate::ui::theme::Theme;

/// Ação solicitada pelo utilizador no ecrã de início.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartAction {
    None,
    StartScenario,
    LoadGame,
    Quit,
}

pub struct StartScreen;

impl StartScreen {
    pub fn ui(&mut self, ui: &mut egui::Ui) -> StartAction {
        let size = ui.available_size();

        // Duas colunas: conteúdo à esquerda, radar à direita.
        ui.columns(2, |uis| {
            let (l, r) = uis.split_at_mut(1);
            let left = &mut l[0];
            let right = &mut r[0];

            let mut action = StartAction::None;

            // Conteúdo da esquerda.
            left.with_layout(egui::Layout::top_down(egui::Align::Center), |ui| {
                ui.add_space(size.y * 0.15);

                ui.heading(egui::RichText::new("Operação Maré Alta")
                    .color(Theme::ALLIED)
                    .size(48.0)
                    .strong());

                ui.add_space(8.0);

                ui.label(egui::RichText::new("Comando Naval — Época 20XX")
                    .color(Theme::TEXT_MUTED)
                    .size(20.0));

                ui.add_space(40.0);

                let btn_size = Vec2::new(220.0, 44.0);
                if ui.add_sized(btn_size, egui::Button::new("Iniciar cenário")).clicked() {
                    action = StartAction::StartScenario;
                }
                ui.add_space(12.0);
                if ui.add_sized(btn_size, egui::Button::new("Carregar partida")).clicked() {
                    action = StartAction::LoadGame;
                }
                ui.add_space(12.0);
                if ui.add_sized(btn_size, egui::Button::new("Sair")).clicked() {
                    action = StartAction::Quit;
                }
            });

            // Radar decorativo à direita.
            let radar_rect = right.min_rect();
            self.paint_radar(right, radar_rect);

            action
        })
    }

    fn paint_radar(&self, ui: &mut egui::Ui, rect: Rect) {
        let painter = ui.painter();
        let center = rect.center();
        let radius = rect.width().min(rect.height()) * 0.35;

        // Fundo do radar.
        painter.circle_filled(center, radius, Theme::BG_DARK);
        painter.circle(center, radius, Theme::BORDER, Stroke::new(1.5_f32, Theme::BORDER));

        // Anéis concêntricos.
        for r in [radius * 0.33, radius * 0.66] {
            painter.circle(center, r, Theme::RANGE_RING, Stroke::new(1.0_f32, Theme::RANGE_RING));
        }

        // Linhas de referência (cruz).
        painter.line_segment(
            [Pos2::new(rect.left(), center.y), Pos2::new(rect.right(), center.y)],
            Stroke::new(1.0_f32, Theme::GRID),
        );
        painter.line_segment(
            [Pos2::new(center.x, rect.top()), Pos2::new(center.x, rect.bottom())],
            Stroke::new(1.0_f32, Theme::GRID),
        );

        // Navio decorativo (triângulo como polígono convexo cheio).
        let ship_pos = Pos2::new(center.x, center.y - radius * 0.5);
        let ship_color = Color32::from_rgb(0, 220, 220);
        painter.add(egui::Shape::convex_polygon(
            vec![
                ship_pos,
                ship_pos + Vec2::new(-12.0, 24.0),
                ship_pos + Vec2::new(12.0, 24.0),
            ],
            ship_color,
            Stroke::new(0.0_f32, Color32::TRANSPARENT),
        ));

        // Legenda do radar.
        painter.text(
            Pos2::new(center.x, rect.bottom() - 30.0),
            Align2::CENTER_CENTER,
            "RADAR DECORATIVO",
            FontId::default(),
            Theme::TEXT_MUTED,
        );
    }
}
