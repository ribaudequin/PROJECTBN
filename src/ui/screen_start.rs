/// Ecrã de início: título, subtítulo, botões e radar decorativo.

use egui::{Color32, Pos2, Rect, Vec2, FontId, Align2, Stroke};

use crate::ui::theme::Theme;
use crate::ui::painter::PainterHelpers;

pub struct StartScreen;

impl StartScreen {
    pub fn ui(&self, ui: &mut egui::Ui) {
        let size = ui.available_size();

        // Divide a área: esquerda para conteúdo, direita para radar decorativo.
        let content_width = size.x * 0.55;
        let radar_width = size.x * 0.45;

        // Conteúdo da esquerda (área dedicada).
        let content_rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(content_width, size.y));
        ui.allocate_ui_at_rect(content_rect, |ui| {
            ui.with_layout(egui::Layout::top_down(egui::Align::Center).cross_align(), |ui| {
                ui.add_space(size.y * 0.15);

                // Título.
                ui.heading(egui::RichText::new("Operação Maré Alta")
                    .color(Theme::ALLIED)
                    .size(48.0)
                    .strong());

                ui.add_space(8.0);

                // Subtítulo.
                ui.label(egui::RichText::new("Comando Naval — Época 20XX")
                    .color(Theme::TEXT_MUTED)
                    .size(20.0));

                ui.add_space(40.0);

                // Botões.
                let btn_size = Vec2::new(220.0, 44.0);
                if ui.add_sized(btn_size, egui::Button::new("Iniciar cenário")).clicked() {
                    // TODO: mudar para ecrã de batalha
                }
                ui.add_space(12.0);
                if ui.add_sized(btn_size, egui::Button::new("Carregar partida")).clicked() {
                    // TODO
                }
                ui.add_space(12.0);
                if ui.add_sized(btn_size, egui::Button::new("Sair")).clicked() {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
        });

        // Radar decorativo à direita.
        let radar_rect = Rect::from_min_size(
            Pos2::new(content_width, 0.0),
            Vec2::new(radar_width, size.y),
        );
        self.paint_radar(ui, radar_rect);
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
        painter.convex_polygon_filled(
            vec![
                ship_pos,
                ship_pos + Vec2::new(-12.0, 24.0),
                ship_pos + Vec2::new(12.0, 24.0),
            ],
            ship_color,
        );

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
