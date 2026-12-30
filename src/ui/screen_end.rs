//! End-of-battle screen: outcome title, summary line, mission statistics,
//! decorative radar with the sunk-contact marker and the action buttons.

use egui::{Align, Painter, Ui};

use crate::game::objectives::{EndReason, GameResult};
use crate::game::world::{AIRCRAFT_TOTAL, SHIP_TOTAL, World};
use crate::ui::painter::{
    Design, click_region, diamond, ellipse_stroke, fill_rect, line, outline_rect, text_baseline,
    text_cap_center, text_cap_top,
};
use crate::ui::theme::{Theme, Weight};

/// Action requested by the user on the end screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EndAction {
    None,
    Restart,
    MainMenu,
}

#[derive(Default)]
pub struct EndScreen;

impl EndScreen {
    pub fn ui(
        &mut self,
        ui: &mut Ui,
        world: &World,
        result: GameResult,
        reason: EndReason,
    ) -> EndAction {
        let d = Design::fit(ui.max_rect());
        let painter = ui.painter().clone();

        self.paint_radar(&painter, &d);
        self.paint_text(&painter, &d, world, result, reason);

        let b1 = click_region(ui, &d, 100.0, 500.0, 240.0, 58.0);
        let b2 = click_region(ui, &d, 356.0, 500.0, 240.0, 58.0);

        fill_rect(&painter, &d, 100.0, 500.0, 240.0, 58.0, if b1.hovered { Theme::CYAN_LIGHT } else { Theme::CYAN });
        text_cap_center(&painter, &d, 123.5, 529.5, Align::Min, "Jogar de novo", 19.75, Weight::Medium, Theme::INK);

        fill_rect(&painter, &d, 356.0, 500.0, 240.0, 58.0, if b2.hovered { Theme::PALE_HOVER } else { Theme::PALE });
        outline_rect(&painter, &d, 356.0, 500.0, 240.0, 58.0, Theme::CYAN, 1.0);
        text_cap_center(&painter, &d, 379.5, 529.5, Align::Min, "Menu principal", 19.75, Weight::Medium, Theme::INK);

        if b1.clicked {
            EndAction::Restart
        } else if b2.clicked {
            EndAction::MainMenu
        } else {
            EndAction::None
        }
    }

    fn paint_text(
        &self,
        painter: &Painter,
        d: &Design,
        world: &World,
        result: GameResult,
        reason: EndReason,
    ) {
        let elapsed = world.elapsed_hms();
        let (title, color, subtitle) = match result {
            GameResult::PlayerWins => {
                let sub = match reason {
                    EndReason::CarrierSunk => format!("Porta-aviões inimigo afundado em {elapsed}"),
                    EndReason::FleetDestroyed => format!("Frota inimiga destruída em {elapsed}"),
                    EndReason::Timeout => format!("Tempo esgotado — vitória em {elapsed}"),
                };
                ("Vitória", Theme::PALE, sub)
            }
            GameResult::EnemyWins => {
                let sub = match reason {
                    EndReason::CarrierSunk => format!("PA Atlântico afundado em {elapsed}"),
                    EndReason::FleetDestroyed => format!("Grupo naval perdido em {elapsed}"),
                    EndReason::Timeout => format!("Tempo esgotado — derrota em {elapsed}"),
                };
                ("Derrota", Theme::ORANGE, sub)
            }
            GameResult::Ongoing => ("Em curso", Theme::PALE, format!("Combate em curso em {elapsed}")),
        };

        text_baseline(painter, d, 100.0, 220.0, Align::Min, title, 59.2, Weight::SemiBold, color);
        text_cap_top(painter, d, 100.0, 255.5, Align::Min, &subtitle, 19.7, Weight::Regular, Theme::MUTED);

        let stats = [
            (335.2, format!("Navios perdidos: {} de {}", world.stats.ships_lost, SHIP_TOTAL)),
            (377.2, format!("Aeronaves perdidas: {} de {}", world.stats.aircraft_lost, AIRCRAFT_TOTAL)),
            (419.2, format!("Mísseis disparados: {}", world.stats.missiles_fired)),
        ];
        for (top, text) in stats {
            text_cap_top(painter, d, 100.0, top, Align::Min, &text, 19.85, Weight::Regular, Theme::PALE);
        }
    }

    fn paint_radar(&self, painter: &Painter, d: &Design) {
        let (cx, cy) = (940.0, 400.0);
        for (rx, ry) in [(300.0, 168.0), (200.0, 112.0), (100.0, 56.0)] {
            ellipse_stroke(painter, d, cx, cy, rx, ry, Theme::BORDER, 1.0);
        }
        line(painter, d, 640.0, 400.0, 1240.0, 400.0, Theme::BORDER_DIM, 1.0);
        line(painter, d, 940.0, 232.0, 940.0, 568.0, Theme::BORDER, 1.0);

        // Sunk-contact marker: an isometric diamond crossed by the diagonals
        // of an axis-aligned square.
        let diamond = diamond(cx, cy, 46.0, 29.5);
        for i in 0..4 {
            let a = diamond[i];
            let b = diamond[(i + 1) % 4];
            line(painter, d, a.0, a.1, b.0, b.1, Theme::ORANGE, 2.4);
        }
        for (x1, y1, x2, y2) in [
            (cx - 30.0, cy - 30.0, cx + 30.0, cy + 30.0),
            (cx - 30.0, cy + 30.0, cx + 30.0, cy - 30.0),
        ] {
            line(painter, d, x1, y1, x2, y2, Theme::ORANGE, 2.3);
        }
    }
}
