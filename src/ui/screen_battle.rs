//! Full interactive battle screen: oblique tactical map with pan/zoom camera,
//! selection and order issuing, sidebar, top bar and combat log.

use egui::{Align, Key, Painter, Sense, Ui};

use crate::game::entities::{
    AirOrder, ContactState, Ship, ShipId, ShipKind, ShipOrder, Side, Squadron, SquadronId,
    SquadronKind, SquadronState,
};
use crate::game::world::{
    ATTACK_RANGE, AWACS_RADAR_RANGE, Command, ContactView, FleetOrder, Formation, LogTone,
    ORBIT_RADIUS, SHIP_RADAR_RANGE, SHIP_TOTAL, STRIKE_RADAR_RANGE, WORLD_HALF, World, dist,
};
use crate::ui::painter::{
    Design, arc_points, click_region, closed_polyline, color_alpha, dashed_ellipse, dashed_line,
    diamond_shape, dotted_line, ellipse_fill, ellipse_stroke, fill_polygon, fill_rect, line,
    outline_rect, polyline, text_baseline, text_cap_center, text_cap_top,
};
use crate::ui::theme::{Theme, Weight};

// ----------------------------------------------------------------------
// Map geometry and camera
// ----------------------------------------------------------------------

/// Map viewport in design coordinates (below the top bar, left of sidebar).
pub const MAP_X0: f32 = 0.0;
pub const MAP_Y0: f32 = 57.0;
pub const MAP_X1: f32 = 980.0;
pub const MAP_Y1: f32 = 663.5;
/// Centre of the map viewport in design coordinates.
pub const MAP_CX: f32 = (MAP_X0 + MAP_X1) * 0.5;
pub const MAP_CY: f32 = (MAP_Y0 + MAP_Y1) * 0.5;
/// Oblique projection scale: design px per world unit at zoom 1.
pub const SX: f32 = 88.4;
pub const SY: f32 = 49.5;
/// Isometric circle stretch (a world circle projects to an ellipse).
const ISO: f32 = std::f32::consts::SQRT_2;

pub const MIN_ZOOM: f32 = 0.35;
pub const MAX_ZOOM: f32 = 1.8;
/// Default zoom fits both fleets (13 world units apart, ~10.3 diagonal units
/// across their rings) inside the 980 px map width with a margin.
pub const DEFAULT_ZOOM: f32 = 0.50;
/// Screen-space (design px) selection radius, independent of zoom.
pub const SELECT_RADIUS: f32 = 18.0;
/// Pointer travel (design px) above which a press becomes a map drag.
const DRAG_THRESHOLD: f32 = 5.0;

/// Camera over the oblique world projection.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    /// World position shown at the centre of the map viewport.
    pub center: (f32, f32),
    /// Zoom factor (clamped to `MIN_ZOOM..=MAX_ZOOM`).
    pub zoom: f32,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            center: (0.0, 0.0),
            zoom: DEFAULT_ZOOM,
        }
    }
}

impl Camera {
    /// Projects a world point to design-space coordinates.
    pub fn world_to_design(&self, w: (f32, f32)) -> (f32, f32) {
        let dx = w.0 - self.center.0;
        let dy = w.1 - self.center.1;
        let kx = SX * self.zoom;
        let ky = SY * self.zoom;
        (MAP_CX + (dx - dy) * kx, MAP_CY + (dx + dy) * ky)
    }

    /// Inverse of [`Camera::world_to_design`].
    pub fn design_to_world(&self, s: (f32, f32)) -> (f32, f32) {
        let a = (s.0 - MAP_CX) / (SX * self.zoom);
        let b = (s.1 - MAP_CY) / (SY * self.zoom);
        (
            self.center.0 + (a + b) * 0.5,
            self.center.1 + (b - a) * 0.5,
        )
    }

    /// Clamps zoom and centre to the allowed range.
    pub fn clamp(&mut self) {
        self.zoom = self.zoom.clamp(MIN_ZOOM, MAX_ZOOM);
        self.center.0 = self.center.0.clamp(-WORLD_HALF, WORLD_HALF);
        self.center.1 = self.center.1.clamp(-WORLD_HALF, WORLD_HALF);
    }

    /// Changes the zoom while keeping the world point under `cursor_design`
    /// fixed on screen.
    pub fn zoom_at(&mut self, cursor_design: (f32, f32), new_zoom: f32) {
        let z = new_zoom.clamp(MIN_ZOOM, MAX_ZOOM);
        let anchor = self.design_to_world(cursor_design);
        let a = (cursor_design.0 - MAP_CX) / (SX * z);
        let b = (cursor_design.1 - MAP_CY) / (SY * z);
        self.center = (anchor.0 - (a + b) * 0.5, anchor.1 - (b - a) * 0.5);
        self.zoom = z;
        self.clamp();
    }

    /// Moves the camera so that `anchor_world` appears under `target_design`.
    pub fn focus_world_at(&mut self, anchor_world: (f32, f32), target_design: (f32, f32)) {
        let a = (target_design.0 - MAP_CX) / (SX * self.zoom);
        let b = (target_design.1 - MAP_CY) / (SY * self.zoom);
        self.center = (anchor_world.0 - (a + b) * 0.5, anchor_world.1 - (b - a) * 0.5);
        self.clamp();
    }

    /// Shifts the view so that world content moves by `(du, dv)` design px.
    pub fn pan_screen(&mut self, du: f32, dv: f32) {
        let kx = SX * self.zoom;
        let ky = SY * self.zoom;
        let dx = (-du / kx - dv / ky) * 0.5;
        let dy = (-dv / ky + du / kx) * 0.5;
        self.center.0 += dx;
        self.center.1 += dy;
        self.clamp();
    }

    /// Half extents (rx, ry) in design px of a world-space circle of radius
    /// `r` under the oblique projection.
    pub fn circle_screen_radius(&self, r: f32) -> (f32, f32) {
        (r * SX * ISO * self.zoom, r * SY * ISO * self.zoom)
    }
}

/// Clamps a world position to the playable square.
pub fn clamp_world(p: (f32, f32)) -> (f32, f32) {
    (
        p.0.clamp(-WORLD_HALF, WORLD_HALF),
        p.1.clamp(-WORLD_HALF, WORLD_HALF),
    )
}

// ----------------------------------------------------------------------
// Selection and orders
// ----------------------------------------------------------------------

/// Current selection in the battle screen.
#[derive(Debug, Clone, PartialEq)]
pub enum Selection {
    None,
    /// All alive own surface ships.
    Fleet,
    /// Individual own ships (one ship or the escorts group).
    Ships(Vec<ShipId>),
    /// One own air squadron.
    Squadron(SquadronId),
}

/// What the next map click will produce.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PickKind {
    Move,
    Attack,
    Patrol,
}

/// UI actions produced by the battle screen during a frame.
#[derive(Debug, Clone, Default)]
pub struct BattleUiAction {
    pub speed: Option<f32>,
    /// Commands for the player, applied by the app after `ui()` returns.
    pub commands: Vec<Command>,
    /// Short feedback line logged by the app (e.g. invalid pick target).
    pub notice: Option<String>,
}

/// Pointer press tracked on the map (click vs drag).
#[derive(Debug, Clone, Copy)]
struct MapPress {
    start_design: (f32, f32),
    anchor_world: (f32, f32),
    moved: bool,
}

pub struct BattleScreen {
    speed: f32,
    camera: Camera,
    selection: Selection,
    pick: Option<PickKind>,
    /// Enemy contact inspected in the sidebar (no orders possible).
    inspect: Option<ShipId>,
    press: Option<MapPress>,
}

impl Default for BattleScreen {
    fn default() -> Self {
        Self {
            speed: 1.0,
            camera: Camera::default(),
            selection: Selection::None,
            pick: None,
            inspect: None,
            press: None,
        }
    }
}

impl BattleScreen {
    /// Full state reset (called when a new scenario starts).
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Informs the screen which speed button is active.
    pub fn set_speed(&mut self, speed: f32) {
        self.speed = speed;
    }

    /// Sets the camera directly (used by the screenshot harness).
    pub fn harness_set_camera(&mut self, center: (f32, f32), zoom: f32) {
        self.camera = Camera { center, zoom };
        self.camera.clamp();
    }

    /// Harness: select the whole fleet.
    pub fn harness_select_fleet(&mut self) {
        self.selection = Selection::Fleet;
        self.pick = None;
        self.inspect = None;
    }

    /// Harness: select the fleet and enter Move pick mode.
    pub fn harness_select_fleet_pick(&mut self) {
        self.selection = Selection::Fleet;
        self.pick = Some(PickKind::Move);
        self.inspect = None;
    }

    /// Harness: select the `index`-th player squadron.
    pub fn harness_select_squadron(&mut self, world: &World, index: usize) {
        if let Some(sq) = world
            .squadrons
            .iter()
            .filter(|s| s.side == Side::Player)
            .nth(index)
        {
            self.selection = Selection::Squadron(sq.id);
            self.pick = None;
            self.inspect = None;
        }
    }

    /// Removes dead or missing units from the selection and cancels picks.
    fn prune(&mut self, world: &World) {
        match &self.selection {
            Selection::None => {}
            Selection::Fleet => {
                if world.alive_ship_count(Side::Player) == 0 {
                    self.selection = Selection::None;
                }
            }
            Selection::Ships(ids) => {
                let alive: Vec<ShipId> = ids
                    .iter()
                    .copied()
                    .filter(|id| world.ship(*id).map_or(false, |s| s.is_alive()))
                    .collect();
                if alive.is_empty() {
                    self.selection = Selection::None;
                } else if alive.len() != ids.len() {
                    self.selection = Selection::Ships(alive);
                }
            }
            Selection::Squadron(id) => {
                if !world
                    .squadron(*id)
                    .map_or(false, |s| s.side == Side::Player && s.is_alive())
                {
                    self.selection = Selection::None;
                }
            }
        }
        if self.selection == Selection::None {
            self.pick = None;
        }
        if let Some(id) = self.inspect {
            let still_live = world
                .contacts(Side::Player)
                .iter()
                .any(|c| !c.ghost && c.ship_id == Some(id));
            if !still_live {
                self.inspect = None;
            }
        }
    }

    /// Alive own ships referenced by `Selection::Ships`.
    fn selected_ship_ids(&self) -> Vec<ShipId> {
        match &self.selection {
            Selection::Ships(ids) => ids.clone(),
            _ => Vec::new(),
        }
    }

    pub fn ui(&mut self, ui: &mut Ui, world: &World, _dt: f32) -> BattleUiAction {
        self.prune(world);
        let d = Design::fit(ui.max_rect());
        let painter = ui.painter().clone();
        let mut action = BattleUiAction::default();

        // Background and panel fills (same chrome as the mockups).
        fill_rect(&painter, &d, 0.0, 0.0, 1280.0, 800.0, Theme::BG_DARK);
        fill_rect(&painter, &d, 0.0, 0.0, 1280.0, 56.0, Theme::PANEL);
        fill_rect(&painter, &d, 980.0, 56.0, 300.0, 744.0, Theme::PANEL);
        fill_rect(&painter, &d, 0.0, 664.0, 980.0, 136.0, Theme::PANEL);

        // Input first so the preview and camera reflect this frame's events.
        let hover_design = self.handle_map_input(ui, &d, world, &mut action);

        let map_rect = d.rect(MAP_X0, MAP_Y0, MAP_X1 - MAP_X0, MAP_Y1 - MAP_Y0);
        let map_painter = painter.with_clip_rect(map_rect);
        self.paint_map(&map_painter, &d, world, hover_design);

        line(&painter, &d, 0.0, 56.0, 1280.0, 56.0, Theme::BORDER, 1.5);
        line(&painter, &d, 980.0, 56.0, 980.0, 800.0, Theme::BORDER, 1.5);
        line(&painter, &d, 0.0, 664.0, 980.0, 664.0, Theme::BORDER, 1.5);

        self.paint_topbar(ui, &painter, &d, world, &mut action);
        self.paint_sidebar(ui, &painter, &d, world, &mut action);
        self.paint_log(&painter, &d, world);

        action
    }

    // ------------------------------------------------------------------
    // Input: camera, clicks, pick mode, keyboard shortcuts
    // ------------------------------------------------------------------

    /// Handles pan/zoom/click/keyboard input. Returns the hovered design
    /// position inside the map (for pick previews).
    fn handle_map_input(
        &mut self,
        ui: &mut Ui,
        d: &Design,
        world: &World,
        action: &mut BattleUiAction,
    ) -> Option<(f32, f32)> {
        let map_rect = d.rect(MAP_X0, MAP_Y0, MAP_X1 - MAP_X0, MAP_Y1 - MAP_Y0);
        let _ = ui.interact(map_rect, ui.id().with("battle_map"), Sense::click_and_drag());

        let pointer = ui.input(|i| i.pointer.interact_pos());
        let ptr_design = pointer.map(|p| {
            let q = d.unproject(p);
            (q.x, q.y)
        });
        let inside_map = ptr_design.map_or(false, |(x, y)| {
            (MAP_X0..=MAP_X1).contains(&x) && (MAP_Y0..=MAP_Y1).contains(&y)
        });
        let (pressed, released, down, secondary, escape) = ui.input(|i| {
            (
                i.pointer.primary_pressed(),
                i.pointer.primary_released(),
                i.pointer.primary_down(),
                i.pointer.secondary_pressed(),
                i.key_pressed(Key::Escape),
            )
        });

        // Escape or right-click cancels the current pick mode.
        if (escape || secondary) && self.pick.is_some() {
            self.pick = None;
        }

        // Press / drag / release on the map.
        if pressed && inside_map {
            if let Some(pd) = ptr_design {
                self.press = Some(MapPress {
                    start_design: pd,
                    anchor_world: self.camera.design_to_world(pd),
                    moved: false,
                });
            }
        }
        if let Some(mut pr) = self.press {
            if let Some(pd) = ptr_design {
                let dist = ((pd.0 - pr.start_design.0).powi(2)
                    + (pd.1 - pr.start_design.1).powi(2))
                .sqrt();
                if !pr.moved && dist > DRAG_THRESHOLD {
                    pr.moved = true;
                }
                if pr.moved && down {
                    // Keep the grabbed world point under the cursor.
                    self.camera.focus_world_at(pr.anchor_world, pd);
                }
                self.press = Some(pr);
            }
            let released_now = released || !down;
            if released_now {
                let press = self.press.take().unwrap_or(pr);
                if released && !press.moved && inside_map {
                    self.on_map_click(world, press.start_design, action);
                }
            }
        }

        // Mouse wheel zoom around the cursor.
        if inside_map {
            if let Some(pd) = ptr_design {
                let scroll = ui.input(|i| i.smooth_scroll_delta.y);
                if scroll.abs() > 0.01 {
                    let factor = (scroll * 0.0018).exp();
                    let nz = self.camera.zoom * factor;
                    self.camera.zoom_at(pd, nz);
                }
            }
        }

        // Keyboard pan (WASD + arrows) and optional +/- zoom.
        let dt = ui.input(|i| i.unstable_dt).clamp(0.0, 0.1);
        let (mut h, mut v) = (0.0_f32, 0.0_f32);
        ui.input(|i| {
            if i.key_down(Key::A) || i.key_down(Key::ArrowLeft) {
                h -= 1.0;
            }
            if i.key_down(Key::D) || i.key_down(Key::ArrowRight) {
                h += 1.0;
            }
            if i.key_down(Key::W) || i.key_down(Key::ArrowUp) {
                v -= 1.0;
            }
            if i.key_down(Key::S) || i.key_down(Key::ArrowDown) {
                v += 1.0;
            }
        });
        if h != 0.0 || v != 0.0 {
            let speed = 420.0 * dt;
            self.camera.pan_screen(-h * speed, -v * speed);
        }
        let (zoom_in, zoom_out, home) = ui.input(|i| {
            (
                i.key_pressed(Key::Plus) || i.key_pressed(Key::Equals),
                i.key_pressed(Key::Minus),
                i.key_pressed(Key::Home),
            )
        });
        if zoom_in || zoom_out {
            let factor = if zoom_in { 1.12 } else { 1.0 / 1.12 };
            self.camera
                .zoom_at((MAP_CX, MAP_CY), self.camera.zoom * factor);
        }
        if home {
            let target = world
                .alive_carrier(Side::Player)
                .map(|s| s.pos)
                .or_else(|| world.fleet_anchor(Side::Player))
                .unwrap_or((0.0, 0.0));
            self.camera.center = target;
            self.camera.clamp();
        }

        // Cursor feedback while over the map.
        if inside_map {
            let icon = if self.press.map_or(false, |p| p.moved) {
                egui::CursorIcon::Grabbing
            } else if self.pick.is_some() {
                egui::CursorIcon::Crosshair
            } else if let Some(pd) = ptr_design {
                let over_unit = nearest_own_ship(world, &self.camera, pd, SELECT_RADIUS).is_some()
                    || nearest_own_squadron(world, &self.camera, pd, SELECT_RADIUS).is_some()
                    || nearest_live_contact(world, &self.camera, pd, SELECT_RADIUS).is_some();
                if over_unit {
                    egui::CursorIcon::PointingHand
                } else {
                    egui::CursorIcon::Grab
                }
            } else {
                egui::CursorIcon::Grab
            };
            ui.ctx().set_cursor_icon(icon);
        }

        if inside_map { ptr_design } else { None }
    }

    /// Handles a primary click on the map in design coordinates.
    fn on_map_click(&mut self, world: &World, click: (f32, f32), action: &mut BattleUiAction) {
        let raw = self.camera.design_to_world(click);
        let dest = clamp_world(raw);
        if let Some(pick) = self.pick.take() {
            let target = nearest_live_contact(world, &self.camera, click, 20.0);
            match (&self.selection, pick) {
                (Selection::Fleet, PickKind::Move) => {
                    action.commands.push(Command::FleetMove { dest });
                }
                (Selection::Fleet, PickKind::Attack) => match target {
                    Some(t) => action.commands.push(Command::FleetAttack { target: t }),
                    None => action.notice = Some("Alvo inválido.".to_string()),
                },
                (Selection::Ships(_), PickKind::Move) => {
                    let ids = self.selected_ship_ids();
                    let n = ids.len();
                    if n == 1 {
                        action.commands.push(Command::ShipMove { ship: ids[0], dest });
                    } else {
                        for (i, id) in ids.into_iter().enumerate() {
                            let a = i as f32 / n as f32 * std::f32::consts::TAU;
                            let slot = clamp_world((dest.0 + a.cos() * 0.65, dest.1 + a.sin() * 0.65));
                            action.commands.push(Command::ShipMove { ship: id, dest: slot });
                        }
                    }
                }
                (Selection::Ships(_), PickKind::Attack) => match target {
                    Some(t) => {
                        for id in self.selected_ship_ids() {
                            action.commands.push(Command::ShipAttack { ship: id, target: t });
                        }
                    }
                    None => action.notice = Some("Alvo inválido.".to_string()),
                },
                (Selection::Squadron(id), PickKind::Patrol) => {
                    action.commands.push(Command::SquadronOrder {
                        squadron: *id,
                        order: AirOrder::Patrol { pos: dest },
                    });
                }
                (Selection::Squadron(id), PickKind::Attack) => {
                    let is_strike = world
                        .squadron(*id)
                        .map_or(false, |s| s.kind == SquadronKind::Strike);
                    if is_strike {
                        let order = match target {
                            Some(t) => AirOrder::AttackShip { target: t },
                            None => AirOrder::AttackArea { pos: dest },
                        };
                        action
                            .commands
                            .push(Command::SquadronOrder { squadron: *id, order });
                    } else {
                        action.notice = Some("Alvo inválido.".to_string());
                    }
                }
                _ => {}
            }
            return;
        }

        // Idle: select nearest own ship or airborne squadron, else inspect an
        // enemy contact, else clear the selection.
        self.inspect = None;
        if let Some(id) = nearest_own_ship(world, &self.camera, click, SELECT_RADIUS) {
            self.selection = Selection::Ships(vec![id]);
        } else if let Some(id) = nearest_own_squadron(world, &self.camera, click, SELECT_RADIUS) {
            self.selection = Selection::Squadron(id);
        } else if let Some(id) = nearest_live_contact(world, &self.camera, click, SELECT_RADIUS) {
            self.selection = Selection::None;
            self.inspect = Some(id);
        } else {
            self.selection = Selection::None;
        }
    }
}

// ----------------------------------------------------------------------
// Pure hit-testing helpers (screen-space, zoom-invariant)
// ----------------------------------------------------------------------

/// Nearest alive own ship within `radius` design px of `design_pos`.
pub fn nearest_own_ship(
    world: &World,
    cam: &Camera,
    design_pos: (f32, f32),
    radius: f32,
) -> Option<ShipId> {
    let mut best: Option<(f32, ShipId)> = None;
    for s in &world.ships {
        if s.side != Side::Player || !s.is_alive() {
            continue;
        }
        let p = cam.world_to_design(s.pos);
        let d = ((p.0 - design_pos.0).powi(2) + (p.1 - design_pos.1).powi(2)).sqrt();
        if d <= radius && best.map_or(true, |b| d < b.0) {
            best = Some((d, s.id));
        }
    }
    best.map(|b| b.1)
}

/// Nearest own airborne squadron within `radius` design px.
pub fn nearest_own_squadron(
    world: &World,
    cam: &Camera,
    design_pos: (f32, f32),
    radius: f32,
) -> Option<SquadronId> {
    let mut best: Option<(f32, SquadronId)> = None;
    for sq in &world.squadrons {
        if sq.side != Side::Player || !sq.is_alive() || !sq.is_airborne() {
            continue;
        }
        let p = cam.world_to_design(sq.pos);
        let d = ((p.0 - design_pos.0).powi(2) + (p.1 - design_pos.1).powi(2)).sqrt();
        if d <= radius && best.map_or(true, |b| d < b.0) {
            best = Some((d, sq.id));
        }
    }
    best.map(|b| b.1)
}

/// Live enemy contact (with a known `ship_id`) nearest to `design_pos`.
pub fn nearest_live_contact(
    world: &World,
    cam: &Camera,
    design_pos: (f32, f32),
    radius: f32,
) -> Option<ShipId> {
    let mut best: Option<(f32, ShipId)> = None;
    for c in world.contacts(Side::Player) {
        if c.ghost {
            continue;
        }
        let Some(id) = c.ship_id else {
            continue;
        };
        let p = cam.world_to_design(c.pos);
        let d = ((p.0 - design_pos.0).powi(2) + (p.1 - design_pos.1).powi(2)).sqrt();
        if d <= radius && best.map_or(true, |b| d < b.0) {
            best = Some((d, id));
        }
    }
    best.map(|b| b.1)
}

// ----------------------------------------------------------------------
// Map painting
// ----------------------------------------------------------------------

/// Carrier hull (bow at +x, forward/lateral in world units).
const CARRIER_HULL: [(f32, f32); 7] = [
    (0.46, 0.0),
    (0.28, -0.115),
    (-0.34, -0.115),
    (-0.46, -0.055),
    (-0.46, 0.055),
    (-0.34, 0.115),
    (0.28, 0.115),
];
const DESTROYER_HULL: [(f32, f32); 6] = [
    (0.32, 0.0),
    (0.10, -0.095),
    (-0.28, -0.085),
    (-0.21, 0.0),
    (-0.28, 0.085),
    (0.10, 0.095),
];
const FRIGATE_HULL: [(f32, f32); 6] = [
    (0.25, 0.0),
    (0.06, -0.072),
    (-0.20, -0.066),
    (-0.15, 0.0),
    (-0.20, 0.066),
    (0.06, 0.072),
];
/// Small fighter silhouette used for strike planes.
const PLANE_HULL: [(f32, f32); 8] = [
    (0.23, 0.0),
    (0.06, -0.13),
    (-0.05, -0.04),
    (-0.16, -0.13),
    (-0.20, 0.0),
    (-0.16, 0.13),
    (-0.05, 0.04),
    (0.06, 0.13),
];
/// AWACS swept-wing aircraft silhouette.
const AWACS_HULL: [(f32, f32); 10] = [
    (0.46, 0.0),
    (0.20, -0.13),
    (0.0, -0.31),
    (-0.18, -0.29),
    (-0.26, -0.10),
    (-0.14, 0.0),
    (-0.26, 0.10),
    (-0.18, 0.29),
    (0.0, 0.31),
    (0.20, 0.13),
];
/// Formation offsets of the four strike planes (forward, lateral).
const PLANE_OFFSETS: [(f32, f32); 4] = [
    (0.38, 0.30),
    (0.0, -0.30),
    (-0.38, 0.30),
    (-0.76, -0.30),
];

/// Design-px world scale factor for icons that should not shrink too much.
fn icon_scale(cam: &Camera) -> f32 {
    (cam.zoom / 0.5).clamp(0.65, 1.7)
}

/// Altitude offset (design px, straight up) for airborne icons.
fn altitude_px(cam: &Camera) -> f32 {
    18.0 * (cam.zoom / 0.5).clamp(0.55, 1.5)
}

fn local_point_world(origin: (f32, f32), heading_deg: f32, local: (f32, f32)) -> (f32, f32) {
    let (s, c) = heading_deg.to_radians().sin_cos();
    (
        origin.0 + local.0 * c - local.1 * s,
        origin.1 + local.0 * s + local.1 * c,
    )
}

/// Projects a local (forward, lateral) shape at `origin`/`heading` to design
/// coordinates, optionally shifted by a screen offset.
fn project_shape(
    cam: &Camera,
    origin: (f32, f32),
    heading_deg: f32,
    local: &[(f32, f32)],
    offset: (f32, f32),
) -> Vec<(f32, f32)> {
    local
        .iter()
        .map(|l| {
            let w = local_point_world(origin, heading_deg, *l);
            let p = cam.world_to_design(w);
            (p.0 + offset.0, p.1 + offset.1)
        })
        .collect()
}

fn label_fits(x: f32, text: &str, size: f32) -> bool {
    let w = text.chars().count() as f32 * size * 0.56;
    x >= MAP_X0 + 4.0 && x + w < MAP_X1 - 4.0
}

/// Picks a vertical position near `base_y` that does not overlap any already
/// placed label rectangle. Returns the label rect when it fits inside the map.
fn place_label(
    x: f32,
    base_y: f32,
    text: &str,
    size: f32,
    placed: &[(f32, f32, f32, f32)],
) -> Option<(f32, f32, f32, f32)> {
    // 0.66em per character is a conservative estimate for the Inter labels.
    let w = text.chars().count() as f32 * size * 0.66;
    if x < MAP_X0 + 4.0 || x + w >= MAP_X1 - 4.0 {
        return None;
    }
    for &dy in &[0.0_f32, 11.0, 22.0, -11.0, 33.0, -22.0] {
        let y = base_y + dy;
        if y < MAP_Y0 + 4.0 || y + size > MAP_Y1 - 4.0 {
            continue;
        }
        let rect = (x, y, x + w, y + size);
        if !placed.iter().any(|r| rects_overlap(rect, *r)) {
            return Some(rect);
        }
    }
    None
}

/// Axis-aligned rectangle overlap test `(x0, y0, x1, y1)`.
fn rects_overlap(a: (f32, f32, f32, f32), b: (f32, f32, f32, f32)) -> bool {
    a.0 < b.2 && b.0 < a.2 && a.1 < b.3 && b.1 < a.3
}

fn in_map_margin(p: (f32, f32), margin: f32) -> bool {
    p.0 >= MAP_X0 - margin
        && p.0 <= MAP_X1 + margin
        && p.1 >= MAP_Y0 - margin
        && p.1 <= MAP_Y1 + margin
}

fn draw_brackets(
    painter: &Painter,
    d: &Design,
    cx: f32,
    cy: f32,
    hw: f32,
    hh: f32,
    len: f32,
    color: egui::Color32,
    width: f32,
) {
    for (sx, sy) in [(-1.0_f32, -1.0_f32), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
        let x = cx + sx * hw;
        let y = cy + sy * hh;
        line(painter, d, x, y, x - sx * len, y, color, width);
        line(painter, d, x, y, x, y - sy * len, color, width);
    }
}

fn draw_crosshair(
    painter: &Painter,
    d: &Design,
    x: f32,
    y: f32,
    color: egui::Color32,
    label: &str,
) {
    ellipse_stroke(painter, d, x, y, 7.5, 4.4, color, 1.4);
    line(painter, d, x - 12.0, y, x - 7.5, y, color, 1.4);
    line(painter, d, x + 7.5, y, x + 12.0, y, color, 1.4);
    line(painter, d, x, y - 8.5, x, y - 4.4, color, 1.4);
    line(painter, d, x, y + 4.4, x, y + 8.5, color, 1.4);
    // Label sits centred under the marker so it clears ship names, which are
    // drawn to the right of the hulls when an order destination sits on them.
    let size = 9.0;
    let w = label.chars().count() as f32 * size * 0.56;
    let lx = (x - w * 0.5).clamp(MAP_X0 + 4.0, (MAP_X1 - 4.0 - w).max(MAP_X0 + 4.0));
    let below_y = y + 9.5;
    let ly = if below_y + size <= MAP_Y1 - 4.0 {
        below_y
    } else {
        y - 14.0
    };
    if !label.is_empty() && label_fits(lx, label, size) {
        text_cap_top(
            painter,
            d,
            lx,
            ly,
            Align::Min,
            label,
            size,
            Weight::Medium,
            color,
        );
    }
}

fn draw_route(
    painter: &Painter,
    d: &Design,
    from: (f32, f32),
    to: (f32, f32),
    color: egui::Color32,
) {
    dashed_line(painter, d, from.0, from.1, to.0, to.1, color, 1.3, 6.0, 5.0);
}

impl BattleScreen {
    fn selection_has_ship(&self, id: ShipId) -> bool {
        match &self.selection {
            Selection::Fleet => true,
            Selection::Ships(ids) => ids.contains(&id),
            _ => false,
        }
    }

    fn single_selected_ship(&self, id: ShipId) -> bool {
        match &self.selection {
            Selection::Ships(ids) => ids.len() == 1 && ids[0] == id,
            _ => false,
        }
    }

    /// Reference point of the current selection for order route lines.
    fn selection_origin(&self, world: &World) -> Option<(f32, f32)> {
        match &self.selection {
            Selection::Fleet => world.fleet_anchor(Side::Player),
            Selection::Ships(ids) => ids
                .first()
                .and_then(|id| world.ship(*id))
                .map(|s| s.pos),
            Selection::Squadron(id) => world.squadron(*id).map(|s| s.pos),
            Selection::None => None,
        }
    }

    fn paint_map(
        &self,
        painter: &Painter,
        d: &Design,
        world: &World,
        hover: Option<(f32, f32)>,
    ) {
        // Isometric grid every 3 world units, clipped to the world square.
        for k in -6..=6 {
            let v = k as f32 * 3.0;
            let color = if k == 0 { Theme::BORDER_DIM } else { Theme::GRID };
            let (a, b) = (self.camera.world_to_design((v, -WORLD_HALF)), self.camera.world_to_design((v, WORLD_HALF)));
            line(painter, d, a.0, a.1, b.0, b.1, color, 1.0);
            let (a, b) = (self.camera.world_to_design((-WORLD_HALF, v)), self.camera.world_to_design((WORLD_HALF, v)));
            line(painter, d, a.0, a.1, b.0, b.1, color, 1.0);
        }
        // World boundary square in world space.
        let boundary: Vec<(f32, f32)> = [
            (-WORLD_HALF, -WORLD_HALF),
            (WORLD_HALF, -WORLD_HALF),
            (WORLD_HALF, WORLD_HALF),
            (-WORLD_HALF, WORLD_HALF),
        ]
        .iter()
        .map(|p| self.camera.world_to_design(*p))
        .collect();
        closed_polyline(painter, d, &boundary, color_alpha(Theme::BORDER, 0.85), 1.2);

        // Radar coverage rings.
        for ship in &world.ships {
            if ship.side != Side::Player || !ship.is_alive() {
                continue;
            }
            let p = self.camera.world_to_design(ship.pos);
            let (rx, ry) = self.camera.circle_screen_radius(SHIP_RADAR_RANGE);
            if !in_map_margin(p, rx.max(ry)) {
                continue;
            }
            let selected = self.selection_has_ship(ship.id);
            let color = if selected {
                color_alpha(Theme::CYAN, 0.42)
            } else {
                color_alpha(Theme::BORDER, 0.55)
            };
            ellipse_stroke(painter, d, p.0, p.1, rx, ry, color, 1.0);
        }
        for sq in &world.squadrons {
            if sq.side != Side::Player
                || !sq.is_alive()
                || !sq.is_airborne()
                || sq.kind != SquadronKind::Awacs
            {
                continue;
            }
            let p = self.camera.world_to_design(sq.pos);
            let (rx, ry) = self.camera.circle_screen_radius(AWACS_RADAR_RANGE);
            if !in_map_margin(p, rx.max(ry) * 0.5) && (p.0 + rx < MAP_X0 || p.0 - rx > MAP_X1) {
                continue;
            }
            let selected = self.selection == Selection::Squadron(sq.id);
            let color = color_alpha(Theme::CYAN, if selected { 0.95 } else { 0.62 });
            dashed_ellipse(painter, d, p.0, p.1, rx, ry, color, if selected { 1.6 } else { 1.2 }, 6.0, 5.0);
        }

        // Orders of the selected units and pick previews.
        self.paint_orders(painter, d, world, hover);

        // Own surface ships (selected last so they sit on top).
        for pass in 0..2 {
            for ship in &world.ships {
                if ship.side != Side::Player || !ship.is_alive() {
                    continue;
                }
                let selected = self.selection_has_ship(ship.id);
                if (pass == 1) != selected {
                    continue;
                }
                self.paint_ship(painter, d, world, ship);
            }
        }

        // Own airborne squadrons.
        for sq in &world.squadrons {
            if sq.side != Side::Player || !sq.is_alive() || !sq.is_airborne() {
                continue;
            }
            self.paint_squadron(painter, d, world, sq);
        }

        // Enemy contact picture (labels step around ship names and stack so
        // nearby contacts stay legible).
        let mut contact_labels = self.ship_label_rects(world);
        for contact in world.contacts(Side::Player) {
            if let Some(rect) =
                self.paint_contact(painter, d, world, &contact, &contact_labels)
            {
                contact_labels.push(rect);
            }
        }

        // Explosions.
        for e in &world.explosions {
            let t = (e.age / e.duration).clamp(0.0, 1.0);
            let p = self.camera.world_to_design(e.pos);
            if !in_map_margin(p, 40.0) {
                continue;
            }
            let k = icon_scale(&self.camera);
            let r = (4.0 + 24.0 * t) * k;
            let alpha = 1.0 - t;
            ellipse_stroke(painter, d, p.0, p.1, r, r * 0.56, color_alpha(Theme::ORANGE, alpha * 0.95), 2.0);
            ellipse_stroke(painter, d, p.0, p.1, r * 0.55, r * 0.31, color_alpha(Theme::YELLOW, alpha * 0.85), 1.4);
            ellipse_fill(painter, d, p.0, p.1, r * 0.22, r * 0.12, color_alpha(Theme::ORANGE, alpha * 0.4));
        }
    }

    fn paint_ship(&self, painter: &Painter, d: &Design, world: &World, ship: &Ship) {
        let p = self.camera.world_to_design(ship.pos);
        if !in_map_margin(p, 60.0) {
            return;
        }
        let selected = self.selection_has_ship(ship.id);
        let single = self.single_selected_ship(ship.id);
        let _ = world;
        let k = icon_scale(&self.camera);

        // Motion trail.
        if ship.trail_len >= 2 {
            for i in 1..ship.trail_len {
                let a = self.camera.world_to_design(ship.trail[i - 1]);
                let b = self.camera.world_to_design(ship.trail[i]);
                let alpha = 0.34 * (1.0 - i as f32 / ship.trail_len as f32);
                line(painter, d, a.0, a.1, b.0, b.1, color_alpha(Theme::CYAN, alpha), 1.3);
            }
        }

        // Hull silhouette.
        let hull = match ship.kind {
            ShipKind::Carrier => &CARRIER_HULL[..],
            ShipKind::Destroyer => &DESTROYER_HULL[..],
            ShipKind::Frigate => &FRIGATE_HULL[..],
        };
        let pts = project_shape(&self.camera, ship.pos, ship.heading, hull, (0.0, 0.0));
        fill_polygon(painter, d, &pts, Theme::SHIP_FILL);
        if ship.damage_flash > 0.0 {
            let f = (ship.damage_flash / 0.45).clamp(0.0, 1.0);
            let flash = if f > 0.55 { Theme::PALE } else { Theme::ORANGE };
            fill_polygon(painter, d, &pts, color_alpha(flash, 0.72 * f));
        }
        let outline = if selected { Theme::CYAN_LIGHT } else { Theme::CYAN };
        closed_polyline(painter, d, &pts, outline, if selected { 2.0 } else { 1.5 });

        // Selection brackets.
        let hw = match ship.kind {
            ShipKind::Carrier => 21.0,
            ShipKind::Destroyer => 16.0,
            ShipKind::Frigate => 13.5,
        } * k;
        if selected {
            draw_brackets(painter, d, p.0, p.1, hw, 11.0 * k, 4.5, Theme::CYAN_LIGHT, 1.6);
        }

        // HP micro-bar.
        let frac = ship.hp_fraction();
        let bar_w = if single { 28.0 } else { 22.0 };
        let bar_y = p.1 + 10.0 * k;
        fill_rect(painter, d, p.0 - bar_w * 0.5, bar_y, bar_w, 2.6, Theme::TRACK);
        if frac > 0.0 {
            let color = if frac < 0.5 { Theme::ORANGE } else { Theme::CYAN };
            fill_rect(painter, d, p.0 - bar_w * 0.5, bar_y, bar_w * frac, 2.6, color);
        }
        if single {
            text_cap_top(
                painter,
                d,
                p.0,
                bar_y + 5.0,
                Align::Center,
                &format!("{:.0}/{:.0}", ship.hp.max(0.0), ship.max_hp),
                8.4,
                Weight::Medium,
                Theme::PALE,
            );
        }

        // Label.
        let lx = p.0 + hw + 3.0;
        if label_fits(lx, ship.name, 9.6) {
            text_cap_top(
                painter,
                d,
                lx,
                p.1 - 7.5,
                Align::Min,
                ship.name,
                9.6,
                if selected { Weight::Medium } else { Weight::Regular },
                if selected { Theme::PALE } else { color_alpha(Theme::PALE, 0.9) },
            );
        }
    }

    /// Approximate design-space rectangles of visible own-ship names, used to
    /// keep enemy contact labels from landing on top of them.
    fn ship_label_rects(&self, world: &World) -> Vec<(f32, f32, f32, f32)> {
        let mut rects = Vec::new();
        let k = icon_scale(&self.camera);
        for ship in &world.ships {
            if ship.side != Side::Player || !ship.is_alive() {
                continue;
            }
            let p = self.camera.world_to_design(ship.pos);
            if !in_map_margin(p, 60.0) {
                continue;
            }
            let hw = match ship.kind {
                ShipKind::Carrier => 21.0,
                ShipKind::Destroyer => 16.0,
                ShipKind::Frigate => 13.5,
            } * k;
            let x = p.0 + hw + 3.0;
            let size = 9.6_f32;
            let w = ship.name.chars().count() as f32 * size * 0.66;
            rects.push((x, p.1 - 7.5, x + w, p.1 - 7.5 + size));
        }
        rects
    }

    /// Approximate design-space rectangles of the visible contact labels, used
    /// to keep squadron labels from landing on top of them.
    fn contact_label_rects(&self, world: &World) -> Vec<(f32, f32, f32, f32)> {
        let mut rects = Vec::new();
        for contact in world.contacts(Side::Player) {
            let p = self.camera.world_to_design(contact.pos);
            if !in_map_margin(p, 80.0) {
                continue;
            }
            let k = icon_scale(&self.camera);
            let (x, y, text, size) = if contact.ghost {
                (
                    p.0 + 19.0,
                    p.1 - 5.0,
                    format!("? contacto · há {:.0}s", contact.age),
                    9.2_f32,
                )
            } else {
                match contact.state {
                    ContactState::Confirmed => {
                        let carrier = contact.kind == Some(ShipKind::Carrier);
                        let hw = if carrier { 8.8 } else { 6.4 } * k * 1.25;
                        let name = contact.name.unwrap_or("Contacto").to_string();
                        (p.0 + hw + 5.0, p.1 - 7.0, name, 9.8_f32)
                    }
                    ContactState::Uncertain => (p.0 + 20.0, p.1 - 5.0, "? contacto".to_string(), 9.4_f32),
                }
            };
            let w = text.chars().count() as f32 * size * 0.66;
            rects.push((x, y, x + w, y + size));
        }
        rects
    }

    fn paint_squadron(&self, painter: &Painter, d: &Design, world: &World, sq: &Squadron) {
        let p = self.camera.world_to_design(sq.pos);
        if !in_map_margin(p, 80.0) {
            return;
        }
        let alt = altitude_px(&self.camera);
        let k = icon_scale(&self.camera);
        let selected = self.selection == Selection::Squadron(sq.id);
        let icon_center = (p.0, p.1 - alt);

        match sq.kind {
            SquadronKind::Strike => {
                // Faint trail at altitude.
                if sq.trail_len >= 2 {
                    for i in 1..sq.trail_len {
                        let a = self.camera.world_to_design(sq.trail[i - 1]);
                        let b = self.camera.world_to_design(sq.trail[i]);
                        let alpha = 0.3 * (1.0 - i as f32 / sq.trail_len as f32);
                        dotted_line(painter, d, a.0, a.1 - alt, b.0, b.1 - alt, color_alpha(Theme::CYAN, alpha), 1.2, 2.0, 2.6);
                    }
                }
                // Each surviving plane is drawn at its own formation station:
                // a small dart lifted by the altitude offset, with a subtle
                // stem and sea shadow underneath.
                let mut dart_bounds: Option<(f32, f32, f32, f32)> = None;
                let mut shadow_max_y = p.1;
                for (idx, plane) in sq.planes.iter().enumerate() {
                    if !plane.is_alive() {
                        continue;
                    }
                    let off = PLANE_OFFSETS[idx % PLANE_OFFSETS.len()];
                    let sea_world = local_point_world(sq.pos, sq.heading, off);
                    let sea = self.camera.world_to_design(sea_world);
                    let top = (sea.0, sea.1 - alt);
                    dotted_line(painter, d, sea.0, sea.1 - 1.0, top.0, top.1 + 1.5, color_alpha(Theme::CYAN, 0.30), 0.9, 1.3, 2.6);
                    ellipse_stroke(painter, d, sea.0, sea.1, 4.6 * k, 2.4 * k, color_alpha(Theme::CYAN, 0.34), 0.9);
                    ellipse_fill(painter, d, sea.0, sea.1 - 0.5, 4.6 * k, 2.4 * k, color_alpha(Theme::CYAN, 0.07));
                    let dart = project_shape(&self.camera, sea_world, sq.heading, &PLANE_HULL, (0.0, -alt));
                    fill_polygon(painter, d, &dart, if selected { Theme::CYAN_LIGHT } else { Theme::CYAN });
                    for (x, y) in &dart {
                        dart_bounds = Some(match dart_bounds {
                            Some((x0, y0, x1, y1)) => (x0.min(*x), y0.min(*y), x1.max(*x), y1.max(*y)),
                            None => (*x, *y, *x, *y),
                        });
                    }
                    shadow_max_y = shadow_max_y.max(sea.1 + 2.4 * k);
                }
                let (x0, y0, x1, y1) = dart_bounds.unwrap_or((
                    icon_center.0 - 8.0,
                    icon_center.1 - 8.0,
                    icon_center.0 + 8.0,
                    icon_center.1 + 8.0,
                ));
                let cx = (x0 + x1) * 0.5;
                if selected {
                    draw_brackets(
                        painter,
                        d,
                        cx,
                        (y0 + y1) * 0.5,
                        (x1 - x0) * 0.5 + 6.0,
                        (y1 - y0) * 0.5 + 5.0,
                        5.0,
                        Theme::CYAN_LIGHT,
                        1.7,
                    );
                }
                // Cluster label: centred above the formation, or below the
                // sea shadows when a contact label is in the way.
                let label = format!("{} · {:.0}% · {} mísseis", sq.name, sq.fuel, sq.missiles);
                let size = 9.4_f32;
                let w = label.chars().count() as f32 * size * 0.66;
                let lx = (cx - w * 0.5).clamp(MAP_X0 + 4.0, (MAP_X1 - 4.0 - w).max(MAP_X0 + 4.0));
                let above_y = y0 - 18.0;
                let below_y = shadow_max_y + 8.0;
                let reserved = self.contact_label_rects(world);
                let hits = |top: f32| {
                    reserved
                        .iter()
                        .any(|r| rects_overlap((lx, top, lx + w, top + size), *r))
                };
                let ly = if above_y >= MAP_Y0 + 4.0 && !hits(above_y) {
                    above_y
                } else if below_y + size <= MAP_Y1 - 4.0 && !hits(below_y) {
                    below_y
                } else {
                    above_y.max(MAP_Y0 + 4.0)
                };
                if label_fits(lx, &label, size) {
                    text_cap_top(
                        painter,
                        d,
                        lx,
                        ly,
                        Align::Min,
                        &label,
                        size,
                        if selected { Weight::Medium } else { Weight::Regular },
                        if selected { Theme::PALE } else { color_alpha(Theme::CYAN_LIGHT, 0.95) },
                    );
                }
            }
            SquadronKind::Awacs => {
                // Sea shadow and stem.
                dotted_line(painter, d, p.0, p.1, icon_center.0, icon_center.1 + 8.0, color_alpha(Theme::CYAN, 0.55), 1.1, 1.8, 2.4);
                ellipse_stroke(painter, d, p.0, p.1, 11.0 * k, 5.6 * k, color_alpha(Theme::CYAN, 0.5), 1.1);
                // Radar arcs above the aircraft.
                for (i, r) in [15.0_f32, 23.0, 31.0].iter().enumerate() {
                    let pts = arc_points(icon_center.0, icon_center.1, r * k, r * k, -155.0, -25.0, 24);
                    let alpha = if selected { 0.85 } else { 0.55 } - i as f32 * 0.13;
                    polyline(painter, d, &pts, color_alpha(Theme::CYAN, alpha.max(0.15)), 1.3);
                }
                // Aircraft icon.
                let hull = project_shape(&self.camera, sq.pos, sq.heading, &AWACS_HULL, (0.0, -alt));
                fill_polygon(painter, d, &hull, Theme::SHIP_FILL);
                closed_polyline(painter, d, &hull, if selected { Theme::CYAN_LIGHT } else { Theme::CYAN }, 1.8);
                let label = format!("{} · radar {:.0}", sq.name, AWACS_RADAR_RANGE);
                let lx = p.0 + 28.0;
                if label_fits(lx, &label, 9.4) {
                    text_cap_top(
                        painter,
                        d,
                        lx,
                        icon_center.1 - 5.0,
                        Align::Min,
                        &label,
                        9.4,
                        if selected { Weight::Medium } else { Weight::Regular },
                        if selected { Theme::PALE } else { color_alpha(Theme::CYAN_LIGHT, 0.95) },
                    );
                }
                if selected {
                    draw_brackets(painter, d, icon_center.0, icon_center.1, 30.0 * k, 17.0 * k, 5.0, Theme::CYAN_LIGHT, 1.7);
                }
            }
        }
    }

    fn paint_contact(
        &self,
        painter: &Painter,
        d: &Design,
        world: &World,
        contact: &ContactView,
        placed: &[(f32, f32, f32, f32)],
    ) -> Option<(f32, f32, f32, f32)> {
        let p = self.camera.world_to_design(contact.pos);
        if !in_map_margin(p, 80.0) {
            return None;
        }
        let k = icon_scale(&self.camera);
        let inspected = !contact.ghost && contact.ship_id.is_some() && contact.ship_id == self.inspect;
        if contact.ghost {
            let color = color_alpha(Theme::YELLOW, 0.55);
            dashed_ellipse(painter, d, p.0, p.1, 15.0 * k, 8.6 * k, color, 1.2, 4.0, 4.0);
            let square = [
                (p.0 - 4.0, p.1 - 4.0),
                (p.0 + 4.0, p.1 - 4.0),
                (p.0 + 4.0, p.1 + 4.0),
                (p.0 - 4.0, p.1 + 4.0),
            ];
            closed_polyline(painter, d, &square, color, 1.4);
            let label = format!("? contacto · há {:.0}s", contact.age);
            let rect = place_label(p.0 + 19.0, p.1 - 5.0, &label, 9.2, placed);
            if let Some((lx, ly, _, _)) = rect {
                text_cap_top(painter, d, lx, ly, Align::Min, &label, 9.2, Weight::Regular, color);
            }
            if inspected {
                draw_brackets(painter, d, p.0, p.1, 17.0 * k, 11.0 * k, 4.5, color_alpha(Theme::PALE, 0.7), 1.4);
            }
            return rect;
        }
        match contact.state {
            ContactState::Confirmed => {
                let carrier = contact.kind == Some(ShipKind::Carrier);
                let hw = if carrier { 8.8 } else { 6.4 } * k * 1.25;
                let hh = if carrier { 8.4 } else { 6.2 } * k * 1.25;
                diamond_shape(
                    painter,
                    d,
                    p.0,
                    p.1,
                    hw,
                    hh,
                    hw + 2.2,
                    hh + 2.2,
                    Theme::ORANGE_FILL,
                    Theme::ORANGE,
                    1.8,
                );
                if carrier {
                    let inner = [
                        (p.0, p.1 - hh * 0.42),
                        (p.0 + hw * 0.42, p.1),
                        (p.0, p.1 + hh * 0.42),
                        (p.0 - hw * 0.42, p.1),
                    ];
                    fill_polygon(painter, d, &inner, color_alpha(Theme::ORANGE, 0.85));
                }
                if let Some(id) = contact.ship_id {
                    if let Some(ship) = world.ship(id) {
                        let frac = ship.hp_fraction();
                        let bar_y = p.1 + hh + 4.0;
                        fill_rect(painter, d, p.0 - 13.0, bar_y, 26.0, 2.6, Theme::TRACK);
                        if frac > 0.0 {
                            fill_rect(painter, d, p.0 - 13.0, bar_y, 26.0 * frac, 2.6, Theme::ORANGE);
                        }
                    }
                }
                let name = contact.name.unwrap_or("Contacto");
                let rect = place_label(p.0 + hw + 5.0, p.1 - 7.0, name, 9.8, placed);
                if let Some((lx, ly, _, _)) = rect {
                    text_cap_top(painter, d, lx, ly, Align::Min, name, 9.8, Weight::Medium, Theme::ORANGE);
                }
                if inspected {
                    draw_brackets(painter, d, p.0, p.1, hw + 7.0, hh + 6.0, 5.0, Theme::PALE, 1.6);
                }
                rect
            }
            ContactState::Uncertain => {
                let color = Theme::YELLOW;
                dashed_ellipse(painter, d, p.0, p.1, 16.0 * k, 9.0 * k, color_alpha(color, 0.85), 1.3, 5.0, 4.0);
                let h = 4.4;
                let square = [
                    (p.0 - h, p.1 - h),
                    (p.0 + h, p.1 - h),
                    (p.0 + h, p.1 + h),
                    (p.0 - h, p.1 + h),
                ];
                closed_polyline(painter, d, &square, color, 1.5);
                text_cap_center(painter, d, p.0, p.1 - 0.2, Align::Center, "?", 8.6, Weight::SemiBold, color);
                let rect = place_label(p.0 + 20.0, p.1 - 5.0, "? contacto", 9.4, placed);
                if let Some((lx, ly, _, _)) = rect {
                    text_cap_top(painter, d, lx, ly, Align::Min, "? contacto", 9.4, Weight::Regular, color);
                }
                if inspected {
                    draw_brackets(painter, d, p.0, p.1, 18.0 * k, 11.0 * k, 4.5, Theme::PALE, 1.5);
                }
                rect
            }
        }
    }
}

// ----------------------------------------------------------------------
// Order overlays and pick previews
// ----------------------------------------------------------------------

impl BattleScreen {
    fn paint_orders(
        &self,
        painter: &Painter,
        d: &Design,
        world: &World,
        hover: Option<(f32, f32)>,
    ) {
        let overlay = color_alpha(Theme::CYAN_LIGHT, 0.88);
        let attack_color = color_alpha(Theme::ORANGE, 0.95);
        match &self.selection {
            Selection::Fleet => {
                let anchor = world.fleet_anchor(Side::Player);
                let order = world.fleets[Side::Player.index()].order;
                match order {
                    FleetOrder::Move { dest } => {
                        if let Some(a) = anchor {
                            self.draw_destination(painter, d, a, dest, overlay, "Destino");
                        }
                    }
                    FleetOrder::Attack { target } => {
                        if let Some(tp) = world.known_enemy_pos(Side::Player, target) {
                            let tp = self.camera.world_to_design(tp);
                            if let Some(a) = anchor {
                                let ap = self.camera.world_to_design(a);
                                draw_route(painter, d, ap, tp, attack_color);
                            }
                            self.draw_target(painter, d, tp, attack_color, "Alvo");
                        }
                    }
                    FleetOrder::Hold => {}
                }
            }
            Selection::Ships(ids) => {
                for id in ids {
                    let Some(ship) = world.ship(*id) else {
                        continue;
                    };
                    match ship.individual {
                        Some(ShipOrder::Move { dest }) => {
                            self.draw_destination(painter, d, ship.pos, dest, overlay, "Destino");
                        }
                        Some(ShipOrder::AttackShip { target }) => {
                            if let Some(tp) = world.known_enemy_pos(Side::Player, target) {
                                let sp = self.camera.world_to_design(ship.pos);
                                let tp = self.camera.world_to_design(tp);
                                draw_route(painter, d, sp, tp, attack_color);
                                self.draw_target(painter, d, tp, attack_color, "Alvo");
                            }
                        }
                        None => {}
                    }
                }
            }
            Selection::Squadron(id) => {
                if let Some(sq) = world.squadron(*id) {
                    if sq.is_airborne() && sq.is_alive() {
                        let sp = self.camera.world_to_design(sq.pos);
                        let sp_air = (sp.0, sp.1 - altitude_px(&self.camera));
                        let (rx, ry) = self.camera.circle_screen_radius(ORBIT_RADIUS);
                        match sq.order {
                            AirOrder::Patrol { pos } => {
                                let p = self.camera.world_to_design(pos);
                                let p = (
                                    p.0.clamp(MAP_X0 + 8.0, MAP_X1 - 8.0),
                                    p.1.clamp(MAP_Y0 + 8.0, MAP_Y1 - 8.0),
                                );
                                // While already orbiting, skip the tiny approach
                                // stub so only the orbit ring remains.
                                if dist(sq.pos, pos) > ORBIT_RADIUS * 1.4 {
                                    draw_route(painter, d, sp_air, p, overlay);
                                }
                                dashed_ellipse(
                                    painter,
                                    d,
                                    p.0,
                                    p.1,
                                    rx,
                                    ry,
                                    color_alpha(overlay, 0.65),
                                    1.2,
                                    4.0,
                                    4.0,
                                );
                                // Label sits below the orbit ring, clear of the
                                // aircraft and shadow cluster.
                                let label = "Patrulha";
                                let size = 9.0_f32;
                                let w = label.chars().count() as f32 * size * 0.66;
                                let lx = (p.0 - w * 0.5)
                                    .clamp(MAP_X0 + 4.0, (MAP_X1 - 4.0 - w).max(MAP_X0 + 4.0));
                                let ly = (p.1 + ry + 7.0).min(MAP_Y1 - 12.0);
                                text_cap_top(
                                    painter,
                                    d,
                                    lx,
                                    ly,
                                    Align::Min,
                                    label,
                                    size,
                                    Weight::Medium,
                                    overlay,
                                );
                            }
                            AirOrder::AttackShip { target } => {
                                let tp = world
                                    .known_enemy_pos(Side::Player, target)
                                    .unwrap_or(sq.target_pos);
                                let tp = self.camera.world_to_design(tp);
                                draw_route(painter, d, sp_air, tp, attack_color);
                                self.draw_target(painter, d, tp, attack_color, "Alvo");
                            }
                            AirOrder::AttackArea { pos } => {
                                let p = self.camera.world_to_design(pos);
                                let (arx, ary) = self.camera.circle_screen_radius(ATTACK_RANGE);
                                draw_route(painter, d, sp_air, p, attack_color);
                                dashed_ellipse(painter, d, p.0, p.1, arx * 1.25, ary * 1.25, attack_color, 1.3, 4.0, 4.0);
                                draw_crosshair(painter, d, p.0, p.1, attack_color, "Área");
                            }
                            AirOrder::Return => {
                                if let Some(ap) = world.alive_carrier(Side::Player).map(|c| c.pos) {
                                    self.draw_destination(painter, d, sq.pos, ap, overlay, "Regresso");
                                }
                            }
                        }
                    }
                }
            }
            Selection::None => {}
        }

        // Pick-mode preview at the hovered world position.
        if let (Some(pick), Some(hd)) = (self.pick, hover) {
            let hw = clamp_world(self.camera.design_to_world(hd));
            let hp = self.camera.world_to_design(hw);
            let origin = self.selection_origin(world).map(|o| self.camera.world_to_design(o));
            let preview = color_alpha(Theme::CYAN_LIGHT, 0.95);
            let target = nearest_live_contact(world, &self.camera, hd, 20.0);
            match pick {
                PickKind::Move => {
                    if let Some(o) = origin {
                        draw_route(painter, d, o, hp, color_alpha(preview, 0.8));
                    }
                    draw_crosshair(painter, d, hp.0, hp.1, preview, "Destino");
                }
                PickKind::Patrol => {
                    if let Some(o) = origin {
                        draw_route(painter, d, o, hp, color_alpha(preview, 0.8));
                    }
                    let (rx, ry) = self.camera.circle_screen_radius(ORBIT_RADIUS);
                    dashed_ellipse(painter, d, hp.0, hp.1, rx, ry, preview, 1.3, 4.0, 4.0);
                    draw_crosshair(painter, d, hp.0, hp.1, preview, "");
                    let label = "Patrulha";
                    let size = 9.0_f32;
                    let w = label.chars().count() as f32 * size * 0.66;
                    let lx = (hp.0 - w * 0.5)
                        .clamp(MAP_X0 + 4.0, (MAP_X1 - 4.0 - w).max(MAP_X0 + 4.0));
                    let ly = (hp.1 + ry + 7.0).min(MAP_Y1 - 12.0);
                    text_cap_top(
                        painter,
                        d,
                        lx,
                        ly,
                        Align::Min,
                        label,
                        size,
                        Weight::Medium,
                        preview,
                    );
                }
                PickKind::Attack => {
                    if let Some(t) = target {
                        if let Some(tp) = world.known_enemy_pos(Side::Player, t) {
                            let tp = self.camera.world_to_design(tp);
                            if let Some(o) = origin {
                                draw_route(painter, d, o, tp, attack_color);
                            }
                            self.draw_target(painter, d, tp, Theme::YELLOW, "Alvo");
                        }
                    } else {
                        let is_strike = matches!(
                            &self.selection,
                            Selection::Squadron(id)
                                if world.squadron(*id).map_or(false, |s| s.kind == SquadronKind::Strike)
                        );
                        if is_strike {
                            let (rx, ry) = self.camera.circle_screen_radius(ATTACK_RANGE);
                            if let Some(o) = origin {
                                draw_route(painter, d, o, hp, color_alpha(attack_color, 0.8));
                            }
                            dashed_ellipse(painter, d, hp.0, hp.1, rx * 1.25, ry * 1.25, attack_color, 1.3, 4.0, 4.0);
                            draw_crosshair(painter, d, hp.0, hp.1, attack_color, "Área");
                        } else {
                            let muted = color_alpha(Theme::MUTED, 0.9);
                            draw_crosshair(painter, d, hp.0, hp.1, muted, "Sem alvo");
                        }
                    }
                }
            }
        }
    }

    fn draw_destination(
        &self,
        painter: &Painter,
        d: &Design,
        from_world: (f32, f32),
        dest_world: (f32, f32),
        color: egui::Color32,
        label: &str,
    ) {
        let a = self.camera.world_to_design(from_world);
        let b = self.camera.world_to_design(dest_world);
        let b = (b.0.clamp(MAP_X0 + 8.0, MAP_X1 - 8.0), b.1.clamp(MAP_Y0 + 8.0, MAP_Y1 - 8.0));
        draw_route(painter, d, a, b, color);
        draw_crosshair(painter, d, b.0, b.1, color, label);
    }

    /// Draws a target bracket at design-space position `p`, clamped inside
    /// the map bounds (callers project world positions to design first).
    fn draw_target(
        &self,
        painter: &Painter,
        d: &Design,
        p: (f32, f32),
        color: egui::Color32,
        label: &str,
    ) {
        let p = (p.0.clamp(MAP_X0 + 10.0, MAP_X1 - 10.0), p.1.clamp(MAP_Y0 + 10.0, MAP_Y1 - 10.0));
        draw_brackets(painter, d, p.0, p.1, 16.0, 13.0, 6.0, color, 1.8);
        if label_fits(p.0 + 19.0, label, 9.2) {
            text_cap_top(painter, d, p.0 + 19.0, p.1 - 15.0, Align::Min, label, 9.2, Weight::Medium, color);
        }
    }
}

// ----------------------------------------------------------------------
// Chrome: top bar, sidebar, combat log
// ----------------------------------------------------------------------

fn formation_label(formation: Formation) -> &'static str {
    match formation {
        Formation::Ring => "Em anel",
        Formation::Column => "Em coluna",
    }
}

fn pick_banner(pick: PickKind) -> &'static str {
    match pick {
        PickKind::Move => "Mover — clique no destino no mapa · Esc cancela",
        PickKind::Attack => "Atacar — clique num contacto inimigo · Esc cancela",
        PickKind::Patrol => "Patrulhar — clique no ponto de patrulha · Esc cancela",
    }
}

fn pick_short_hint(pick: PickKind) -> &'static str {
    match pick {
        PickKind::Move => "Clique no destino · Esc cancela.",
        PickKind::Attack => "Clique num contacto · Esc cancela.",
        PickKind::Patrol => "Clique no ponto de patrulha · Esc cancela.",
    }
}

fn ship_state(world: &World, ship: &Ship) -> &'static str {
    match ship.individual {
        Some(ShipOrder::Move { .. }) => "Em movimento",
        Some(ShipOrder::AttackShip { .. }) => "Em ataque",
        None => match world.fleets[Side::Player.index()].order {
            FleetOrder::Move { .. } => "Em movimento",
            FleetOrder::Attack { .. } => "Em ataque",
            FleetOrder::Hold => "Em espera",
        },
    }
}

fn squadron_short_status(sq: &Squadron) -> String {
    match sq.state {
        SquadronState::Hangar { ready_in } if ready_in > 0.0 => {
            format!("hangar · {:.0}s", ready_in.ceil())
        }
        SquadronState::Hangar { .. } => "hangar · pronto".to_string(),
        SquadronState::Airborne => match sq.order {
            AirOrder::Return => "em voo · regresso".to_string(),
            AirOrder::Patrol { .. } => "em voo · patrulha".to_string(),
            AirOrder::AttackShip { .. } => "em voo · ataque".to_string(),
            AirOrder::AttackArea { .. } => "em voo · ataque à área".to_string(),
        },
    }
}

fn squadron_long_status(sq: &Squadron) -> String {
    match sq.state {
        SquadronState::Hangar { ready_in } if ready_in > 0.0 => {
            format!("Em hangar · pronto em {:.0}s", ready_in.ceil())
        }
        SquadronState::Hangar { .. } => "Em hangar · pronto".to_string(),
        SquadronState::Airborne => match sq.order {
            AirOrder::Return => "Em voo · Regresso".to_string(),
            AirOrder::Patrol { .. } => "Em voo · Patrulha".to_string(),
            AirOrder::AttackShip { .. } => "Em voo · Ataque".to_string(),
            AirOrder::AttackArea { .. } => "Em voo · Ataque à área".to_string(),
        },
    }
}

fn hp_color(frac: f32) -> egui::Color32 {
    if frac < 0.5 { Theme::ORANGE } else { Theme::CYAN }
}

#[allow(clippy::too_many_arguments)]
fn paint_button(
    ui: &mut Ui,
    painter: &Painter,
    d: &Design,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    label: &str,
    size: f32,
    active: bool,
    enabled: bool,
) -> bool {
    let region = click_region(ui, d, x, y, w, h);
    let (fill, outline, text_color, width) = if !enabled {
        (Theme::TRACK, Theme::BORDER_DIM, Theme::MUTED, 1.0)
    } else if active {
        (Theme::ACTIVE_FILL, Theme::CYAN, Theme::PALE, 1.5)
    } else if region.hovered {
        (Theme::PALE_HOVER, Theme::CYAN, Theme::INK, 1.0)
    } else {
        (Theme::PALE, Theme::CYAN, Theme::INK, 1.0)
    };
    fill_rect(painter, d, x, y, w, h, fill);
    outline_rect(painter, d, x, y, w, h, outline, width);
    text_cap_center(painter, d, x + w * 0.5, y + h * 0.5, Align::Center, label, size, Weight::Medium, text_color);
    enabled && region.clicked
}

impl BattleScreen {
    fn paint_topbar(
        &self,
        ui: &mut Ui,
        painter: &Painter,
        d: &Design,
        world: &World,
        action: &mut BattleUiAction,
    ) {
        text_baseline(painter, d, 20.0, 33.0, Align::Min, "Operação Maré Alta", 15.74, Weight::Bold, Theme::PALE);
        text_baseline(
            painter,
            d,
            220.0,
            33.6,
            Align::Min,
            "Objetivo: afundar o PA inimigo ou toda a frota de superfície",
            12.8,
            Weight::Medium,
            Theme::MUTED,
        );
        text_baseline(painter, d, 842.0, 33.3, Align::Max, &world.clock_text(), 12.3, Weight::Regular, Theme::MUTED);

        let labels = ["0.5×", "1×", "2×", "4×"];
        let values = [0.5_f32, 1.0, 2.0, 4.0];
        let speed = self.speed;
        for i in 0..4 {
            let x = 870.0 + 46.0 * i as f32;
            let region = click_region(ui, d, x, 13.0, 40.0, 32.0);
            if region.clicked {
                action.speed = Some(values[i]);
            }
            let active = (speed - values[i]).abs() < 0.01;
            let fill = if active {
                Theme::CYAN
            } else if region.hovered {
                Theme::PALE_HOVER
            } else {
                Theme::PALE
            };
            fill_rect(painter, d, x, 13.0, 40.0, 32.0, fill);
            outline_rect(painter, d, x, 13.0, 40.0, 32.0, Theme::CYAN, 1.0);
            text_baseline(painter, d, x + 20.0, 33.4, Align::Center, labels[i], 12.0, Weight::Medium, Theme::INK);
        }
    }

    fn paint_sidebar(
        &mut self,
        ui: &mut Ui,
        painter: &Painter,
        d: &Design,
        world: &World,
        action: &mut BattleUiAction,
    ) {
        let x0 = 1000.0;
        let w = 260.0;
        let col2 = 1133.5;
        let col_w = 126.5;

        text_baseline(painter, d, 1000.5, 88.8, Align::Min, "Operações", 15.7, Weight::Bold, Theme::PALE);

        // ---- Quick-select chips (2 columns x 3 rows) ----
        let carrier = world.alive_carrier(Side::Player).map(|s| s.id);
        let escorts: Vec<ShipId> = world
            .ships
            .iter()
            .filter(|s| s.side == Side::Player && s.kind != ShipKind::Carrier && s.is_alive())
            .map(|s| s.id)
            .collect();
        let player_sqs: Vec<(SquadronId, &'static str)> = world
            .squadrons
            .iter()
            .filter(|s| s.side == Side::Player)
            .map(|s| (s.id, s.name))
            .collect();

        enum ChipTarget {
            Fleet,
            Ship(ShipId),
            Ships(Vec<ShipId>),
            Squadron(SquadronId),
        }
        struct Chip {
            label: String,
            x: f32,
            y: f32,
            active: bool,
            enabled: bool,
            target: ChipTarget,
        }
        let mut chips: Vec<Chip> = Vec::with_capacity(6);
        let fleet_active = self.selection == Selection::Fleet;
        chips.push(Chip {
            label: "Frota".to_string(),
            x: x0,
            y: 100.0,
            active: fleet_active,
            enabled: world.alive_ship_count(Side::Player) > 0,
            target: ChipTarget::Fleet,
        });
        chips.push(Chip {
            label: "PA".to_string(),
            x: col2,
            y: 100.0,
            active: matches!(&self.selection, Selection::Ships(ids) if ids.len() == 1 && Some(ids[0]) == carrier),
            enabled: carrier.is_some(),
            target: ChipTarget::Ship(carrier.unwrap_or(ShipId(0))),
        });
        chips.push(Chip {
            label: "Escoltas".to_string(),
            x: x0,
            y: 131.0,
            active: matches!(&self.selection, Selection::Ships(ids) if !escorts.is_empty() && *ids == escorts),
            enabled: !escorts.is_empty(),
            target: ChipTarget::Ships(escorts.clone()),
        });
        let sq_labels = ["Falcão 1", "Falcão 2", "Sentinela"];
        let mut sq_targets: Vec<(SquadronId, &'static str)> = player_sqs.iter().take(3).copied().collect();
        while sq_targets.len() < 3 {
            sq_targets.push((SquadronId(0), ""));
        }
        for (i, (id, name)) in sq_targets.iter().enumerate() {
            let (cx, cy) = match i {
                0 => (col2, 131.0),
                1 => (x0, 162.0),
                _ => (col2, 162.0),
            };
            let exists = *id != SquadronId(0);
            let label = if *name != "" { (*name).to_string() } else { sq_labels[i].to_string() };
            chips.push(Chip {
                label,
                x: cx,
                y: cy,
                active: exists && self.selection == Selection::Squadron(*id),
                enabled: exists,
                target: ChipTarget::Squadron(*id),
            });
        }
        let mut chosen: Option<Selection> = None;
        for chip in &chips {
            let clicked = paint_button(
                ui,
                painter,
                d,
                chip.x,
                chip.y,
                col_w,
                25.0,
                &chip.label,
                10.8,
                chip.active,
                chip.enabled,
            );
            if clicked {
                chosen = Some(match &chip.target {
                    ChipTarget::Fleet => Selection::Fleet,
                    ChipTarget::Ship(id) => Selection::Ships(vec![*id]),
                    ChipTarget::Ships(ids) => Selection::Ships(ids.clone()),
                    ChipTarget::Squadron(id) => Selection::Squadron(*id),
                });
            }
        }
        if let Some(sel) = chosen {
            self.selection = sel;
            self.pick = None;
            self.inspect = None;
        }

        // ---- Selection summary ----
        text_baseline(painter, d, x0, 207.0, Align::Min, "Seleção", 12.2, Weight::SemiBold, Theme::MUTED);
        let pick = self.pick;
        let selection = self.selection.clone();

        let draw_hp_bar = |y: f32, frac: f32, color: egui::Color32, height: f32| {
            fill_rect(painter, d, x0, y, w, height, Theme::TRACK);
            if frac > 0.0 {
                fill_rect(painter, d, x0, y, w * frac.clamp(0.0, 1.0), height, color);
            }
        };

        match &selection {
            Selection::None => {
                if let Some(id) = self.inspect {
                    let contact = world
                        .contacts(Side::Player)
                        .into_iter()
                        .find(|c| !c.ghost && c.ship_id == Some(id));
                    if let Some(c) = contact {
                        if c.state == ContactState::Confirmed {
                            let ship = world.ship(id);
                            let name = ship.map_or("Contacto", |s| s.name);
                            text_baseline(painter, d, x0, 230.0, Align::Min, name, 12.2, Weight::Medium, Theme::ORANGE);
                            let kind = ship.map_or("", |s| s.kind.label_pt());
                            text_baseline(painter, d, x0, 247.0, Align::Min, &format!("{kind} · confirmado"), 10.6, Weight::Regular, Theme::MUTED);
                            if let Some(s) = ship {
                                draw_hp_bar(253.0, s.hp_fraction(), Theme::ORANGE, 7.0);
                                text_baseline(
                                    painter, d, x0, 277.0, Align::Min,
                                    &format!("HP {:.0}/{:.0} · contacto inimigo", s.hp.max(0.0), s.max_hp),
                                    10.6, Weight::Regular, Theme::MUTED,
                                );
                            }
                        } else {
                            text_baseline(painter, d, x0, 230.0, Align::Min, "Contacto incerto", 12.2, Weight::Medium, Theme::YELLOW);
                            text_baseline(painter, d, x0, 247.0, Align::Min, "Identidade por confirmar", 10.6, Weight::Regular, Theme::MUTED);
                            text_baseline(painter, d, x0, 264.0, Align::Min, "Aproxime para identificar.", 10.6, Weight::Regular, Theme::MUTED);
                        }
                    }
                } else {
                    text_baseline(painter, d, x0, 230.0, Align::Min, "Sem seleção", 12.2, Weight::Medium, Theme::PALE);
                    text_baseline(painter, d, x0, 248.0, Align::Min, "Clique numa unidade no mapa", 10.6, Weight::Regular, Theme::MUTED);
                    text_baseline(painter, d, x0, 264.0, Align::Min, "ou use os botões acima.", 10.6, Weight::Regular, Theme::MUTED);
                }
            }
            Selection::Fleet => {
                let alive = world.alive_ship_count(Side::Player);
                let hp: f32 = world.ships.iter().filter(|s| s.side == Side::Player && s.is_alive()).map(|s| s.hp.max(0.0)).sum();
                let max_hp: f32 = world.ships.iter().filter(|s| s.side == Side::Player).map(|s| s.max_hp).sum();
                text_baseline(painter, d, x0, 230.0, Align::Min, &format!("Frota · {alive}/{} navios", SHIP_TOTAL), 12.2, Weight::Medium, Theme::PALE);
                let frac = if max_hp > 0.0 { hp / max_hp } else { 0.0 };
                draw_hp_bar(237.0, frac, hp_color(frac), 7.0);
                text_baseline(painter, d, x0, 264.0, Align::Min, &format!("HP {hp:.0} de {max_hp:.0}"), 10.6, Weight::Regular, Theme::MUTED);
                text_baseline(painter, d, x0, 281.0, Align::Min, &format!("Formação: {}", formation_label(world.formation(Side::Player))), 10.6, Weight::Regular, Theme::MUTED);
            }
            Selection::Ships(ids) if ids.len() == 1 => {
                if let Some(ship) = world.ship(ids[0]) {
                    text_baseline(painter, d, x0, 230.0, Align::Min, ship.name, 12.2, Weight::Medium, Theme::PALE);
                    text_baseline(painter, d, x0, 247.0, Align::Min, &format!("{} · {}", ship.kind.label_pt(), ship_state(world, ship)), 10.6, Weight::Regular, Theme::MUTED);
                    draw_hp_bar(253.0, ship.hp_fraction(), hp_color(ship.hp_fraction()), 7.0);
                    let nums = format!("HP {:.0}/{:.0} · {:.1} nós", ship.hp.max(0.0), ship.max_hp, ship.speed).replace('.', ",");
                    text_baseline(painter, d, x0, 277.0, Align::Min, &nums, 10.6, Weight::Regular, Theme::MUTED);
                    if let Some(ShipOrder::Move { dest }) = ship.individual {
                        let s = format!("Ordem: mover para {:.1}, {:.1}", dest.0, dest.1).replace('.', ",");
                        text_baseline(painter, d, x0, 294.0, Align::Min, &s, 10.2, Weight::Regular, Theme::MUTED);
                    }
                }
            }
            Selection::Ships(ids) => {
                let alive: Vec<&Ship> = ids.iter().filter_map(|id| world.ship(*id)).filter(|s| s.is_alive()).collect();
                let hp: f32 = alive.iter().map(|s| s.hp.max(0.0)).sum();
                let max_hp: f32 = alive.iter().map(|s| s.max_hp).sum();
                let escorts = alive.iter().all(|s| s.kind != ShipKind::Carrier) && alive.len() == 4;
                let label = if escorts { "Escoltas" } else { "Grupo" };
                text_baseline(painter, d, x0, 230.0, Align::Min, &format!("{label} · {} navios", alive.len()), 12.2, Weight::Medium, Theme::PALE);
                let frac = if max_hp > 0.0 { hp / max_hp } else { 0.0 };
                draw_hp_bar(237.0, frac, hp_color(frac), 7.0);
                text_baseline(painter, d, x0, 264.0, Align::Min, &format!("HP {hp:.0} de {max_hp:.0}"), 10.6, Weight::Regular, Theme::MUTED);
                text_baseline(painter, d, x0, 281.0, Align::Min, &format!("Formação: {}", formation_label(world.formation(Side::Player))), 10.6, Weight::Regular, Theme::MUTED);
            }
            Selection::Squadron(id) => {
                if let Some(sq) = world.squadron(*id) {
                    let kind_label = if sq.kind == SquadronKind::Strike { "Ataque" } else { "AWACS" };
                    text_baseline(painter, d, x0, 230.0, Align::Min, &format!("{} · {kind_label}", sq.name), 12.2, Weight::Medium, Theme::PALE);
                    text_baseline(painter, d, x0, 247.0, Align::Min, &squadron_long_status(sq), 10.6, Weight::Regular, Theme::MUTED);
                    let planes_text = if sq.kind == SquadronKind::Strike {
                        format!("Aviões {}/{}", sq.alive_planes(), sq.planes.len())
                    } else {
                        format!("Avião {}/{}", sq.alive_planes(), sq.planes.len())
                    };
                    text_baseline(
                        painter, d, x0, 264.0, Align::Min,
                        &format!("{planes_text} · Combustível {:.0}%", sq.fuel),
                        10.6, Weight::Regular, Theme::MUTED,
                    );
                    let detail = if sq.kind == SquadronKind::Strike {
                        format!("Mísseis {} · Radar {:.1}", sq.missiles, STRIKE_RADAR_RANGE).replace('.', ",")
                    } else {
                        format!("Radar {:.0} · sem mísseis", AWACS_RADAR_RANGE)
                    };
                    text_baseline(painter, d, x0, 281.0, Align::Min, &detail, 10.6, Weight::Regular, Theme::MUTED);
                }
            }
        }

        // ---- Context order buttons (2 x 2) ----
        let has_live_target = world
            .contacts(Side::Player)
            .iter()
            .any(|c| !c.ghost && c.ship_id.is_some());
        let surface = matches!(&selection, Selection::Fleet)
            || matches!(&selection, Selection::Ships(ids) if ids.iter().any(|id| world.ship(*id).map_or(false, |s| s.is_alive())));
        let squadron = match &selection {
            Selection::Squadron(id) => world.squadron(*id),
            _ => None,
        };
        let strike = squadron.map_or(false, |s| s.kind == SquadronKind::Strike);
        let awacs = squadron.map_or(false, |s| s.kind == SquadronKind::Awacs);
        let airborne = squadron.map_or(false, |s| s.is_airborne());
        let hangar_wait = squadron.map_or(false, |s| match s.state {
            SquadronState::Hangar { ready_in } => {
                ready_in > 0.0 || world.launch_cooldown(Side::Player) > 0.0
            }
            SquadronState::Airborne => false,
        });

        let move_label = if surface || selection == Selection::None { "Mover" } else { "Patrulhar" };
        let move_enabled = surface || (squadron.is_some() && !hangar_wait);
        let move_active = match pick {
            Some(PickKind::Move) => surface,
            Some(PickKind::Patrol) => squadron.is_some(),
            _ => false,
        };
        if paint_button(ui, painter, d, x0, 318.0, col_w, 30.0, move_label, 11.2, move_active, move_enabled) {
            self.pick = Some(if surface { PickKind::Move } else { PickKind::Patrol });
        }
        let attack_enabled = (surface || strike) && has_live_target && !hangar_wait;
        let attack_active = pick == Some(PickKind::Attack);
        if paint_button(ui, painter, d, col2, 318.0, col_w, 30.0, "Atacar", 11.2, attack_active, attack_enabled) {
            self.pick = Some(PickKind::Attack);
        }
        let return_enabled = squadron.is_some() && airborne;
        if paint_button(ui, painter, d, x0, 353.0, col_w, 30.0, "Regressar", 11.2, false, return_enabled) {
            if let Some(sq) = squadron {
                action.commands.push(Command::SquadronOrder {
                    squadron: sq.id,
                    order: AirOrder::Return,
                });
                self.pick = None;
            }
        }
        if paint_button(ui, painter, d, col2, 353.0, col_w, 30.0, "Cancelar", 11.2, false, pick.is_some()) {
            self.pick = None;
        }

        // One-line context hint under the order buttons.
        let hint: &str = if let Some(p) = pick {
            pick_short_hint(p)
        } else if surface {
            if !has_live_target { "Sem alvos detetados para atacar." } else { "Mover: destino · Atacar: contacto inimigo." }
        } else if strike {
            if hangar_wait { "Esquadrilha em preparação." }
            else if !has_live_target { "Sem alvos detetados para atacar." }
            else { "Patrulhar lança · Atacar escolhe alvo." }
        } else if awacs {
            if hangar_wait { "Esquadrilha em preparação." } else { "AWACS: só patrulhar e regressar." }
        } else {
            "Selecione uma unidade para dar ordens."
        };
        text_baseline(painter, d, x0, 402.0, Align::Min, hint, 10.4, Weight::Regular, Theme::MUTED);

        // ---- Surface group list ----
        text_baseline(painter, d, x0, 430.0, Align::Min, "Grupo naval", 15.2, Weight::SemiBold, Theme::PALE);
        for (i, ship) in world.ships.iter().filter(|s| s.side == Side::Player).take(5).enumerate() {
            let top = 436.0 + 30.0 * i as f32;
            let alive = ship.is_alive();
            let region = click_region(ui, d, 994.0, top, 272.0, 28.0);
            if region.clicked && alive {
                self.selection = Selection::Ships(vec![ship.id]);
                self.pick = None;
                self.inspect = None;
            }
            if self.selection_has_ship(ship.id) && (matches!(&selection, Selection::Fleet) || matches!(&selection, Selection::Ships(ids) if ids.contains(&ship.id))) {
                fill_rect(painter, d, 993.0, top + 3.0, 3.0, 21.0, Theme::CYAN);
            }
            let suffix = if !alive {
                if ship.is_feminine() { " · afundada" } else { " · afundado" }
            } else if ship.hp_fraction() < 0.5 {
                if ship.is_feminine() { " · atingida" } else { " · atingido" }
            } else {
                ""
            };
            let label = format!("{}{}", ship.name, suffix);
            let color = if alive { Theme::PALE } else { Theme::MUTED };
            text_baseline(painter, d, 1000.5, top + 11.5, Align::Min, &label, 11.4, Weight::Regular, color);
            fill_rect(painter, d, 1000.0, top + 17.0, 260.0, 5.5, Theme::TRACK);
            let frac = ship.hp_fraction();
            if frac > 0.0 {
                fill_rect(painter, d, 1000.0, top + 17.0, 260.0 * frac, 5.5, hp_color(frac));
            }
        }

        // ---- Air squadrons list ----
        text_baseline(painter, d, x0, 609.0, Align::Min, "Esquadrilhas", 15.2, Weight::SemiBold, Theme::PALE);
        for (i, sq) in world.squadrons.iter().filter(|s| s.side == Side::Player).take(3).enumerate() {
            let top = 616.0 + 34.0 * i as f32;
            let selected = selection == Selection::Squadron(sq.id);
            let region = click_region(ui, d, 994.0, top, 272.0, 33.0);
            if region.clicked {
                self.selection = Selection::Squadron(sq.id);
                self.pick = None;
                self.inspect = None;
            }
            if selected {
                fill_rect(painter, d, 993.0, top + 3.0, 3.0, 26.0, Theme::CYAN);
            }
            let title = format!("{} · {}", sq.name, squadron_short_status(sq));
            text_baseline(
                painter, d, 1000.5, top + 13.0, Align::Min, &title, 11.2,
                if selected { Weight::Medium } else { Weight::Regular },
                if sq.is_alive() { if selected { Theme::CYAN_LIGHT } else { Theme::PALE } } else { Theme::MUTED },
            );
            let detail = if sq.kind == SquadronKind::Strike {
                format!("{} de {} aviões · {:.0}% · {} mísseis", sq.alive_planes(), sq.planes.len(), sq.fuel, sq.missiles)
            } else {
                format!("{} de {} avião · {:.0}% · radar {:.0}", sq.alive_planes(), sq.planes.len(), sq.fuel, AWACS_RADAR_RANGE)
            };
            text_baseline(painter, d, 1000.5, top + 29.0, Align::Min, &detail, 10.2, Weight::Regular, Theme::MUTED);
        }

        // ---- Formation ----
        text_baseline(painter, d, x0, 741.0, Align::Min, "Formação", 15.2, Weight::SemiBold, Theme::PALE);
        let current = world.formation(Side::Player);
        for (formation, label, x) in [
            (Formation::Ring, "Em anel", 999.5),
            (Formation::Column, "Em coluna", 1133.5),
        ] {
            let clicked = paint_button(ui, painter, d, x, 746.0, 126.5, 28.0, label, 11.2, current == formation, true);
            if clicked {
                action.commands.push(Command::SetFormation { formation });
            }
        }
        let heading = world.fleets[Side::Player.index()].heading;
        text_baseline(painter, d, 999.5, 790.5, Align::Min, &format!("Rumo da força · {:.0}°", heading), 10.8, Weight::Regular, Theme::MUTED);
    }

    fn paint_log(&self, painter: &Painter, d: &Design, world: &World) {
        text_baseline(painter, d, 20.5, 690.8, Align::Min, "Registo de combate", 16.0, Weight::SemiBold, Theme::PALE);
        let clip = egui::Rect::from_min_max(d.p(0.0, 665.0), d.p(980.0, 800.0));
        let log_painter = painter.with_clip_rect(clip);
        let baselines = [721.6_f32, 747.6, 773.6];
        let tone_color = |tone: LogTone| match tone {
            LogTone::Muted => Theme::MUTED,
            LogTone::Yellow => Theme::YELLOW,
            LogTone::Orange => Theme::ORANGE,
            LogTone::Pale => Theme::PALE,
        };
        if let Some(pick) = self.pick {
            text_baseline(&log_painter, d, 25.0, baselines[0], Align::Min, pick_banner(pick), 13.6, Weight::Medium, Theme::CYAN);
            let start = world.log.len().saturating_sub(2);
            for (i, entry) in world.log[start..].iter().enumerate() {
                let text = format!("{} {}", entry.time, entry.text);
                text_baseline(&log_painter, d, 25.0, baselines[i + 1], Align::Min, &text, 12.0, Weight::Regular, tone_color(entry.tone));
            }
        } else if world.log.is_empty() {
            text_baseline(
                &log_painter, d, 25.0, baselines[0], Align::Min,
                "Clique numa unidade ou use os botões de seleção.",
                12.4, Weight::Regular, Theme::MUTED,
            );
        } else {
            let start = world.log.len().saturating_sub(3);
            for (i, entry) in world.log[start..].iter().enumerate() {
                let text = format!("{} {}", entry.time, entry.text);
                text_baseline(&log_painter, d, 25.0, baselines[i], Align::Min, &text, 12.6, Weight::Regular, tone_color(entry.tone));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::entities::Side;
    use crate::game::step::step;
    use crate::game::world::{Command, World};

    fn approx(a: f32, b: f32, eps: f32) -> bool {
        (a - b).abs() <= eps
    }

    #[test]
    fn camera_world_design_roundtrip() {
        let configs = [
            ((0.0_f32, 0.0_f32), 0.5_f32),
            ((-4.0, 2.5), 0.35),
            ((6.0, -3.0), 1.1),
            ((18.0, 18.0), 1.8),
        ];
        let points = [(0.0_f32, 0.0_f32), (-6.5, 0.0), (3.2, -7.1), (17.5, 16.0)];
        for (center, zoom) in configs {
            let cam = Camera { center, zoom };
            for w in points {
                let s = cam.world_to_design(w);
                let back = cam.design_to_world(s);
                assert!(approx(w.0, back.0, 1e-3), "x roundtrip for {w:?}");
                assert!(approx(w.1, back.1, 1e-3), "y roundtrip for {w:?}");
            }
        }
    }

    #[test]
    fn zoom_at_keeps_world_under_cursor_fixed() {
        let mut cam = Camera::default();
        for cursor in [(300.0_f32, 500.0_f32), (120.0, 90.0), (930.0, 640.0)] {
            let before = cam.design_to_world(cursor);
            cam.zoom_at(cursor, cam.zoom * 1.25);
            let after = cam.design_to_world(cursor);
            assert!(approx(before.0, after.0, 1e-3), "cursor world x changed");
            assert!(approx(before.1, after.1, 1e-3), "cursor world y changed");
            let screen = cam.world_to_design(before);
            assert!(approx(screen.0, cursor.0, 1e-2));
            assert!(approx(screen.1, cursor.1, 1e-2));
        }
        cam.zoom_at((MAP_CX, MAP_CY), 99.0);
        assert_eq!(cam.zoom, MAX_ZOOM);
        cam.zoom_at((MAP_CX, MAP_CY), 0.0);
        assert_eq!(cam.zoom, MIN_ZOOM);
    }

    #[test]
    fn pan_translates_content_and_center_is_clamped() {
        let mut cam = Camera::default();
        let p0 = cam.world_to_design((0.0, 0.0));
        cam.pan_screen(40.0, -20.0);
        let p1 = cam.world_to_design((0.0, 0.0));
        assert!(approx(p1.0 - p0.0, 40.0, 1e-3));
        assert!(approx(p1.1 - p0.1, -20.0, 1e-3));
        cam.center = (100.0, -100.0);
        cam.clamp();
        assert_eq!(cam.center, (WORLD_HALF, -WORLD_HALF));
    }

    #[test]
    fn hit_test_ship_is_zoom_invariant() {
        let world = World::default_scenario();
        let ship = world
            .ships
            .iter()
            .find(|s| s.side == Side::Player && s.kind == ShipKind::Destroyer)
            .expect("player destroyer");
        for zoom in [0.35_f32, 0.5, 1.0, 1.8] {
            let cam = Camera {
                center: ship.pos,
                zoom,
            };
            let center = cam.world_to_design(ship.pos);
            assert_eq!(nearest_own_ship(&world, &cam, center, SELECT_RADIUS), Some(ship.id));
            let near = (center.0 + 15.0, center.1);
            assert_eq!(nearest_own_ship(&world, &cam, near, SELECT_RADIUS), Some(ship.id));
            let far = (center.0 + 30.0, center.1);
            assert_ne!(nearest_own_ship(&world, &cam, far, SELECT_RADIUS), Some(ship.id));
        }
    }

    #[test]
    fn hit_test_squadron_requires_airborne() {
        let mut world = World::default_scenario();
        let sq = world
            .squadrons
            .iter()
            .find(|s| s.side == Side::Player && s.kind == SquadronKind::Awacs)
            .expect("player awacs");
        let id = sq.id;
        let pos = sq.pos;
        let cam = Camera {
            center: pos,
            zoom: 0.5,
        };
        let p = cam.world_to_design(pos);
        // In the hangar it cannot be selected on the map.
        assert_eq!(nearest_own_squadron(&world, &cam, p, SELECT_RADIUS), None);
        world
            .issue(
                Side::Player,
                Command::SquadronOrder {
                    squadron: id,
                    order: AirOrder::Patrol { pos: (-3.0, 0.0) },
                },
            )
            .expect("launch awacs");
        assert_eq!(nearest_own_squadron(&world, &cam, p, SELECT_RADIUS), Some(id));
    }

    #[test]
    fn pick_target_finds_only_live_contacts() {
        let mut world = World::default_scenario();
        let enemy_carrier = world.enemy_carrier().expect("enemy carrier").id;
        world.ship_mut(enemy_carrier).unwrap().pos = (-4.5, 0.0);
        step(&mut world, 0.01);
        let cam = Camera::default();
        let contacts = world.contacts(Side::Player);
        let live: Vec<_> = contacts.iter().filter(|c| !c.ghost && c.ship_id.is_some()).collect();
        assert!(!live.is_empty());
        let p = cam.world_to_design((-4.5, 0.0));
        assert_eq!(nearest_live_contact(&world, &cam, p, 20.0), Some(enemy_carrier));
        let far = cam.world_to_design((10.0, 10.0));
        assert_eq!(nearest_live_contact(&world, &cam, far, 20.0), None);
    }

    fn fresh_screen(world: &World, sel: Selection) -> BattleScreen {
        let mut screen = BattleScreen::default();
        screen.selection = sel;
        let _ = world;
        screen
    }

    #[test]
    fn fleet_pick_move_issues_fleet_move_at_clicked_point() {
        let world = World::default_scenario();
        let mut screen = fresh_screen(&world, Selection::Fleet);
        screen.pick = Some(PickKind::Move);
        let click = (640.0, 420.0);
        let expected = clamp_world(screen.camera.design_to_world(click));
        let mut action = BattleUiAction::default();
        screen.on_map_click(&world, click, &mut action);
        assert_eq!(action.commands.len(), 1);
        match action.commands[0] {
            Command::FleetMove { dest } => {
                assert!(approx(dest.0, expected.0, 1e-4));
                assert!(approx(dest.1, expected.1, 1e-4));
            }
            other => panic!("unexpected command: {other:?}"),
        }
        assert_eq!(screen.pick, None);
        assert!(action.notice.is_none());
    }

    #[test]
    fn escorts_pick_move_spreads_ships_around_destination() {
        let world = World::default_scenario();
        let escorts: Vec<ShipId> = world
            .ships
            .iter()
            .filter(|s| s.side == Side::Player && s.kind != ShipKind::Carrier)
            .map(|s| s.id)
            .collect();
        let mut screen = fresh_screen(&world, Selection::Ships(escorts.clone()));
        screen.pick = Some(PickKind::Move);
        let click = (500.0, 350.0);
        let expected = clamp_world(screen.camera.design_to_world(click));
        let mut action = BattleUiAction::default();
        screen.on_map_click(&world, click, &mut action);
        assert_eq!(action.commands.len(), 4);
        let mut seen = Vec::new();
        for cmd in &action.commands {
            match *cmd {
                Command::ShipMove { ship, dest } => {
                    seen.push(ship);
                    let d = ((dest.0 - expected.0).powi(2) + (dest.1 - expected.1).powi(2)).sqrt();
                    assert!(d > 0.2 && d < 1.2, "slot {d} not spread around destination");
                }
                other => panic!("unexpected command: {other:?}"),
            }
        }
        seen.sort();
        let mut sorted = escorts;
        sorted.sort();
        assert_eq!(seen, sorted);
    }

    #[test]
    fn surface_attack_requires_live_contact_and_cancels_with_notice() {
        let mut world = World::default_scenario();
        let carrier = world.enemy_carrier().unwrap().id;
        world.ship_mut(carrier).unwrap().pos = (-4.5, 0.0);
        step(&mut world, 0.01);
        let mut screen = fresh_screen(&world, Selection::Fleet);
        screen.pick = Some(PickKind::Attack);
        let mut action = BattleUiAction::default();
        let target_px = screen.camera.world_to_design((-4.5, 0.0));
        screen.on_map_click(&world, target_px, &mut action);
        assert_eq!(action.commands, vec![Command::FleetAttack { target: carrier }]);
        assert_eq!(screen.pick, None);

        // Clicking empty sea in Attack pick cancels with a notice.
        screen.pick = Some(PickKind::Attack);
        let mut action = BattleUiAction::default();
        let empty = screen.camera.world_to_design((6.0, -6.0));
        screen.on_map_click(&world, empty, &mut action);
        assert!(action.commands.is_empty());
        assert!(action.notice.is_some());
        assert_eq!(screen.pick, None);
    }

    #[test]
    fn strike_squadron_attack_picks_ship_or_area() {
        let mut world = World::default_scenario();
        let carrier = world.enemy_carrier().unwrap().id;
        world.ship_mut(carrier).unwrap().pos = (-4.5, 0.0);
        step(&mut world, 0.01);
        let strike = world
            .squadrons
            .iter()
            .find(|s| s.side == Side::Player && s.kind == SquadronKind::Strike)
            .unwrap()
            .id;
        let mut screen = fresh_screen(&world, Selection::Squadron(strike));
        screen.pick = Some(PickKind::Attack);
        let mut action = BattleUiAction::default();
        let target_px = screen.camera.world_to_design((-4.5, 0.0));
        screen.on_map_click(&world, target_px, &mut action);
        assert_eq!(
            action.commands,
            vec![Command::SquadronOrder {
                squadron: strike,
                order: AirOrder::AttackShip { target: carrier }
            }]
        );

        screen.pick = Some(PickKind::Attack);
        let mut action = BattleUiAction::default();
        let sea = (0.0_f32, 3.0_f32);
        let sea_px = screen.camera.world_to_design(sea);
        screen.on_map_click(&world, sea_px, &mut action);
        match action.commands.as_slice() {
            [Command::SquadronOrder { squadron, order: AirOrder::AttackArea { pos } }] => {
                assert_eq!(*squadron, strike);
                assert!(approx(pos.0, sea.0, 0.05) && approx(pos.1, sea.1, 0.05));
            }
            other => panic!("unexpected commands: {other:?}"),
        }
    }

    #[test]
    fn idle_click_selects_ship_and_empty_sea_clears() {
        let world = World::default_scenario();
        let ship = world
            .ships
            .iter()
            .find(|s| s.side == Side::Player && s.kind == ShipKind::Carrier)
            .unwrap();
        let mut screen = BattleScreen::default();
        let ship_px = screen.camera.world_to_design(ship.pos);
        let mut action = BattleUiAction::default();
        screen.on_map_click(&world, ship_px, &mut action);
        assert_eq!(screen.selection, Selection::Ships(vec![ship.id]));
        let empty = screen.camera.world_to_design((14.0, 14.0));
        screen.on_map_click(&world, empty, &mut action);
        assert_eq!(screen.selection, Selection::None);
    }
}
