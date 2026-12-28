/// Helpers de pintura vetorial sobre egui::Painter (API egui 0.31).

use egui::{Painter, Pos2, Color32, Stroke, FontId, Align2, Rect};

pub struct PainterHelpers;

impl PainterHelpers {
    pub fn line(painter: &Painter, from: Pos2, to: Pos2, color: Color32, thickness: f32) {
        painter.line_segment([from, to], Stroke::new(thickness, color));
    }

    pub fn circle(painter: &Painter, center: Pos2, radius: f32, color: Color32, stroke: Stroke) {
        painter.circle(center, radius, color, stroke);
    }

    pub fn circle_filled(painter: &Painter, center: Pos2, radius: f32, color: Color32) {
        painter.circle_filled(center, radius, color);
    }

    pub fn text(painter: &Painter, center: Pos2, text: impl ToString, font_id: FontId, color: Color32) {
        painter.text(center, Align2::CENTER_CENTER, text.to_string(), font_id, color);
    }

    pub fn convex_polygon_filled(painter: &Painter, points: Vec<Pos2>, color: Color32) {
        painter.add(egui::Shape::convex_polygon(
            points,
            color,
            Stroke::new(0.0_f32, Color32::TRANSPARENT),
        ));
    }

    pub fn convex_polygon_stroked(painter: &Painter, points: Vec<Pos2>, stroke: Stroke) {
        painter.add(egui::Shape::convex_polygon(points, Color32::TRANSPARENT, stroke));
    }

    /// Linha com halo/glow (bloom suave): múltiplas passagens de espessura/opacidade decrescente.
    pub fn line_glow(painter: &Painter, from: Pos2, to: Pos2, color: Color32, thickness: f32) {
        painter.line_segment(
            [from, to],
            Stroke::new(thickness * 2.5, color_alpha(color, 0.15)),
        );
        painter.line_segment(
            [from, to],
            Stroke::new(thickness * 1.5, color_alpha(color, 0.4)),
        );
        painter.line_segment([from, to], Stroke::new(thickness, color));
    }

    /// Círculo preenchido com halo suave à volta.
    pub fn circle_glow(painter: &Painter, center: Pos2, radius: f32, color: Color32) {
        painter.circle_filled(center, radius * 1.8, color_alpha(color, 0.10));
        painter.circle_filled(center, radius * 1.4, color_alpha(color, 0.25));
        painter.circle_filled(center, radius * 1.1, color_alpha(color, 0.5));
        painter.circle_filled(center, radius, color);
    }

    /// Ponto de contacto com pulsão (anéis concêntricos decrescentes).
    pub fn contact_pulse(painter: &Painter, center: Pos2, radius_max: f32, color: Color32, phase: f32) {
        let r = radius_max * phase;
        if r > 0.0 {
            painter.circle(
                center,
                r,
                color_alpha(color, 0.35 * (1.0 - phase)),
                Stroke::new(1.5_f32, color_alpha(color, 0.6 * (1.0 - phase))),
            );
        }
    }
}

/// Rectângulo com cantos arredondados (painel), preenchido e com borda.
/// A borda é desenhada com 4 segmentos de linha (Shape::rect não existe em egui 0.31).
pub fn panel(painter: &Painter, rect: Rect, fill: Color32, stroke: Stroke, rounding: f32) {
    painter.add(egui::Shape::rect_filled(rect, rounding, fill));
    // Borda: 4 segmentos.
    let tl = rect.left_top();
    let tr = rect.right_top();
    let bl = rect.left_bottom();
    let br = rect.right_bottom();
    painter.line_segment([tl, tr], stroke);
    painter.line_segment([tr, br], stroke);
    painter.line_segment([br, bl], stroke);
    painter.line_segment([bl, tl], stroke);
}

/// Aplica um fator de alfa a uma Color32 (0.0 = transparente, 1.0 = opaco).
pub fn color_alpha(color: Color32, alpha: f32) -> Color32 {
    let a = (color.a() as f32 * alpha).clamp(0.0, 255.0) as u8;
    Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), a)
}

/// Conversão de coordenadas isométricas (mundo) para ecrã (2D).
pub struct Iso;

impl Iso {
    pub fn tile_size() -> (f32, f32) {
        (64.0, 32.0)
    }

    /// Converte uma posição isométrica (x, y em unidades de mundo) para Pos2 no ecrã.
    pub fn to_screen(world_x: f32, world_y: f32, offset: Pos2) -> Pos2 {
        let (tw, th) = Self::tile_size();
        let sx = (world_x - world_y) * (tw / 2.0);
        let sy = (world_x + world_y) * (th / 2.0);
        Pos2::new(offset.x + sx, offset.y + sy)
    }
}
