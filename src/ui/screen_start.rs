//! Start screen: title, subtitle, main menu buttons and the decorative radar
//! with the carrier silhouette.

use egui::{Align, Painter, Ui};

use crate::ui::painter::{
    self, Design, click_region, closed_polyline, ellipse_stroke, fill_polygon, fill_rect, line,
    outline_rect, text_baseline, text_cap_center, text_cap_top,
};
use crate::ui::theme::{Theme, Weight};

/// Action requested by the user on the start screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartAction {
    None,
    StartScenario,
    Quit,
}

#[derive(Default)]
pub struct StartScreen {
    help_open: bool,
}

impl StartScreen {
    /// Opens the "Como jogar" overlay (used by the screenshot harness).
    pub fn open_help(&mut self) {
        self.help_open = true;
    }

    pub fn ui(&mut self, ui: &mut Ui) -> StartAction {
        let d = Design::fit(ui.max_rect());
        let painter = ui.painter().clone();

        // Menu artwork is painted first so the help overlay sits above it.
        self.paint_radar(&painter, &d);
        self.paint_text(&painter, &d);

        if self.help_open {
            self.paint_help(ui, &painter, &d);
            return StartAction::None;
        }

        // Button art.
        let b1_rect = (100.0, 350.0, 320.0, 58.0);
        let b2_rect = (100.0, 424.0, 320.0, 58.0);
        let b3_rect = (100.0, 498.0, 320.0, 58.0);
        let b1 = click_region(ui, &d, b1_rect.0, b1_rect.1, b1_rect.2, b1_rect.3);
        let b2 = click_region(ui, &d, b2_rect.0, b2_rect.1, b2_rect.2, b2_rect.3);
        let b3 = click_region(ui, &d, b3_rect.0, b3_rect.1, b3_rect.2, b3_rect.3);

        fill_rect(
            &painter,
            &d,
            b1_rect.0,
            b1_rect.1,
            b1_rect.2,
            b1_rect.3,
            if b1.hovered { Theme::CYAN_LIGHT } else { Theme::CYAN },
        );
        text_cap_center(&painter, &d, 124.0, 379.5, Align::Min, "Iniciar cenário", 20.2, Weight::Medium, Theme::INK);

        for ((x, y, w, h), label, region) in [
            (b2_rect, "Como jogar", &b2),
            (b3_rect, "Sair", &b3),
        ] {
            fill_rect(&painter, &d, x, y, w, h, if region.hovered { Theme::PALE_HOVER } else { Theme::PALE });
            outline_rect(&painter, &d, x, y, w, h, Theme::CYAN, 1.0);
            text_cap_center(&painter, &d, x + 26.0, y + h * 0.5, Align::Min, label, 19.8, Weight::Medium, Theme::INK);
        }

        if b1.clicked {
            StartAction::StartScenario
        } else if b2.clicked {
            self.help_open = true;
            StartAction::None
        } else if b3.clicked {
            StartAction::Quit
        } else {
            StartAction::None
        }
    }

    fn paint_text(&self, painter: &Painter, d: &Design) {
        text_baseline(painter, d, 100.5, 218.5, Align::Min, "Operação Maré Alta", 56.74, Weight::SemiBold, Theme::PALE);
        text_cap_top(painter, d, 100.5, 255.0, Align::Min, "Batalha naval em tempo real, 2000–2026", 19.4, Weight::Regular, Theme::MUTED);
    }

    fn paint_radar(&self, painter: &Painter, d: &Design) {
        let (cx, cy) = (940.0, 400.0);
        for (rx, ry) in [(300.0, 168.0), (200.0, 112.0), (100.0, 56.0)] {
            ellipse_stroke(painter, d, cx, cy, rx, ry, Theme::BORDER, 1.0);
        }
        // Horizontal and vertical reference lines.
        line(painter, d, 640.0, 400.0, 1240.0, 400.0, Theme::BORDER_DIM, 1.0);
        line(painter, d, 940.0, 232.0, 940.0, 568.0, Theme::BORDER, 1.0);

        // Carrier silhouette.
        let ship = [
            (869.5, 399.5),
            (910.0, 369.5),
            (1019.5, 339.5),
            (1034.0, 349.5),
            (980.0, 395.5),
            (888.5, 418.0),
        ];
        fill_polygon(painter, d, &ship, Theme::SHIP_FILL);
        closed_polyline(painter, d, &ship, Theme::CYAN, 2.0);
    }

    fn paint_help(&mut self, ui: &mut Ui, painter: &Painter, d: &Design) {
        let scrim = click_region(ui, d, 0.0, 0.0, 1280.0, 800.0);
        painter.rect_filled(ui.max_rect(), 0.0, painter::color_alpha(Theme::BG_DARK, 0.78));

        let (x, y, w, h) = (340.0, 190.0, 600.0, 420.0);
        fill_rect(painter, d, x, y, w, h, Theme::PANEL);
        outline_rect(painter, d, x, y, w, h, Theme::BORDER, 1.5);

        text_baseline(painter, d, x + 30.0, y + 48.0, Align::Min, "Como jogar", 25.0, Weight::SemiBold, Theme::PALE);
        let lines = [
            ("Objetivo", "Afundar o PA inimigo ou toda a frota de superfície."),
            ("Seleção", "Clique numa unidade ou nos botões da barra lateral."),
            ("Ordens", "Mover, atacar, patrulhar e regressar; Esc cancela."),
            ("Aviação", "Falcão 1 e 2: patrulhar, atacar navios ou áreas."),
            ("AWACS", "Sentinela: radar 9; só patrulha e regressa."),
            ("Câmara", "Arraste para mover, roda para zoom, Home centra."),
            ("Tempo", "Usa 0,5×, 1×, 2× ou 4× na barra superior."),
        ];
        let mut ly = y + 94.0;
        for (head, body) in lines {
            text_baseline(painter, d, x + 30.0, ly, Align::Min, head, 14.2, Weight::SemiBold, Theme::CYAN);
            text_baseline(painter, d, x + 112.0, ly, Align::Min, body, 14.2, Weight::Regular, Theme::PALE);
            ly += 33.0;
        }

        let close = click_region(ui, d, x + w - 170.0, y + h - 66.0, 140.0, 42.0);
        fill_rect(
            painter,
            d,
            x + w - 170.0,
            y + h - 66.0,
            140.0,
            42.0,
            if close.hovered { Theme::CYAN_LIGHT } else { Theme::CYAN },
        );
        text_cap_center(painter, d, x + w - 100.0, y + h - 45.0, Align::Center, "Fechar", 16.5, Weight::Medium, Theme::INK);

        if close.clicked || (scrim.clicked && !close.hovered) {
            self.help_open = false;
        }
    }
}
