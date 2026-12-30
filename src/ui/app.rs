//! Application state machine, font setup, simulation clock and the
//! screenshot harness used for visual verification.

use std::sync::Arc;

use egui::{FontData, FontDefinitions, FontFamily};

use crate::ai::behavior::Ai;
use crate::game::objectives::{EndReason, GameResult, Objectives};
use crate::game::entities::Side;
use crate::game::world::{Command, LogTone, World};
use crate::ui::screen_battle::{BattleScreen, BattleUiAction};
use crate::ui::screen_end::{EndAction, EndScreen};
use crate::ui::screen_start::{StartAction, StartScreen};

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    #[default]
    Start,
    Battle,
    End,
}

struct ShotState {
    path: String,
    requested: bool,
    frames: u32,
}

pub struct App {
    screen: Screen,
    start: StartScreen,
    battle: BattleScreen,
    end: EndScreen,
    ai: Ai,
    world: World,
    objectives: Objectives,
    end_result: Option<(GameResult, EndReason)>,
    speed: f32,
    time: f32,
    shot: Option<ShotState>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        install_fonts(&cc.egui_ctx);
        cc.egui_ctx.set_visuals(egui::Visuals::dark());

        let mut app = Self {
            screen: Screen::Start,
            start: StartScreen::default(),
            battle: BattleScreen::default(),
            end: EndScreen::default(),
            ai: Ai::new(),
            world: World::new(),
            objectives: Objectives::default_scenario(),
            end_result: None,
            speed: 1.0,
            time: 0.0,
            shot: None,
        };
        app.apply_shot_env();
        app
    }

    fn start_scenario(&mut self) {
        self.world = World::default_scenario();
        self.ai = Ai::new();
        self.objectives = Objectives::default_scenario();
        self.end_result = None;
        self.speed = 1.0;
        self.battle.reset();
        self.screen = Screen::Battle;
    }

    /// Harness helper: launches the player squadrons on simple patrols
    /// (staggered by the carrier launch cooldown) and simulates up to
    /// `total` seconds so airborne icons, radar rings and routes are visible.
    fn launch_demo_air(&mut self, total: f32) {
        use crate::game::entities::{AirOrder, SquadronKind};
        use crate::game::world::LAUNCH_COOLDOWN_SECS;
        let targets: Vec<_> = self
            .world
            .squadrons
            .iter()
            .filter(|s| s.side == Side::Player)
            .map(|s| (s.id, s.kind))
            .collect();
        // Strike 0, then AWACS, then strike 1.
        let mut ordered: Vec<_> = targets.clone();
        ordered.sort_by_key(|(_, kind)| match kind {
            SquadronKind::Strike => 0,
            SquadronKind::Awacs => 1,
        });
        if ordered.len() == 3 {
            ordered.swap(1, 2);
        }
        let mut elapsed = 0.0_f32;
        let mut strikes = 0;
        for (i, (id, kind)) in ordered.into_iter().enumerate() {
            let order = match kind {
                SquadronKind::Strike => {
                    let pos = if strikes == 0 { (-2.0, 5.0) } else { (-2.0, -5.0) };
                    strikes += 1;
                    AirOrder::Patrol { pos }
                }
                SquadronKind::Awacs => AirOrder::Patrol { pos: (-5.2, 2.0) },
            };
            let _ = self.world.issue(
                Side::Player,
                Command::SquadronOrder {
                    squadron: id,
                    order,
                },
            );
            let gap = if i + 1 < 3 {
                (LAUNCH_COOLDOWN_SECS + 0.6).min((total - elapsed).max(0.0))
            } else {
                (total - elapsed).max(0.0)
            };
            if gap > 0.0 {
                self.simulate(gap, false);
                elapsed += gap;
            }
        }
    }

    /// Applies player commands produced by the battle screen, logging a
    /// muted line for every rejected order.
    fn apply_commands(&mut self, commands: Vec<Command>, notice: Option<String>) {
        for cmd in commands {
            if self.world.issue(Side::Player, cmd).is_err() {
                self.world.push_log(LogTone::Muted, "Ordem inválida.");
            }
        }
        if let Some(text) = notice {
            self.world.push_log(LogTone::Muted, text);
        }
    }

    /// Runs the simulation headlessly for up to `seconds` (or until the
    /// battle ends when `until_end` is true). Returns the final result.
    fn simulate(&mut self, seconds: f32, until_end: bool) -> GameResult {
        let dt = 1.0 / 60.0;
        let mut elapsed = 0.0_f32;
        loop {
            let result = self.objectives.check_result(&self.world);
            if result != GameResult::Ongoing {
                return result;
            }
            if (!until_end && elapsed >= seconds) || elapsed >= 900.0 {
                return GameResult::Ongoing;
            }
            self.ai.update(&mut self.world, dt);
            elapsed += dt;
        }
    }

    fn apply_shot_env(&mut self) {
        let Ok(raw) = std::env::var("OMA_SHOT") else {
            return;
        };
        let tokens: Vec<&str> = raw.split_whitespace().collect();
        let Some(&mode) = tokens.first() else {
            return;
        };
        let path = tokens
            .get(1)
            .map(|s| s.to_string())
            .unwrap_or_else(|| "/tmp/opencode/shot.ppm".to_string());
        let extra: f32 = tokens.get(2).and_then(|s| s.parse().ok()).unwrap_or(0.0);

        match mode {
            "start" => {}
            "help" => {
                self.start.open_help();
            }
            "battle" => {
                self.start_scenario();
                if extra > 0.0 {
                    self.simulate(extra, false);
                }
            }
            "battle_mid" => {
                self.start_scenario();
                self.simulate(if extra > 0.0 { extra } else { 12.0 }, false);
            }
            "battle_orders" => {
                self.start_scenario();
                self.simulate(if extra > 0.0 { extra } else { 12.0 }, false);
                self.battle.harness_select_fleet_pick();
            }
            "battle_squadron" => {
                self.start_scenario();
                self.launch_demo_air(if extra > 0.0 { extra } else { 14.0 });
                self.battle.harness_select_squadron(&self.world, 0);
            }
            "battle_zoom" => {
                self.start_scenario();
                self.launch_demo_air(if extra > 0.0 { extra } else { 14.0 });
                let anchor = self.world.fleet_anchor(Side::Player).unwrap_or((0.0, 0.0));
                self.battle
                    .harness_set_camera((anchor.0 + 3.5, anchor.1), 0.85);
                self.battle.harness_select_fleet();
            }
            "end" => {
                self.start_scenario();
                let result = self.simulate(0.0, true);
                if result != GameResult::Ongoing {
                    let reason = self.objectives.end_reason(&self.world, result);
                    self.end_result = Some((result, reason));
                    self.screen = Screen::End;
                }
            }
            "end_loss" => {
                self.world = World::default_scenario();
                self.objectives = Objectives::default_scenario();
                self.world.clock = 43.6;
                if let Some(id) = self.world.player_carrier().map(|s| s.id) {
                    self.world.apply_damage(id, 1.0e6);
                }
                self.end_result = Some((GameResult::EnemyWins, EndReason::CarrierSunk));
                self.screen = Screen::End;
            }
            _ => {}
        }
        self.shot = Some(ShotState {
            path,
            requested: false,
            frames: 0,
        });
    }

    fn capture_screenshot_event(&mut self, ctx: &egui::Context) {
        let mut captured = None;
        ctx.input(|i| {
            for event in &i.events {
                if let egui::Event::Screenshot { image, .. } = event {
                    captured = Some(image.clone());
                }
            }
        });
        if let Some(image) = captured {
            if let Some(shot) = self.shot.take() {
                if let Err(err) = write_image(&image, &shot.path) {
                    eprintln!("screenshot write failed: {err}");
                }
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    fn pump_shot(&mut self, ctx: &egui::Context) {
        let Some(shot) = self.shot.as_mut() else {
            return;
        };
        shot.frames += 1;
        ctx.request_repaint();
        if shot.frames >= 3 && !shot.requested {
            shot.requested = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.capture_screenshot_event(ctx);

        let dt = ctx.input(|i| i.unstable_dt).clamp(0.0, 0.1);
        self.time += dt;
        ctx.request_repaint_after(std::time::Duration::from_millis(16));

        // Advance the simulation before painting the battle screen.
        // The screenshot harness freezes time so captures match the mockup state.
        if self.shot.is_none() && self.screen == Screen::Battle && self.end_result.is_none() {
            self.ai.update(&mut self.world, dt * self.speed);
            let result = self.objectives.check_result(&self.world);
            if result != GameResult::Ongoing {
                let reason = self.objectives.end_reason(&self.world, result);
                self.end_result = Some((result, reason));
                self.screen = Screen::End;
            }
        }

        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(crate::ui::theme::Theme::BG_DARK))
            .show(ctx, |ui| match self.screen {
                Screen::Start => match self.start.ui(ui) {
                    StartAction::StartScenario => self.start_scenario(),
                    StartAction::Quit => {
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                    StartAction::None => {}
                },
                Screen::Battle => {
                    self.battle.set_speed(self.speed);
                    let action: BattleUiAction = self.battle.ui(ui, &self.world, dt);
                    if let Some(speed) = action.speed {
                        self.speed = speed;
                    }
                    self.apply_commands(action.commands, action.notice);
                }
                Screen::End => {
                    if let Some((result, reason)) = self.end_result {
                        match self.end.ui(ui, &self.world, result, reason) {
                            EndAction::Restart => self.start_scenario(),
                            EndAction::MainMenu => {
                                self.end_result = None;
                                self.screen = Screen::Start;
                            }
                            EndAction::None => {}
                        }
                    }
                }
            });

        self.pump_shot(ctx);
    }
}

fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let weights = [
        ("inter-regular", include_bytes!("../../assets/fonts/Inter-Regular.ttf").as_slice()),
        ("inter-medium", include_bytes!("../../assets/fonts/Inter-Medium.ttf").as_slice()),
        ("inter-semibold", include_bytes!("../../assets/fonts/Inter-SemiBold.ttf").as_slice()),
        ("inter-bold", include_bytes!("../../assets/fonts/Inter-Bold.ttf").as_slice()),
    ];
    for (name, bytes) in weights {
        fonts
            .font_data
            .insert(name.to_string(), Arc::new(FontData::from_static(bytes)));
    }
    for (family, name) in [
        ("inter-regular", "inter-regular"),
        ("inter-medium", "inter-medium"),
        ("inter-semibold", "inter-semibold"),
        ("inter-bold", "inter-bold"),
    ] {
        fonts.families.insert(
            FontFamily::Name(Arc::from(family)),
            vec![name.to_string()],
        );
    }
    fonts
        .families
        .insert(FontFamily::Proportional, vec!["inter-regular".to_string()]);
    fonts
        .families
        .insert(FontFamily::Monospace, vec!["inter-regular".to_string()]);
    ctx.set_fonts(fonts);
}

fn write_image(image: &egui::ColorImage, path: &str) -> std::io::Result<()> {
    let [w, h] = image.size;
    if path.ends_with(".ppm") {
        let mut out = Vec::with_capacity(w * h * 3 + 32);
        out.extend_from_slice(format!("P6\n{w} {h}\n255\n").as_bytes());
        for p in &image.pixels {
            out.extend_from_slice(&[p.r(), p.g(), p.b()]);
        }
        std::fs::write(path, out)
    } else {
        let raw: Vec<u8> = image
            .pixels
            .iter()
            .flat_map(|p| [p.r(), p.g(), p.b(), p.a()])
            .collect();
        std::fs::write(path, raw)?;
        std::fs::write(format!("{path}.dim"), format!("{w} {h}\n"))
    }
}
