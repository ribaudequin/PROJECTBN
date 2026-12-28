/// Ecrã de batalha: grelha isométrica, unidades vetoriais, anéis de alcance,
/// varrimento de radar animado, painéis com cantos chanfrados, barras de HP,
/// efeito de dano, rastro de aviões e explosões.

use egui::{Color32, Pos2, Rect, Stroke, Vec2, Align2, FontId};

use crate::ui::theme::Theme;
use crate::ui::painter::{PainterHelpers, Iso, color_alpha};
use crate::game::entities::{Side, UnitKind, ContactState, Explosion};
use crate::game::world::World;

pub struct BattleScreen;

impl BattleScreen {
    pub fn new() -> Self {
        Self
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, world: &World, time: f32) {
        let size = ui.available_size();
        let painter = ui.painter();

        // Centro da área de batalha (onde fica a origem isométrica).
        let center = Pos2::new(size.x * 0.5, size.y * 0.5);

        // --- Fundo (azul-petróleo escuro) ---
        painter.add(egui::Shape::rect_filled(
            Rect::from_min_size(Pos2::ZERO, size),
            0.0,
            Theme::BG_DARK,
        ));

        // --- Explosões (desenhadas primeiro, atrás de tudo) ---
        for explosion in &world.explosions {
            self.paint_explosion(painter, explosion, center);
        }

        // --- Grelha isométrica com fade ao longe ---
        self.paint_isometric_grid(painter, center, size);

        // --- Anéis de alcance de cada unidade ---
        for unit in &world.units {
            let screen_pos = Iso::to_screen(unit.pos.0, unit.pos.1, center);
            let range = match unit.kind {
                UnitKind::Carrier => 150.0,
                UnitKind::Destroyer => 100.0,
                UnitKind::Frigate => 80.0,
                UnitKind::Aircraft => 60.0,
            };
            // Anel de alcance em ciano ténue.
            painter.circle(
                screen_pos,
                range,
                Theme::RANGE_RING,
                Stroke::new(1.0_f32, Theme::RANGE_RING),
            );
            // Halo suave no anel.
            painter.circle(
                screen_pos,
                range,
                color_alpha(Theme::RANGE_RING, 0.15),
                Stroke::new(2.0_f32, color_alpha(Theme::RANGE_RING, 0.1)),
            );
        }

        // --- Rastros de movimento dos aviões (desenhados atrás das unidades) ---
        for unit in &world.units {
            if unit.kind == UnitKind::Aircraft {
                self.paint_aircraft_trail(painter, unit, center);
            }
        }

        // --- Unidades (navios/aviões como ícones vetoriais) ---
        for unit in &world.units {
            let screen_pos = Iso::to_screen(unit.pos.0, unit.pos.1, center);
            self.paint_unit(painter, screen_pos, unit, time);

            // Barra de HP acima da unidade.
            self.paint_hp_bar(painter, screen_pos, unit);

            // Nome/tipo da unidade.
            self.paint_unit_label(painter, screen_pos, unit);
        }

        // --- Varrimento de radar animado (linha rotativa a partir do centro) ---
        self.paint_radar_sweep(painter, center, size, time);

        // --- Painel lateral esquerdo (informações) com cantos chanfrados ---
        self.paint_side_panel(painter, size, world);

        // --- Legenda de cores no canto inferior esquerdo ---
        self.paint_legend(painter, size);
    }

    /// Explosão: anéis concêntricos a expandir e desvanecer.
    fn paint_explosion(&self, painter: &egui::Painter, explosion: &Explosion, center: Pos2) {
        let progress = explosion.age / explosion.duration; // 0..1
        let radius = 25.0 * progress;
        let alpha = 1.0 - progress;
        let color = color_alpha(Color32::from_rgb(255, 140, 0), alpha); // laranja

        // Converter posição do mundo para ecrã.
        let screen_pos = Iso::to_screen(explosion.pos.0, explosion.pos.1, center);

        // Anel exterior.
        painter.circle(
            screen_pos,
            radius,
            color,
            Stroke::new(3.0_f32 * (1.0 - progress), color),
        );
        // Núcleo brilhante.
        painter.circle_filled(
            screen_pos,
            radius * 0.3,
            color_alpha(color, 0.8),
        );
    }

    /// Grelha isométrica: linhas fracas que desvanecem ao longe.
    fn paint_isometric_grid(&self, painter: &egui::Painter, center: Pos2, size: egui::Vec2) {
        let range = 12; // quantas linhas de cada lado

        for i in -range..=range {
            for j in -range..=range {
                let p1 = Iso::to_screen(i as f32, j as f32, center);
                let p2 = Iso::to_screen(i as f32 + 1.0, j as f32, center);
                let p3 = Iso::to_screen(i as f32, j as f32 + 1.0, center);

                let draw_line = |p1: Pos2, p2: Pos2| {
                    let on_screen = p1.x > -50.0 && p1.x < size.x + 50.0 && p1.y > -50.0 && p1.y < size.y + 50.0
                        || p2.x > -50.0 && p2.x < size.x + 50.0 && p2.y > -50.0 && p2.y < size.y + 50.0;
                    if on_screen {
                        let dist = ((i as f32).abs() + (j as f32).abs()).min(range as f32);
                        let alpha = 1.0_f32 - (dist / range as f32) * 0.85;
                        let alpha = alpha.clamp(0.1_f32, 1.0_f32);
                        let color = color_alpha(Theme::GRID, alpha);
                        painter.line_segment([p1, p2], Stroke::new(0.8_f32, color));
                    }
                };

                draw_line(p1, p2);
                draw_line(p1, p3);
            }
        }
    }

    /// Desenha uma unidade (navio ou avião) como ícone vetorial.
    fn paint_unit(
        &self,
        painter: &egui::Painter,
        pos: Pos2,
        unit: &crate::game::entities::Unit,
        time: f32,
    ) {
        // Cor baseada no lado/estado, com efeito de piscar se danificado recentemente.
        let base_color = match (unit.side, unit.state) {
            (Side::Player, _) => Theme::ALLIED,
            (Side::Enemy, ContactState::Confirmed) => Theme::ENEMY,
            (Side::Enemy, ContactState::Uncertain) => Theme::UNCERTAIN,
            (Side::Enemy, ContactState::Allied) => Theme::ALLIED,
        };

        // Efeito de piscar: alternar entre cor base e branco quando danificado.
        let color = if unit.damage_flash > 0.0 {
            let flash = (time * 20.0).sin().abs();
            color_alpha(base_color, 0.4 + 0.6 * flash)
        } else {
            base_color
        };

        let size = match unit.kind {
            UnitKind::Carrier => 18.0,
            UnitKind::Destroyer => 14.0,
            UnitKind::Frigate => 12.0,
            UnitKind::Aircraft => 8.0,
        };

        let fill = color_alpha(color, 0.35);
        let stroke = Stroke::new(2.0_f32, color);

        match unit.kind {
            UnitKind::Aircraft => {
                // Avião: losango (4 pontos).
                let points = vec![
                    Pos2::new(pos.x, pos.y - size),
                    Pos2::new(pos.x + size * 0.6, pos.y),
                    Pos2::new(pos.x, pos.y + size),
                    Pos2::new(pos.x - size * 0.6, pos.y),
                ];
                PainterHelpers::convex_polygon_filled(painter, points.clone(), fill);
                PainterHelpers::convex_polygon_stroked(painter, points, stroke);
            }
            _ => {
                // Navio: triângulo apontando para cima (proa).
                let points = vec![
                    Pos2::new(pos.x, pos.y - size),
                    Pos2::new(pos.x + size * 0.8, pos.y + size * 0.8),
                    Pos2::new(pos.x - size * 0.8, pos.y + size * 0.8),
                ];
                PainterHelpers::convex_polygon_filled(painter, points.clone(), fill);
                PainterHelpers::convex_polygon_stroked(painter, points, stroke);

                // Linha de rumo (brilho ténue a partir da proa).
                let heading_rad = unit.heading.to_radians();
                let tip = Pos2::new(pos.x, pos.y - size);
                let tail = Pos2::new(
                    tip.x + heading_rad.sin() * size * 2.0,
                    tip.y - heading_rad.cos() * size * 2.0,
                );
                PainterHelpers::line_glow(painter, tip, tail, color_alpha(color, 0.6), 1.0_f32);
            }
        }

        // Pulsão nos contactos não-aliados (efeito de halo animado).
        if unit.state != ContactState::Allied {
            let pulse = (time * 3.0).sin().abs() * 0.5 + 0.5; // 0..1
            PainterHelpers::contact_pulse(
                painter,
                pos,
                size * 2.0 + pulse * 10.0,
                color,
                pulse,
            );
        }
    }

    /// Rastro de movimento atrás dos aviões.
    fn paint_aircraft_trail(&self, painter: &egui::Painter, unit: &crate::game::entities::Unit, center: Pos2) {
        if unit.trail_len == 0 {
            return;
        }
        let color = color_alpha(Theme::TEXT_MUTED, 0.3);
        for i in 1..unit.trail_len {
            let p1 = Iso::to_screen(unit.trail[i].0, unit.trail[i].1, center);
            let p2 = Iso::to_screen(unit.trail[i - 1].0, unit.trail[i - 1].1, center);
            let alpha = 1.0 - (i as f32 / unit.trail_len as f32);
            painter.line_segment(
                [p1, p2],
                Stroke::new(1.0_f32, color_alpha(color, alpha * 0.6)),
            );
        }
    }

    /// Barra de HP acima da unidade.
    fn paint_hp_bar(&self, painter: &egui::Painter, pos: Pos2, unit: &crate::game::entities::Unit) {
        let bar_width = 20.0;
        let bar_height = 3.0;
        let hp_pct = unit.hp / unit.max_hp;

        let bar_color = if hp_pct > 0.6 {
            Color32::from_rgb(0, 220, 0) // verde
        } else if hp_pct > 0.3 {
            Color32::from_rgb(255, 210, 0) // amarelo
        } else {
            Color32::from_rgb(255, 60, 0) // vermelho
        };

        let bar_x = pos.x - bar_width / 2.0;
        let bar_y = pos.y - match unit.kind {
            UnitKind::Carrier => 24.0,
            UnitKind::Destroyer => 20.0,
            UnitKind::Frigate => 18.0,
            UnitKind::Aircraft => 14.0,
        };

        // Fundo da barra (escuro).
        painter.add(egui::Shape::rect_filled(
            Rect::from_min_size(Pos2::new(bar_x, bar_y), Vec2::new(bar_width, bar_height)),
            1.0,
            Color32::from_rgb(30, 40, 50),
        ));
        // Barra de HP.
        painter.add(egui::Shape::rect_filled(
            Rect::from_min_size(
                Pos2::new(bar_x, bar_y),
                Vec2::new(bar_width * hp_pct, bar_height),
            ),
            1.0,
            bar_color,
        ));
        // Borda da barra (4 segmentos).
        let bar_rect = Rect::from_min_size(Pos2::new(bar_x, bar_y), Vec2::new(bar_width, bar_height));
        let tl = bar_rect.left_top();
        let tr = bar_rect.right_top();
        let bl = bar_rect.left_bottom();
        let br = bar_rect.right_bottom();
        painter.line_segment([tl, tr], Stroke::new(0.5_f32, Color32::from_rgb(80, 100, 110)));
        painter.line_segment([tr, br], Stroke::new(0.5_f32, Color32::from_rgb(80, 100, 110)));
        painter.line_segment([br, bl], Stroke::new(0.5_f32, Color32::from_rgb(80, 100, 110)));
        painter.line_segment([bl, tl], Stroke::new(0.5_f32, Color32::from_rgb(80, 100, 110)));
    }

    /// Label (tipo) da unidade acima da barra de HP.
    fn paint_unit_label(&self, painter: &egui::Painter, pos: Pos2, unit: &crate::game::entities::Unit) {
        let label_y = pos.y - match unit.kind {
            UnitKind::Carrier => 30.0,
            UnitKind::Destroyer => 26.0,
            UnitKind::Frigate => 24.0,
            UnitKind::Aircraft => 20.0,
        };

        painter.text(
            Pos2::new(pos.x, label_y),
            Align2::CENTER_CENTER,
            unit.kind.label(),
            FontId::monospace(9.0),
            Theme::TEXT_MUTED,
        );
    }

    /// Varrimento de radar: linha rotativa a partir do centro do ecrã.
    fn paint_radar_sweep(&self, painter: &egui::Painter, center: Pos2, size: egui::Vec2, time: f32) {
        let radius = (size.x.min(size.y) * 0.9) as f32;
        let angle = time * 1.5; // rotação em radianos por segundo

        let end = Pos2::new(
            center.x + angle.cos() * radius,
            center.y + angle.sin() * radius,
        );

        // Linha do varrimento (ciano ténue com brilho).
        PainterHelpers::line_glow(painter, center, end, color_alpha(Theme::ALLIED, 0.5), 2.0_f32);

        // Pontinho no centro (origem do radar).
        painter.circle_filled(center, 3.0, Theme::ALLIED);
        painter.circle(center, 3.0, Theme::ALLIED, Stroke::new(1.0_f32, Theme::ALLIED));
    }

    /// Painel lateral esquerdo com cantos chanfrados.
    fn paint_side_panel(&self, painter: &egui::Painter, size: egui::Vec2, world: &World) {
        let panel_width = 260.0;
        let panel_rect = Rect::from_min_size(Pos2::new(20.0, 20.0), Vec2::new(panel_width, size.y - 40.0));

        // Fundo do painel ligeiramente mais claro que o fundo principal.
        let panel_fill = Color32::from_rgb(10, 30, 40);
        crate::ui::painter::panel(
            painter,
            panel_rect,
            panel_fill,
            Stroke::new(1.0_f32, Theme::BORDER),
            8.0, // cantos chanfrados
        );

        // Título do painel.
        painter.text(
            Pos2::new(panel_rect.left() + 20.0, panel_rect.top() + 24.0),
            Align2::LEFT_TOP,
            "COMANDO NAVAL",
            FontId::monospace(14.0),
            Theme::ALLIED,
        );

        // Contador de unidades.
        painter.text(
            Pos2::new(panel_rect.left() + 20.0, panel_rect.top() + 52.0),
            Align2::LEFT_TOP,
            format!("Unidades: {}", world.unit_count()),
            FontId::monospace(11.0),
            Theme::TEXT_MUTED,
        );

        // Lista de unidades com HP.
        let mut y = panel_rect.top() + 74.0;
        for unit in &world.units {
            let color = match (unit.side, unit.state) {
                (Side::Player, _) => Theme::ALLIED,
                (Side::Enemy, ContactState::Confirmed) => Theme::ENEMY,
                (Side::Enemy, ContactState::Uncertain) => Theme::UNCERTAIN,
                (Side::Enemy, ContactState::Allied) => Theme::ALLIED,
            };
            painter.text(
                Pos2::new(panel_rect.left() + 20.0, y),
                Align2::LEFT_TOP,
                format!("{} {:.0},{:.0} HP:{:.0}", unit.kind.label(), unit.pos.0, unit.pos.1, unit.hp),
                FontId::monospace(10.0),
                color,
            );
            y += 16.0;
        }
    }

    /// Legenda de cores no canto inferior esquerdo.
    fn paint_legend(&self, painter: &egui::Painter, size: egui::Vec2) {
        let x = 20.0;
        let mut y = size.y - 110.0;

        let entries = [
            ("Aliado", Theme::ALLIED),
            ("Inimigo confirmado", Theme::ENEMY),
            ("Contacto incerto", Theme::UNCERTAIN),
            ("Alcance", Theme::RANGE_RING),
        ];

        for (label, color) in entries {
            painter.circle_filled(Pos2::new(x, y), 6.0, color);
            painter.text(
                Pos2::new(x + 16.0, y),
                Align2::LEFT_TOP,
                label,
                FontId::monospace(11.0),
                Theme::TEXT_MUTED,
            );
            y += 18.0;
        }
    }
}

impl crate::game::entities::UnitKind {
    fn label(self) -> &'static str {
        match self {
            UnitKind::Carrier => "CV",
            UnitKind::Destroyer => "DD",
            UnitKind::Frigate => "FF",
            UnitKind::Aircraft => "PLN",
        }
    }
}
