/// Helpers de pintura vetorial sobre egui::Painter (API egui 0.31).

use egui::{Painter, Pos2, Color32, Stroke, FontId, Align2};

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
            Stroke::new(0.0, Color32::TRANSPARENT),
        ));
    }
}
