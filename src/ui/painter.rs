//! Vector painting helpers on top of `egui::Painter`.
//! All coordinates are given in a 1280x800 logical design space and scaled
//! uniformly to the actual window size.

use egui::{Align, Align2, Color32, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2};

use crate::ui::theme::{Weight, font};

/// Logical design canvas used by the mockups.
pub const DESIGN_W: f32 = 1280.0;
pub const DESIGN_H: f32 = 800.0;

/// Inter hhea ascent as a fraction of the em size.
pub const ASCENT_RATIO: f32 = 0.96875;
/// Inter cap height as a fraction of the em size.
pub const CAP_RATIO: f32 = 0.7275;

/// Mapping from the logical design space to the window.
#[derive(Clone, Copy, Debug)]
pub struct Design {
    pub origin: Pos2,
    pub scale: f32,
}

impl Design {
    /// Fits the 1280x800 canvas into `viewport`, letterboxing if needed.
    pub fn fit(viewport: Rect) -> Self {
        let scale = (viewport.width() / DESIGN_W)
            .min(viewport.height() / DESIGN_H)
            .max(0.0001);
        let used = Vec2::new(DESIGN_W * scale, DESIGN_H * scale);
        let origin = Pos2::new(
            viewport.center().x - used.x * 0.5,
            viewport.center().y - used.y * 0.5,
        );
        Self { origin, scale }
    }

    /// Converts a design-space point to window coordinates.
    pub fn p(&self, x: f32, y: f32) -> Pos2 {
        Pos2::new(self.origin.x + x * self.scale, self.origin.y + y * self.scale)
    }

    /// Converts a design-space length to window coordinates.
    pub fn len(&self, value: f32) -> f32 {
        value * self.scale
    }

    /// Design-space rectangle converted to window coordinates.
    pub fn rect(&self, x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::from_min_size(self.p(x, y), Vec2::new(w * self.scale, h * self.scale))
    }

    /// Converts window coordinates back to the design space.
    pub fn unproject(&self, pos: Pos2) -> Pos2 {
        Pos2::new(
            (pos.x - self.origin.x) / self.scale,
            (pos.y - self.origin.y) / self.scale,
        )
    }
}

/// Applies an alpha factor (0.0 = transparent, 1.0 = opaque) to a colour.
pub fn color_alpha(color: Color32, alpha: f32) -> Color32 {
    let a = (color.a() as f32 * alpha).clamp(0.0, 255.0) as u8;
    Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), a)
}

/// Result of a button hit-test.
pub struct ClickRegion {
    pub hovered: bool,
    pub clicked: bool,
}

/// Registers a clickable design-space rectangle and updates the cursor.
pub fn click_region(ui: &mut egui::Ui, d: &Design, x: f32, y: f32, w: f32, h: f32) -> ClickRegion {
    let rect = d.rect(x, y, w, h);
    let id = ui.id().with(("click", (x * 4.0) as i32, (y * 4.0) as i32));
    let resp = ui.interact(rect, id, egui::Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    ClickRegion {
        hovered: resp.hovered(),
        clicked: resp.clicked(),
    }
}

/// Fills a rectangle with sharp corners.
pub fn fill_rect(painter: &Painter, d: &Design, x: f32, y: f32, w: f32, h: f32, color: Color32) {
    if w <= 0.0 || h <= 0.0 {
        return;
    }
    painter.add(Shape::rect_filled(d.rect(x, y, w, h), 0.0, color));
}

/// Rectangle outline drawn inside the given bounds.
#[allow(clippy::too_many_arguments)]
pub fn outline_rect(
    painter: &Painter,
    d: &Design,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    color: Color32,
    width: f32,
) {
    painter.add(Shape::rect_stroke(
        d.rect(x, y, w, h),
        0.0,
        Stroke::new(d.len(width), color),
        StrokeKind::Inside,
    ));
}

/// Straight line segment between two design-space points.
#[allow(clippy::too_many_arguments)]
pub fn line(
    painter: &Painter,
    d: &Design,
    x1: f32,
    y1: f32,
    x2: f32,
    y2: f32,
    color: Color32,
    width: f32,
) {
    painter.line_segment([d.p(x1, y1), d.p(x2, y2)], Stroke::new(d.len(width), color));
}

/// Fills an arbitrary simple polygon (concave or convex) using ear clipping.
/// A hairline outline in the same colour feathers the edges.
pub fn fill_polygon(painter: &Painter, d: &Design, points: &[(f32, f32)], color: Color32) {
    let pts: Vec<Pos2> = points.iter().map(|(x, y)| d.p(*x, *y)).collect();
    fill_screen_polygon(painter, &pts, color, true);
}

/// Fills a screen-space simple polygon using ear clipping.
pub fn fill_screen_polygon(painter: &Painter, pts: &[Pos2], color: Color32, feather: bool) {
    if pts.len() < 3 {
        return;
    }
    let mut indices: Vec<usize> = (0..pts.len()).collect();
    let area: f32 = (0..pts.len())
        .map(|i| {
            let a = pts[i];
            let b = pts[(i + 1) % pts.len()];
            a.x * b.y - b.x * a.y
        })
        .sum();
    if area < 0.0 {
        indices.reverse();
    }

    let mut triangles: Vec<[u32; 3]> = Vec::with_capacity(pts.len().saturating_sub(2));
    let mut guard = 0;
    while indices.len() > 3 && guard < 4096 {
        guard += 1;
        let n = indices.len();
        let mut ear_found = false;
        for i in 0..n {
            let i_prev = indices[(i + n - 1) % n];
            let i_cur = indices[i];
            let i_next = indices[(i + 1) % n];
            let a = pts[i_prev];
            let b = pts[i_cur];
            let c = pts[i_next];
            // Only strictly convex corners of a positive-area polygon are ears.
            if cross(a, b, c) <= 1e-6 {
                continue;
            }
            let mut contains = false;
            for &j in &indices {
                if j == i_prev || j == i_cur || j == i_next {
                    continue;
                }
                if point_in_triangle(pts[j], a, b, c) {
                    contains = true;
                    break;
                }
            }
            if contains {
                continue;
            }
            triangles.push([i_prev as u32, i_cur as u32, i_next as u32]);
            indices.remove(i);
            ear_found = true;
            break;
        }
        if !ear_found {
            break;
        }
    }
    if indices.len() == 3 {
        triangles.push([indices[0] as u32, indices[1] as u32, indices[2] as u32]);
    }
    if triangles.is_empty() {
        return;
    }
    let mut mesh = egui::Mesh::default();
    for p in pts {
        mesh.colored_vertex(*p, color);
    }
    for t in triangles {
        mesh.add_triangle(t[0], t[1], t[2]);
    }
    painter.add(Shape::mesh(mesh));
    if feather {
        painter.add(Shape::closed_line(pts.to_vec(), Stroke::new(0.8_f32, color)));
    }
}

fn cross(a: Pos2, b: Pos2, c: Pos2) -> f32 {
    (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)
}

fn point_in_triangle(p: Pos2, a: Pos2, b: Pos2, c: Pos2) -> bool {
    let d1 = cross(a, b, p);
    let d2 = cross(b, c, p);
    let d3 = cross(c, a, p);
    let has_neg = d1 < 0.0 || d2 < 0.0 || d3 < 0.0;
    let has_pos = d1 > 0.0 || d2 > 0.0 || d3 > 0.0;
    !(has_neg && has_pos)
}

/// Open polyline.
pub fn polyline(painter: &Painter, d: &Design, points: &[(f32, f32)], color: Color32, width: f32) {
    if points.len() < 2 {
        return;
    }
    let pts: Vec<Pos2> = points.iter().map(|(x, y)| d.p(*x, *y)).collect();
    painter.add(Shape::line(pts, Stroke::new(d.len(width), color)));
}

/// Closed polyline (outline without fill). Uses design-space coordinates.
pub fn closed_polyline(
    painter: &Painter,
    d: &Design,
    points: &[(f32, f32)],
    color: Color32,
    width: f32,
) {
    if points.len() < 2 {
        return;
    }
    let pts: Vec<Pos2> = points.iter().map(|(x, y)| d.p(*x, *y)).collect();
    painter.add(Shape::closed_line(pts, Stroke::new(d.len(width), color)));
}

/// Outline of a polygon given in screen coordinates.

/// Screen-space polyline.

/// Samples an ellipse outline in window coordinates.
pub fn ellipse_points(
    d: &Design,
    cx: f32,
    cy: f32,
    rx: f32,
    ry: f32,
    segments: usize,
) -> Vec<Pos2> {
    let mut pts = Vec::with_capacity(segments + 1);
    for i in 0..=segments {
        let a = i as f32 / segments as f32 * std::f32::consts::TAU;
        pts.push(d.p(cx + rx * a.cos(), cy + ry * a.sin()));
    }
    pts
}

/// Filled ellipse.
pub fn ellipse_fill(
    painter: &Painter,
    d: &Design,
    cx: f32,
    cy: f32,
    rx: f32,
    ry: f32,
    color: Color32,
) {
    let pts = ellipse_points(d, cx, cy, rx, ry, 72);
    painter.add(Shape::convex_polygon(pts, color, Stroke::NONE));
}

/// Continuous ellipse outline.
#[allow(clippy::too_many_arguments)]
pub fn ellipse_stroke(
    painter: &Painter,
    d: &Design,
    cx: f32,
    cy: f32,
    rx: f32,
    ry: f32,
    color: Color32,
    width: f32,
) {
    let pts = ellipse_points(d, cx, cy, rx, ry, 128);
    painter.add(Shape::line(pts, Stroke::new(d.len(width), color)));
}

/// Dashed ellipse outline.
#[allow(clippy::too_many_arguments)]
pub fn dashed_ellipse(
    painter: &Painter,
    d: &Design,
    cx: f32,
    cy: f32,
    rx: f32,
    ry: f32,
    color: Color32,
    width: f32,
    dash: f32,
    gap: f32,
) {
    let pts = ellipse_points(d, cx, cy, rx, ry, 220);
    dashed_polyline(painter, pts, color, d.len(width), d.len(dash), d.len(gap));
}

/// Dashed straight line in design space.
#[allow(clippy::too_many_arguments)]
pub fn dashed_line(
    painter: &Painter,
    d: &Design,
    x1: f32,
    y1: f32,
    x2: f32,
    y2: f32,
    color: Color32,
    width: f32,
    dash: f32,
    gap: f32,
) {
    dashed_polyline(
        painter,
        vec![d.p(x1, y1), d.p(x2, y2)],
        color,
        d.len(width),
        d.len(dash),
        d.len(gap),
    );
}

/// Dotted straight line (short dashes).
#[allow(clippy::too_many_arguments)]
pub fn dotted_line(
    painter: &Painter,
    d: &Design,
    x1: f32,
    y1: f32,
    x2: f32,
    y2: f32,
    color: Color32,
    width: f32,
    dot: f32,
    gap: f32,
) {
    dashed_line(painter, d, x1, y1, x2, y2, color, width, dot, gap);
}

/// Dashed polyline. `points`, `dash` and `gap` are in window pixels.
/// The dash phase persists across vertices so the pattern stays even on curves.
pub fn dashed_polyline(
    painter: &Painter,
    points: Vec<Pos2>,
    color: Color32,
    width: f32,
    dash: f32,
    gap: f32,
) {
    if points.len() < 2 || dash <= 0.0 {
        return;
    }
    let period = dash + gap;
    if period <= 0.0 {
        return;
    }
    let stroke = Stroke::new(width, color);
    // Position inside the current dash+gap period, starting at the beginning of a dash.
    let mut phase = 0.0_f32;
    for pair in points.windows(2) {
        let a = pair[0];
        let b = pair[1];
        let seg = b - a;
        let seg_len = seg.length();
        if seg_len <= 1e-4 {
            continue;
        }
        let dir = seg / seg_len;
        let mut t = 0.0_f32;
        while t < seg_len - 1e-4 {
            if phase < dash {
                let step = (dash - phase).min(seg_len - t);
                painter.line_segment([a + dir * t, a + dir * (t + step)], stroke);
                t += step;
                phase += step;
                if phase >= dash - 1e-4 {
                    phase = dash;
                }
            } else {
                let step = (period - phase).min(seg_len - t);
                t += step;
                phase += step;
                if phase >= period - 1e-4 {
                    phase = 0.0;
                }
            }
        }
    }
}

/// Point on a quadratic Bezier curve.

/// Screen-space quadratic Bezier sampling helper.

/// Dashed quadratic Bezier curve in design space.
#[allow(clippy::too_many_arguments)]

/// Points of an elliptical arc from `start_deg` to `end_deg` (design space).
pub fn arc_points(
    cx: f32,
    cy: f32,
    rx: f32,
    ry: f32,
    start_deg: f32,
    end_deg: f32,
    steps: usize,
) -> Vec<(f32, f32)> {
    let mut pts = Vec::with_capacity(steps + 1);
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let a = (start_deg + (end_deg - start_deg) * t).to_radians();
        pts.push((cx + rx * a.cos(), cy + ry * a.sin()));
    }
    pts
}

/// Text placed by its baseline, with horizontal alignment in design space.
#[allow(clippy::too_many_arguments)]
pub fn text_baseline(
    painter: &Painter,
    d: &Design,
    x: f32,
    baseline_y: f32,
    align_x: Align,
    text: &str,
    size: f32,
    weight: Weight,
    color: Color32,
) {
    let top = baseline_y - size * ASCENT_RATIO;
    painter.text(
        d.p(x, top),
        Align2([align_x, Align::Min]),
        text,
        font(size * d.scale, weight),
        color,
    );
}

/// Text centred vertically by its capital height around `center_y`.
#[allow(clippy::too_many_arguments)]
pub fn text_cap_center(
    painter: &Painter,
    d: &Design,
    x: f32,
    center_y: f32,
    align_x: Align,
    text: &str,
    size: f32,
    weight: Weight,
    color: Color32,
) {
    let baseline = center_y + size * CAP_RATIO * 0.5;
    text_baseline(painter, d, x, baseline, align_x, text, size, weight, color);
}

/// Text whose capital letters start at `y_cap_top` (ink top for unaccented capitals).
#[allow(clippy::too_many_arguments)]
pub fn text_cap_top(
    painter: &Painter,
    d: &Design,
    x: f32,
    y_cap_top: f32,
    align_x: Align,
    text: &str,
    size: f32,
    weight: Weight,
    color: Color32,
) {
    let baseline = y_cap_top + size * CAP_RATIO;
    text_baseline(painter, d, x, baseline, align_x, text, size, weight, color);
}

/// Rotates the vector `(dx, dy)` around the origin by `angle_rad`.

/// Turns a local polygon (centred on 0,0) into design coordinates, rotating it
/// by `angle_deg` and translating it to `(cx, cy)`.

/// Scales a local polygon around the origin.

/// Offsets a simple polygon inwards by `dist` (miter offset). Works best for
/// mostly convex hulls such as the ship silhouettes.

/// Diamond (rhombus) outline with half-width `hw` and half-height `hh`.
pub fn diamond(cx: f32, cy: f32, hw: f32, hh: f32) -> [(f32, f32); 4] {
    [
        (cx, cy - hh),
        (cx + hw, cy),
        (cx, cy + hh),
        (cx - hw, cy),
    ]
}

/// Filled and outlined diamond.
pub fn diamond_shape(
    painter: &Painter,
    d: &Design,
    cx: f32,
    cy: f32,
    fill_hw: f32,
    fill_hh: f32,
    stroke_hw: f32,
    stroke_hh: f32,
    fill: Color32,
    stroke_color: Color32,
    stroke_width: f32,
) {
    if fill_hw > 0.0 && fill_hh > 0.0 {
        fill_polygon(painter, d, &diamond(cx, cy, fill_hw, fill_hh), fill);
    }
    let outline = diamond(cx, cy, stroke_hw, stroke_hh);
    // Draw as four explicit segments with round joins so the thick stroke
    // keeps crisp mitered corners.
    for i in 0..4 {
        let a = outline[i];
        let b = outline[(i + 1) % 4];
        line(painter, d, a.0, a.1, b.0, b.1, stroke_color, stroke_width);
    }
}
