//! Headless batch simulation used to tune scenario balance (`--simulate`)
//! and the end-to-end test suite for the battle model.

use crate::ai::behavior::{commander_decide, Ai, DECISION_INTERVAL};
use crate::game::entities::{AirOrder, ShipId, ShipKind, ShipOrder, Side, SquadronId, SquadronKind, SquadronState};
use crate::game::objectives::{EndReason, GameResult, Objectives};
use crate::game::world::{dist, Command, ENEMY_START, FleetOrder, World};

/// Scripted player strategies used by the batch simulation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Strategy {
    /// Never issues a single order.
    Idle,
    /// Commander logic identical to the enemy CPU (fleet attack, air wave).
    FleetAttack,
    /// Launches the strike wing toward the enemy area first, before contact.
    AirFirst,
    /// Combined-arms play: early AWACS screen pulled back out of enemy
    /// anti-air range, fleet advance on the enemy carrier and both strike
    /// squadrons committed as soon as they are ready.
    Combined,
}

impl Strategy {
    pub const ALL: [Strategy; 4] = [
        Strategy::Idle,
        Strategy::FleetAttack,
        Strategy::AirFirst,
        Strategy::Combined,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Strategy::Idle => "idle",
            Strategy::FleetAttack => "fleet_attack",
            Strategy::AirFirst => "air_first",
            Strategy::Combined => "combined",
        }
    }
}

/// Summary of one simulated battle.
#[derive(Debug, Clone)]
pub struct SimOutcome {
    pub strategy: Strategy,
    pub seconds: f32,
    pub result: GameResult,
    pub end_reason: Option<EndReason>,
    pub ships_lost: u32,
    pub aircraft_lost: u32,
    pub enemy_ships_lost: u32,
    pub enemy_aircraft_lost: u32,
    pub missiles_fired: u32,
    pub player_carrier_hp: f32,
    pub enemy_carrier_hp: f32,
}

/// Scripted player controller (symmetric with the CPU commander).
pub struct PlayerController {
    strategy: Strategy,
    timer: f32,
    /// Combined plan phase: 0 = first strike launch, 1 = AWACS launch,
    /// 2 = free relaunch cycle.
    phase: u8,
}

impl PlayerController {
    pub fn new(strategy: Strategy) -> Self {
        Self {
            strategy,
            timer: 0.0,
            phase: 0,
        }
    }

    /// Advances the player's decision timer and issues orders when due.
    pub fn update(&mut self, world: &mut World, dt: f32) {
        if self.strategy == Strategy::Idle {
            return;
        }
        self.timer -= dt;
        if self.timer > 0.0 {
            return;
        }
        self.timer += DECISION_INTERVAL;
        match self.strategy {
            Strategy::Idle => {}
            Strategy::FleetAttack => commander_decide(world, Side::Player),
            Strategy::AirFirst => air_first_decide(world),
            Strategy::Combined => combined_decide(world, &mut self.phase),
        }
    }
}

/// Combined-arms player plan, modelled on what a sensible human does with
/// the battle UI:
///
/// * First strike squadron launches immediately, then the AWACS goes up and
///   patrols ahead of the fleet as a radar screen (keeping out of anti-air
///   range), then the second strike squadron launches.
/// * The carrier group keeps its distance: the carrier sails for the corner
///   farthest from the enemy while the escorts take individual attack orders
///   on the confirmed enemy carrier (or nearest detected ship).
/// * Both strike squadrons focus the confirmed enemy carrier, falling back to
///   the nearest detected ship, or a pre-emptive strike on the enemy start
///   area when nothing is detected yet. Relaunches follow after rearming.
fn combined_decide(world: &mut World, phase: &mut u8) {
    let side = Side::Player;
    let Some(anchor) = world.fleet_anchor(side) else {
        return;
    };
    let detected = world.detected_enemy_ships(side);
    let carrier_alive = world.alive_carrier(side).is_some();

    // 1. AWACS radar screen (relaunch handled with the strike cycle below).
    if carrier_alive {
        let awacs = world
            .squadrons
            .iter()
            .find(|s| s.side == side && s.kind == SquadronKind::Awacs && s.is_alive())
            .map(|s| (s.id, s.state, s.order));
        if let Some((id, state, order)) = awacs {
            let point = screen_point(anchor, &detected);
            match state {
                SquadronState::Hangar { ready_in } if ready_in <= 0.0 => {
                    let want = *phase == 1 || (*phase >= 2 && !has_ready_strike(world, side));
                    if want {
                        let res = world.issue(
                            side,
                            Command::SquadronOrder {
                                squadron: id,
                                order: AirOrder::Patrol { pos: point },
                            },
                        );
                        if res.is_ok() && *phase == 1 {
                            *phase = 2;
                        }
                    }
                }
                SquadronState::Airborne => {
                    if *phase == 1 {
                        *phase = 2;
                    }
                    let reissue = match order {
                        AirOrder::Patrol { pos } => dist(pos, point) > 1.2,
                        AirOrder::Return => false,
                        _ => true,
                    };
                    if reissue {
                        let _ = world.issue(
                            side,
                            Command::SquadronOrder {
                                squadron: id,
                                order: AirOrder::Patrol { pos: point },
                            },
                        );
                    }
                }
                _ => {}
            }
        }
    }

    // 2. Fleet: keep the carrier out of enemy gun range while the escorts
    // and aircraft do the striking: sail for the corner farthest from the
    // nearest detected enemy (or the enemy start area while nothing is seen).
    let enemy_ref = detected
        .first()
        .map(|(_, _, pos)| *pos)
        .unwrap_or(ENEMY_START);
    let standoff = farthest_corner(enemy_ref);
    if world.fleets[side.index()].order != (FleetOrder::Move { dest: standoff }) {
        let _ = world.issue(side, Command::FleetMove { dest: standoff });
    }

    // 2b. Escorts: individual attack orders on the confirmed enemy carrier
    // (or the nearest detected ship) so all four guns close into range
    // instead of sitting in the rear formation slots out of gun range.
    if let Some(target) = pick_target(world, anchor, &detected) {
        let escorts: Vec<(ShipId, Option<ShipOrder>)> = world
            .ships
            .iter()
            .filter(|s| s.side == side && s.kind != ShipKind::Carrier && s.is_alive())
            .map(|s| (s.id, s.individual))
            .collect();
        for (id, individual) in escorts {
            if individual != Some(ShipOrder::AttackShip { target }) {
                let _ = world.issue(side, Command::ShipAttack { ship: id, target });
            }
        }
    }

    // 3. Strike squadrons: launch as soon as ready and focus the carrier.
    // The first strike goes out before the AWACS (pre-emptive attack on the
    // enemy start area), then the AWACS screen, then the second strike.
    let strike_target = pick_target(world, anchor, &detected);
    let strikes: Vec<(SquadronId, SquadronState, AirOrder)> = world
        .squadrons
        .iter()
        .filter(|s| s.side == side && s.kind == SquadronKind::Strike && s.is_alive())
        .map(|s| (s.id, s.state, s.order))
        .collect();
    for (id, state, order) in strikes {
        let wanted = match strike_target {
            Some(target) => AirOrder::AttackShip { target },
            None => AirOrder::AttackArea { pos: ENEMY_START },
        };
        match state {
            SquadronState::Hangar { ready_in } if ready_in <= 0.0 && carrier_alive => {
                // Phase 1 keeps the deck free for the AWACS screen.
                if *phase == 1 {
                    continue;
                }
                let _ = world.issue(
                    side,
                    Command::SquadronOrder {
                        squadron: id,
                        order: wanted,
                    },
                );
            }
            SquadronState::Airborne if order != AirOrder::Return => {
                if order != wanted {
                    let _ = world.issue(
                        side,
                        Command::SquadronOrder {
                            squadron: id,
                            order: wanted,
                        },
                    );
                }
            }
            _ => {}
        }
    }

    // Advance the launch plan: first strike airborne -> AWACS phase; AWACS
    // airborne (or lost) -> free relaunch cycle.
    match *phase {
        0 if has_airborne_strike(world, side) => *phase = 1,
        1 if world.squadrons.iter().any(|s| {
            s.side == side
                && s.kind == SquadronKind::Awacs
                && (s.is_airborne() || !s.is_alive())
        }) =>
        {
            *phase = 2;
        }
        _ => {}
    }
}

/// `true` when a strike squadron is in the hangar and ready to launch.
fn has_ready_strike(world: &World, side: Side) -> bool {
    world.squadrons.iter().any(|s| {
        s.side == side
            && s.kind == SquadronKind::Strike
            && s.is_alive()
            && matches!(s.state, SquadronState::Hangar { ready_in } if ready_in <= 0.0)
    })
}

/// `true` when a strike squadron is currently airborne.
fn has_airborne_strike(world: &World, side: Side) -> bool {
    world.squadrons.iter().any(|s| {
        s.side == side && s.kind == SquadronKind::Strike && s.is_airborne()
    })
}

/// AWACS screen lead distance ahead of the fleet anchor.
const SCREEN_LEAD: f32 = 5.5;
/// Minimum distance the AWACS keeps from the nearest detected enemy ship.
const SCREEN_GAP: f32 = 4.2;

/// Patrol point that keeps the AWACS `SCREEN_LEAD` ahead of the fleet toward
/// the enemy, backing off toward (or behind) the fleet when enemy ships close
/// inside `SCREEN_GAP + SCREEN_LEAD` so it stays out of anti-air range.
fn screen_point(anchor: (f32, f32), detected: &[(crate::game::entities::ShipId, crate::game::entities::ContactLevel, (f32, f32))]) -> (f32, f32) {
    let goal = detected
        .first()
        .map(|(_, _, pos)| *pos)
        .unwrap_or(ENEMY_START);
    let dx = goal.0 - anchor.0;
    let dy = goal.1 - anchor.1;
    let d = (dx * dx + dy * dy).sqrt();
    if d <= 1e-4 {
        return anchor;
    }
    let dir = (dx / d, dy / d);
    let nearest = detected
        .iter()
        .map(|(_, _, pos)| ((pos.0 - anchor.0).powi(2) + (pos.1 - anchor.1).powi(2)).sqrt())
        .fold(f32::INFINITY, f32::min);
    let lead = if nearest.is_finite() {
        (nearest - SCREEN_GAP).clamp(-SCREEN_LEAD, SCREEN_LEAD)
    } else {
        SCREEN_LEAD
    };
    (
        anchor.0 + dir.0 * lead,
        anchor.1 + dir.1 * lead,
    )
}

/// Playable-square corner farthest from `threat` (ties pick the first corner).
fn farthest_corner(threat: (f32, f32)) -> (f32, f32) {
    let h = crate::game::world::WORLD_HALF;
    let corners = [(-h, -h), (-h, h), (h, -h), (h, h)];
    corners
        .iter()
        .copied()
        .max_by(|a, b| {
            dist(*a, threat)
                .partial_cmp(&dist(*b, threat))
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .unwrap_or((-h, -h))
}

/// Strike target: confirmed carrier first, else nearest confirmed ship, else
/// nearest detected (possibly uncertain) ship.
fn pick_target(
    world: &World,
    anchor: (f32, f32),
    detected: &[(crate::game::entities::ShipId, crate::game::entities::ContactLevel, (f32, f32))],
) -> Option<crate::game::entities::ShipId> {
    let carrier = detected.iter().find_map(|(id, level, _)| {
        let ship = world.ship(*id)?;
        (ship.is_alive() && ship.kind == crate::game::entities::ShipKind::Carrier
            && *level == crate::game::entities::ContactLevel::Confirmed)
            .then_some(*id)
    });
    if carrier.is_some() {
        return carrier;
    }
    let confirmed: Vec<_> = detected
        .iter()
        .filter(|(_, level, _)| *level == crate::game::entities::ContactLevel::Confirmed)
        .map(|(id, _, pos)| (*id, *pos))
        .collect();
    let pool = if confirmed.is_empty() {
        detected
            .iter()
            .map(|(id, _, pos)| (*id, *pos))
            .collect::<Vec<_>>()
    } else {
        confirmed
    };
    let mut best: Option<(f32, crate::game::entities::ShipId)> = None;
    for (id, _) in pool {
        let Some(ship) = world.ship(id) else {
            continue;
        };
        if !ship.is_alive() {
            continue;
        }
        let d = dist(ship.pos, anchor);
        if best.map_or(true, |b| (d, id.0) < (b.0, b.1.0)) {
            best = Some((d, id));
        }
    }
    best.map(|b| b.1)
}

/// Air-first player plan: push the strike wing and AWACS forward toward the
/// enemy start area immediately, then let the common commander logic take
/// over once contacts exist.
fn air_first_decide(world: &mut World) {
    let has_contact = !world.detected_enemy_ships(Side::Player).is_empty();
    if has_contact {
        commander_decide(world, Side::Player);
        return;
    }
    let Some(anchor) = world.fleet_anchor(Side::Player) else {
        return;
    };
    let carrier_alive = world.alive_carrier(Side::Player).is_some();
    let strikes: Vec<(SquadronId, SquadronKind, SquadronState)> = world
        .squadrons
        .iter()
        .filter(|s| s.side == Side::Player && s.is_alive())
        .map(|s| (s.id, s.kind, s.state))
        .collect();
    for (id, kind, state) in strikes {
        if let SquadronState::Hangar { ready_in } = state {
            if ready_in > 0.0 || !carrier_alive {
                continue;
            }
            let order = match kind {
                SquadronKind::Strike => AirOrder::AttackArea { pos: ENEMY_START },
                SquadronKind::Awacs => AirOrder::Patrol {
                    pos: point_toward(anchor, ENEMY_START, 4.5),
                },
            };
            let _ = world.issue(
                Side::Player,
                Command::SquadronOrder {
                    squadron: id,
                    order,
                },
            );
        }
    }
    if world.fleets[Side::Player.index()].order != (FleetOrder::Move { dest: ENEMY_START }) {
        let _ = world.issue(
            Side::Player,
            Command::FleetMove { dest: ENEMY_START },
        );
    }
}

fn point_toward(from: (f32, f32), to: (f32, f32), lead: f32) -> (f32, f32) {
    let dx = to.0 - from.0;
    let dy = to.1 - from.1;
    let d = (dx * dx + dy * dy).sqrt();
    if d <= lead || d <= 1e-6 {
        return to;
    }
    (from.0 + dx / d * lead, from.1 + dy / d * lead)
}

/// Runs one battle: the scripted player against the enemy CPU, up to the
/// 300 s gameplay timeout.
pub fn simulate(strategy: Strategy, verbose: bool) -> SimOutcome {
    let mut world = World::default_scenario();
    let mut ai = Ai::new();
    let mut player = PlayerController::new(strategy);
    let objectives = Objectives::default_scenario();
    let dt = 1.0 / 60.0;
    let mut elapsed = 0.0_f32;

    let result = loop {
        let current = objectives.check_result(&world);
        if current != GameResult::Ongoing || elapsed >= 900.0 {
            break current;
        }
        let last_seen = world.log.last().map(|e| (e.time.clone(), e.text.clone()));
        player.update(&mut world, dt);
        ai.update(&mut world, dt);
        elapsed += dt;
        if verbose && world.log.last().map(|e| (e.time.clone(), e.text.clone())) != last_seen {
            let start = last_seen
                .and_then(|seen| {
                    world
                        .log
                        .iter()
                        .position(|e| e.time == seen.0 && e.text == seen.1)
                        .map(|i| i + 1)
                })
                .unwrap_or(0);
            for entry in &world.log[start..] {
                println!("  {:6.1}s {} {}", elapsed, entry.time, entry.text);
            }
        }
    };

    SimOutcome {
        strategy,
        seconds: elapsed,
        result,
        end_reason: (result != GameResult::Ongoing)
            .then(|| objectives.end_reason(&world, result)),
        ships_lost: world.stats.ships_lost,
        aircraft_lost: world.stats.aircraft_lost,
        enemy_ships_lost: world.stats.enemy_ships_lost,
        enemy_aircraft_lost: world.stats.enemy_aircraft_lost,
        missiles_fired: world.stats.missiles_fired,
        player_carrier_hp: world.player_carrier().map_or(0.0, |s| s.hp),
        enemy_carrier_hp: world.enemy_carrier().map_or(0.0, |s| s.hp),
    }
}

/// CLI entry point for `--simulate`. Any `--hp=` argument is accepted for
/// backwards compatibility and ignored (balance is now tuned by strategy).
pub fn run_cli(args: &[String]) {
    let verbose = args.iter().any(|a| a == "--verbose" || a == "-v");
    if args.iter().any(|a| a.starts_with("--hp=")) {
        println!("note: --hp= is ignored; the scenario is symmetric");
    }
    println!(
        "{:<13} {:<10} {:<16} {:>7}  {:>5} {:>5}  {:>5} {:>5}  {:>8} {:>7} {:>8}",
        "strategy",
        "result",
        "reason",
        "time(s)",
        "hulls",
        "planes",
        "ehull",
        "eplane",
        "missiles",
        "pa_hp",
        "enemy_hp"
    );
    for strategy in Strategy::ALL {
        let out = simulate(strategy, verbose);
        print_outcome(&out);
    }
}

fn print_outcome(out: &SimOutcome) {
    let result = match out.result {
        GameResult::Ongoing => "ongoing",
        GameResult::PlayerWins => "player_wins",
        GameResult::EnemyWins => "enemy_wins",
    };
    let reason = match out.end_reason {
        Some(EndReason::CarrierSunk) => "carrier_sunk",
        Some(EndReason::FleetDestroyed) => "fleet_destroyed",
        Some(EndReason::Timeout) => "timeout",
        None => "-",
    };
    println!(
        "{:<13} {:<10} {:<16} {:7.1}  {:>5} {:>5}  {:>5} {:>5}  {:>8} {:>7.1} {:>8.1}",
        out.strategy.label(),
        result,
        reason,
        out.seconds,
        out.ships_lost,
        out.aircraft_lost,
        out.enemy_ships_lost,
        out.enemy_aircraft_lost,
        out.missiles_fired,
        out.player_carrier_hp,
        out.enemy_carrier_hp,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::entities::{ContactState, ShipId, ShipKind};
    use crate::game::step::step;
    use crate::game::world::{
        dist, update_detection, Formation, AWACS_RADAR_RANGE, GHOST_SECS, LAUNCH_COOLDOWN_SECS,
        PLAYER_START, REARM_SECS, RECOVERY_SECS, SHIP_RADAR_RANGE, SHIP_TOTAL, TIMEOUT_SECS, WORLD_HALF,
    };

    const DT: f32 = 1.0 / 60.0;

    fn run_steps(world: &mut World, seconds: f32) {
        let steps = (seconds / DT).round() as usize;
        for _ in 0..steps {
            step(world, DT);
        }
    }

    fn player_ship(world: &World, kind: ShipKind) -> ShipId {
        world
            .ships
            .iter()
            .find(|s| s.side == Side::Player && s.kind == kind)
            .map(|s| s.id)
            .expect("player ship")
    }

    fn enemy_ship(world: &World, kind: ShipKind) -> ShipId {
        world
            .ships
            .iter()
            .find(|s| s.side == Side::Enemy && s.kind == kind)
            .map(|s| s.id)
            .expect("enemy ship")
    }

    fn player_squadron(world: &World, kind: SquadronKind, nth: usize) -> SquadronId {
        world
            .squadrons
            .iter()
            .filter(|s| s.side == Side::Player && s.kind == kind)
            .nth(nth)
            .map(|s| s.id)
            .expect("player squadron")
    }

    fn place(world: &mut World, id: ShipId, pos: (f32, f32)) {
        if let Some(s) = world.ship_mut(id) {
            s.pos = pos;
        }
    }

    fn place_squadron(world: &mut World, id: SquadronId, pos: (f32, f32)) {
        if let Some(s) = world.squadrons.iter_mut().find(|s| s.id == id) {
            s.pos = pos;
        }
    }

    // ------------------------------------------------------------------
    // Scenario setup
    // ------------------------------------------------------------------

    #[test]
    fn scenario_has_symmetric_groups_and_no_initial_contact() {
        let world = World::default_scenario();
        for side in Side::ALL {
            let ships: Vec<_> = world.ships.iter().filter(|s| s.side == side).collect();
            assert_eq!(ships.len(), SHIP_TOTAL as usize);
            assert_eq!(
                ships.iter().filter(|s| s.kind == ShipKind::Carrier).count(),
                1
            );
            assert_eq!(
                ships.iter().filter(|s| s.kind == ShipKind::Destroyer).count(),
                2
            );
            assert_eq!(
                ships.iter().filter(|s| s.kind == ShipKind::Frigate).count(),
                2
            );
            let squadrons: Vec<_> = world
                .squadrons
                .iter()
                .filter(|s| s.side == side)
                .collect();
            assert_eq!(squadrons.len(), 3);
            let strike: usize = squadrons
                .iter()
                .filter(|s| s.kind == SquadronKind::Strike)
                .map(|s| s.planes.len())
                .sum();
            let awacs: usize = squadrons
                .iter()
                .filter(|s| s.kind == SquadronKind::Awacs)
                .map(|s| s.planes.len())
                .sum();
            assert_eq!(strike, 8);
            assert_eq!(awacs, 1);
            assert!(squadrons
                .iter()
                .all(|s| matches!(s.state, SquadronState::Hangar { .. })));
        }
        let player_carrier = world.player_carrier().unwrap();
        let enemy_carrier = world.enemy_carrier().unwrap();
        assert_eq!(player_carrier.name, "PA Atlântico");
        assert_eq!(enemy_carrier.name, "PA Tempestade");
        assert!(dist(player_carrier.pos, enemy_carrier.pos) >= 12.0);
        assert!(world.contacts(Side::Player).is_empty());
        assert!(world.contacts(Side::Enemy).is_empty());
        assert!(world.detected_enemy_ships(Side::Player).is_empty());
        // Own ships are always visible to their owner (all five read directly).
        assert_eq!(
            world.ships.iter().filter(|s| s.side == Side::Player && s.is_alive()).count(),
            SHIP_TOTAL as usize
        );
    }

    #[test]
    fn formation_modifiers_match_design() {
        assert!((Formation::Ring.outgoing() - 0.90).abs() < 1e-6);
        assert!((Formation::Ring.incoming() - 0.80).abs() < 1e-6);
        assert!((Formation::Column.outgoing() - 1.20).abs() < 1e-6);
        assert!((Formation::Column.incoming() - 1.35).abs() < 1e-6);
    }

    #[test]
    fn mission_clock_is_accelerated() {
        let mut world = World::default_scenario();
        assert_eq!(world.clock_text(), "14:32:08");
        assert_eq!(world.elapsed_hms(), "00:00:00");
        world.clock = 47.2;
        assert_eq!(world.elapsed_hms(), "00:47:12");
        assert_eq!(world.clock_text(), "15:19:20");
    }

    // ------------------------------------------------------------------
    // Detection
    // ------------------------------------------------------------------

    /// Moves every ship except `keep` far from the play area so detection
    /// tests only depend on the intended radar sources.
    fn isolate(world: &mut World, keep: ShipId) {
        for s in &mut world.ships {
            if s.id == keep {
                continue;
            }
            s.pos = match s.side {
                Side::Player => (-17.0, 17.0),
                Side::Enemy => (17.0, -17.0),
            };
        }
    }

    #[test]
    fn detection_ship_radar_vs_awacs_and_identity() {
        let mut world = World::default_scenario();
        let carrier = player_ship(&world, ShipKind::Carrier);
        let enemy_destroyer = enemy_ship(&world, ShipKind::Destroyer);
        let cpos = world.ship(carrier).unwrap().pos;
        isolate(&mut world, carrier);

        // Enemy destroyer 3 units from the player carrier: ship radar
        // (range 5) sees it as Confirmed (3/5 = 0.6 <= 0.65).
        place(&mut world, enemy_destroyer, (cpos.0 + 3.0, cpos.1));
        update_detection(&mut world, DT);
        let contacts = world.contacts(Side::Player);
        assert_eq!(contacts.len(), 1);
        let live = contacts[0];
        assert!(live.ghost == false);
        assert_eq!(live.state, ContactState::Confirmed);
        assert_eq!(live.name, Some("ND Ciclone"));
        assert_eq!(live.kind, Some(ShipKind::Destroyer));
        assert_eq!(live.age, 0.0);

        // 4 units away (0.8 of ship radar): Uncertain, identity hidden.
        let mut w2 = World::default_scenario();
        let cpos2 = w2.ship(carrier).unwrap().pos;
        isolate(&mut w2, carrier);
        place(&mut w2, enemy_destroyer, (cpos2.0 + 4.0, cpos2.1));
        update_detection(&mut w2, DT);
        let contacts = w2.contacts(Side::Player);
        assert_eq!(contacts.len(), 1);
        let live = contacts[0];
        assert_eq!(live.ship_id, Some(enemy_destroyer));
        assert_eq!(live.state, ContactState::Uncertain);
        assert_eq!(live.name, None);
        assert_eq!(live.kind, None);

        // Between 100 % of ship radar (5) and AWACS radar (9): the ships see
        // nothing, the airborne AWACS sees an Uncertain contact (8/9 = 0.89).
        let mut w3 = World::default_scenario();
        let cpos3 = w3.ship(carrier).unwrap().pos;
        isolate(&mut w3, carrier);
        place(&mut w3, enemy_destroyer, (cpos3.0 + 8.0, cpos3.1));
        update_detection(&mut w3, DT);
        assert!(w3.contacts(Side::Player).is_empty());
        assert!(SHIP_RADAR_RANGE < 8.0 && AWACS_RADAR_RANGE > 8.0);

        let awacs = player_squadron(&w3, SquadronKind::Awacs, 0);
        w3.issue(
            Side::Player,
            Command::SquadronOrder {
                squadron: awacs,
                order: AirOrder::Patrol { pos: (0.0, 0.0) },
            },
        )
        .unwrap();
        place_squadron(&mut w3, awacs, (cpos3.0 + 8.0, cpos3.1 + 8.0));
        update_detection(&mut w3, DT);
        let contacts = w3.contacts(Side::Player);
        assert_eq!(contacts.len(), 1);
        let live = contacts[0];
        assert_eq!(live.ship_id, Some(enemy_destroyer));
        assert_eq!(live.state, ContactState::Uncertain);
        assert_eq!(live.kind, None);
        assert_eq!(live.name, None);
    }

    #[test]
    fn detection_hysteresis_and_ghosts() {
        let mut world = World::default_scenario();
        let carrier = player_ship(&world, ShipKind::Carrier);
        let enemy_destroyer = enemy_ship(&world, ShipKind::Destroyer);
        let cpos = world.ship(carrier).unwrap().pos;
        isolate(&mut world, carrier);

        // Confirmed inside 0.65 * 5.0 = 3.25.
        place(&mut world, enemy_destroyer, (cpos.0 + 3.0, cpos.1));
        update_detection(&mut world, DT);
        assert_eq!(
            world.contact_level(Side::Player, enemy_destroyer),
            Some(ContactState::Confirmed)
        );

        // Hysteresis: Confirmed sticks up to 1.15 * 5.0 = 5.75.
        place(&mut world, enemy_destroyer, (cpos.0 + 5.5, cpos.1));
        update_detection(&mut world, DT);
        assert_eq!(
            world.contact_level(Side::Player, enemy_destroyer),
            Some(ContactState::Confirmed)
        );
        place(&mut world, enemy_destroyer, (cpos.0 + 5.6, cpos.1));
        update_detection(&mut world, DT);
        assert_eq!(
            world.contact_level(Side::Player, enemy_destroyer),
            Some(ContactState::Confirmed)
        );

        // Beyond 1.15 it drops to a ghost contact at its last known position.
        place(&mut world, enemy_destroyer, (cpos.0 + 6.5, cpos.1));
        update_detection(&mut world, DT);
        assert!(world.contact_level(Side::Player, enemy_destroyer).is_none());
        let contacts = world.contacts(Side::Player);
        assert_eq!(contacts.len(), 1);
        let ghost = contacts[0];
        assert!(ghost.ghost);
        assert_eq!(ghost.ship_id, None);
        assert_eq!(ghost.state, ContactState::Uncertain);
        assert_eq!(ghost.name, None);
        assert_eq!(ghost.kind, None);
        assert!((ghost.pos.0 - (cpos.0 + 5.6)).abs() < 0.01);

        // Uncertain hysteresis: an Uncertain contact sticks up to 1.10 * 5.0.
        let mut w2 = World::default_scenario();
        let cpos2 = w2.ship(carrier).unwrap().pos;
        isolate(&mut w2, carrier);
        place(&mut w2, enemy_destroyer, (cpos2.0 + 4.5, cpos2.1));
        update_detection(&mut w2, DT);
        assert_eq!(
            w2.contact_level(Side::Player, enemy_destroyer),
            Some(ContactState::Uncertain)
        );
        place(&mut w2, enemy_destroyer, (cpos2.0 + 5.4, cpos2.1));
        update_detection(&mut w2, DT);
        assert_eq!(
            w2.contact_level(Side::Player, enemy_destroyer),
            Some(ContactState::Uncertain)
        );
        place(&mut w2, enemy_destroyer, (cpos2.0 + 5.6, cpos2.1));
        update_detection(&mut w2, DT);
        assert!(w2.contact_level(Side::Player, enemy_destroyer).is_none());
        assert!(w2.contacts(Side::Player).iter().all(|c| c.ghost));

        // Re-detection clears the ghost and returns a live contact.
        place(&mut w2, enemy_destroyer, (cpos2.0 + 3.0, cpos2.1));
        update_detection(&mut w2, DT);
        let contacts = w2.contacts(Side::Player);
        assert_eq!(contacts.len(), 1);
        assert!(!contacts[0].ghost);
        assert_eq!(contacts[0].ship_id, Some(enemy_destroyer));

        // Ghost ages and is pruned after GHOST_SECS (30 s).
        let mut w3 = World::default_scenario();
        let cpos3 = w3.ship(carrier).unwrap().pos;
        isolate(&mut w3, carrier);
        place(&mut w3, enemy_destroyer, (cpos3.0 + 3.0, cpos3.1));
        update_detection(&mut w3, DT);
        place(&mut w3, enemy_destroyer, (17.0, -17.0));
        update_detection(&mut w3, DT);
        assert!(w3
            .contacts(Side::Player)
            .iter()
            .any(|c| c.ghost && c.age == 0.0));
        for _ in 0..10 {
            update_detection(&mut w3, 2.0);
        }
        let ghost = w3
            .contacts(Side::Player)
            .into_iter()
            .find(|c| c.ghost)
            .expect("ghost still remembered");
        assert!((ghost.age - 20.0).abs() < 0.5);
        assert!(GHOST_SECS > 20.0);
        for _ in 0..6 {
            update_detection(&mut w3, 2.0);
        }
        assert!(!w3.contacts(Side::Player).iter().any(|c| c.ghost));

        // Destroyed enemy ships are removed from live contacts and ghosts.
        let mut w4 = World::default_scenario();
        let cpos4 = w4.ship(carrier).unwrap().pos;
        isolate(&mut w4, carrier);
        place(&mut w4, enemy_destroyer, (cpos4.0 + 3.0, cpos4.1));
        update_detection(&mut w4, DT);
        assert_eq!(w4.contacts(Side::Player).len(), 1);
        w4.apply_damage(enemy_destroyer, 1.0e6);
        assert!(w4.contacts(Side::Player).is_empty());
    }

    // ------------------------------------------------------------------
    // Fleet orders and rejections
    // ------------------------------------------------------------------

    #[test]
    fn fleet_move_keeps_slots_and_individual_override_clears() {
        let mut world = World::default_scenario();
        let carrier = player_ship(&world, ShipKind::Carrier);
        let escorts: Vec<ShipId> = world
            .ships
            .iter()
            .filter(|s| s.side == Side::Player && s.kind != ShipKind::Carrier)
            .map(|s| s.id)
            .collect();
        let slots_before: Vec<_> = escorts
            .iter()
            .map(|&id| world.formation_slot(Side::Player, id).unwrap())
            .collect();

        world
            .issue(Side::Player, Command::FleetMove { dest: (0.0, 0.0) })
            .unwrap();
        // 4 s at fleet speed (slowest ship = carrier 0.5): anchor moved east.
        run_steps(&mut world, 4.0);
        let cpos = world.ship(carrier).unwrap().pos;
        assert!((cpos.0 - (-6.5 + 2.0)).abs() < 0.05, "carrier x = {}", cpos.0);
        assert!(cpos.1.abs() < 0.05);
        for &id in &escorts {
            let pos = world.ship(id).unwrap().pos;
            let slot = world.formation_slot(Side::Player, id).unwrap();
            assert!(
                dist(pos, slot) < 0.12,
                "escort {id:?} at {pos:?}, slot {slot:?}, before {:?}",
                slots_before
            );
        }

        // Individual ShipMove override pulls one destroyer off its slot.
        let destroyer = player_ship(&world, ShipKind::Destroyer);
        let near = player_ship(&world, ShipKind::Frigate);
        world
            .issue(
                Side::Player,
                Command::ShipMove {
                    ship: destroyer,
                    dest: (-2.0, 5.0),
                },
            )
            .unwrap();
        assert!(world.ship(destroyer).unwrap().individual.is_some());
        assert!(world.ship(near).unwrap().individual.is_none());
        run_steps(&mut world, 3.0);
        let dpos = world.ship(destroyer).unwrap().pos;
        let dslot = world.formation_slot(Side::Player, destroyer).unwrap();
        assert!(dist(dpos, dslot) > 1.0, "destroyer should leave the slot");
        assert!(dpos.1 > 0.8, "destroyer should move north");

        // A new fleet order clears the individual override and the slot
        // resumes; holding the anchor lets the destroyer rejoin its slot.
        let cpos_hold = world.ship(carrier).unwrap().pos;
        world
            .issue(Side::Player, Command::FleetMove { dest: cpos_hold })
            .unwrap();
        assert!(world.ship(destroyer).unwrap().individual.is_none());
        run_steps(&mut world, 6.0);
        let dpos = world.ship(destroyer).unwrap().pos;
        let dslot = world.formation_slot(Side::Player, destroyer).unwrap();
        assert!(
            dist(dpos, dslot) < 0.15,
            "destroyer should rejoin the slot: {dpos:?} vs {dslot:?}"
        );

        // An override whose destination is reached is cleared automatically.
        world
            .issue(
                Side::Player,
                Command::ShipMove {
                    ship: near,
                    dest: (1.0, -1.0),
                },
            )
            .unwrap();
        let mut arrived_steps = 0usize;
        while world.ship(near).unwrap().individual.is_some() && arrived_steps < 60 * 20 {
            step(&mut world, DT);
            arrived_steps += 1;
        }
        assert!(world.ship(near).unwrap().individual.is_none());
        let npos = world.ship(near).unwrap().pos;
        assert!(dist(npos, (1.0, -1.0)) < 0.25, "arrived at {npos:?}");
    }

    #[test]
    fn order_rejections_are_checked() {
        let mut world = World::default_scenario();
        let p_carrier = player_ship(&world, ShipKind::Carrier);
        let p_destroyer = player_ship(&world, ShipKind::Destroyer);
        let e_destroyer = enemy_ship(&world, ShipKind::Destroyer);
        let p_strike = player_squadron(&world, SquadronKind::Strike, 0);
        let p_strike2 = player_squadron(&world, SquadronKind::Strike, 1);
        let p_awacs = player_squadron(&world, SquadronKind::Awacs, 0);
        let e_squadron = world
            .squadrons
            .iter()
            .find(|s| s.side == Side::Enemy)
            .unwrap()
            .id;

        // Unknown ids.
        assert_eq!(
            world.issue(Side::Player, Command::ShipMove { ship: ShipId(999), dest: (0.0, 0.0) }),
            Err(crate::game::world::Reject::UnknownShip)
        );
        assert_eq!(
            world.issue(Side::Player, Command::FleetAttack { target: ShipId(999) }),
            Err(crate::game::world::Reject::UnknownShip)
        );
        assert_eq!(
            world.issue(
                Side::Player,
                Command::SquadronOrder {
                    squadron: SquadronId(999),
                    order: AirOrder::Return
                }
            ),
            Err(crate::game::world::Reject::UnknownSquadron)
        );

        // Ownership.
        assert_eq!(
            world.issue(Side::Player, Command::ShipMove { ship: e_destroyer, dest: (0.0, 0.0) }),
            Err(crate::game::world::Reject::NotOwned)
        );
        assert_eq!(
            world.issue(
                Side::Player,
                Command::SquadronOrder {
                    squadron: e_squadron,
                    order: AirOrder::Patrol { pos: (0.0, 0.0) }
                }
            ),
            Err(crate::game::world::Reject::NotOwned)
        );
        assert_eq!(
            world.issue(Side::Enemy, Command::ShipMove { ship: p_carrier, dest: (0.0, 0.0) }),
            Err(crate::game::world::Reject::NotOwned)
        );

        // Attack targets must be enemy, alive and currently detected.
        assert_eq!(
            world.issue(Side::Player, Command::ShipAttack { ship: p_destroyer, target: p_carrier }),
            Err(crate::game::world::Reject::InvalidTarget)
        );
        assert_eq!(
            world.issue(Side::Player, Command::ShipAttack { ship: p_destroyer, target: e_destroyer }),
            Err(crate::game::world::Reject::InvalidTarget)
        );
        assert_eq!(
            world.issue(Side::Player, Command::FleetAttack { target: e_destroyer }),
            Err(crate::game::world::Reject::InvalidTarget)
        );
        // Make the enemy destroyer detected (Confirmed), then it is valid.
        let cpos = world.ship(p_carrier).unwrap().pos;
        place(&mut world, e_destroyer, (cpos.0 + 3.0, cpos.1));
        update_detection(&mut world, DT);
        world
            .issue(Side::Player, Command::ShipAttack { ship: p_destroyer, target: e_destroyer })
            .unwrap();
        world
            .issue(Side::Player, Command::FleetAttack { target: e_destroyer })
            .unwrap();
        // A dead enemy target is invalid.
        world.apply_damage(e_destroyer, 1.0e6);
        assert_eq!(
            world.issue(Side::Player, Command::ShipAttack { ship: p_destroyer, target: e_destroyer }),
            Err(crate::game::world::Reject::InvalidTarget)
        );

        // AWACS cannot attack.
        for order in [
            AirOrder::AttackShip { target: e_destroyer },
            AirOrder::AttackArea { pos: (0.0, 0.0) },
        ] {
            assert_eq!(
                world.issue(Side::Player, Command::SquadronOrder { squadron: p_awacs, order }),
                Err(crate::game::world::Reject::WrongUnitKind)
            );
        }

        // Launch cooldown: second launch within 4 s is NotReady.
        world
            .issue(
                Side::Player,
                Command::SquadronOrder {
                    squadron: p_strike,
                    order: AirOrder::Patrol { pos: (0.0, 0.0) },
                },
            )
            .unwrap();
        assert_eq!(
            world.issue(
                Side::Player,
                Command::SquadronOrder {
                    squadron: p_strike2,
                    order: AirOrder::Patrol { pos: (0.0, 0.0) },
                }
            ),
            Err(crate::game::world::Reject::NotReady)
        );
        // Return is a no-op Ok for a squadron in the hangar.
        assert_eq!(
            world.issue(
                Side::Player,
                Command::SquadronOrder {
                    squadron: p_strike2,
                    order: AirOrder::Return,
                }
            ),
            Ok(())
        );
        run_steps(&mut world, LAUNCH_COOLDOWN_SECS + 0.2);
        world
            .issue(
                Side::Player,
                Command::SquadronOrder {
                    squadron: p_strike2,
                    order: AirOrder::Patrol { pos: (0.0, 0.0) },
                },
            )
            .unwrap();

        // Dead ships cannot be ordered.
        let dead = player_ship(&world, ShipKind::Frigate);
        world.apply_damage(dead, 1.0e6);
        assert_eq!(
            world.issue(Side::Player, Command::ShipMove { ship: dead, dest: (0.0, 0.0) }),
            Err(crate::game::world::Reject::CannotOrder)
        );
    }

    // ------------------------------------------------------------------
    // Squadron lifecycle
    // ------------------------------------------------------------------

    #[test]
    fn squadron_launch_patrol_attack_return_recover_rearm() {
        let mut world = World::default_scenario();
        let carrier = player_ship(&world, ShipKind::Carrier);
        let cpos = world.ship(carrier).unwrap().pos;
        let strike = player_squadron(&world, SquadronKind::Strike, 0);

        // Launch at the carrier position with full fuel and 8 missiles.
        world
            .issue(
                Side::Player,
                Command::SquadronOrder {
                    squadron: strike,
                    order: AirOrder::Patrol { pos: (-2.0, 3.0) },
                },
            )
            .unwrap();
        let sq = world.squadron(strike).unwrap();
        assert!(matches!(sq.state, SquadronState::Airborne));
        assert_eq!(sq.pos, cpos);
        assert_eq!(sq.fuel, 100.0);
        assert_eq!(sq.missiles, 8);
        assert_eq!(sq.alive_planes(), 4);

        // Patrol orbits at radius 0.6 around the patrol point.
        run_steps(&mut world, 8.0);
        let sq = world.squadron(strike).unwrap();
        let d = dist(sq.pos, (-2.0, 3.0));
        assert!((d - 0.6).abs() < 0.12, "orbit distance {d}");
        assert!((sq.fuel - 96.0).abs() < 0.6, "fuel {}", sq.fuel);

        // Attack a detected enemy ship just outside the player carrier radar
        // edge: place it 3.0 units from the carrier (Confirmed).
        let enemy = enemy_ship(&world, ShipKind::Destroyer);
        place(&mut world, enemy, (cpos.0 + 3.0, cpos.1));
        update_detection(&mut world, DT);
        let hp_before = world.ship(enemy).unwrap().hp;
        world
            .issue(
                Side::Player,
                Command::SquadronOrder {
                    squadron: strike,
                    order: AirOrder::AttackShip { target: enemy },
                },
            )
            .unwrap();
        run_steps(&mut world, 6.0);
        let sq = world.squadron(strike).unwrap();
        assert!(sq.missiles < 8, "missiles {}", sq.missiles);
        assert_eq!(sq.order, AirOrder::AttackShip { target: enemy });
        assert!(world.ship(enemy).unwrap().hp < hp_before);
        let _ = sq;

        // Emptying the missile rack forces an automatic Return.
        if let Some(s) = world.squadrons.iter_mut().find(|s| s.id == strike) {
            s.missiles = 1;
            s.cooldown = 0.0;
        }
        let enemy_hp = world.ship(enemy).unwrap().hp;
        run_steps(&mut world, 0.5);
        let sq = world.squadron(strike).unwrap();
        assert_eq!(sq.missiles, 0);
        assert_eq!(sq.order, AirOrder::Return, "auto return on no missiles");
        assert!(world.ship(enemy).unwrap().hp <= enemy_hp);

        // Return, recovery and rearm: flies back, lands for 5 s, then 5 s in
        // the hangar before it can launch again.
        assert!(matches!(world.squadron(strike).unwrap().state, SquadronState::Airborne));
        let mut recovery_time = 0.0_f32;
        while world.squadron(strike).unwrap().is_airborne() && recovery_time < 30.0 {
            step(&mut world, DT);
            recovery_time += DT;
        }
        assert!(
            recovery_time > RECOVERY_SECS,
            "recovery (travel + {RECOVERY_SECS} s landing) took {recovery_time}"
        );
        let sq = world.squadron(strike).unwrap().clone();
        // Once in the hangar it is refuelled, rearmed and repaired, but still
        // locked for REARM_SECS.
        let rearm_ready = match sq.state {
            SquadronState::Hangar { ready_in } => ready_in,
            other => panic!("expected hangar, got {other:?}"),
        };
        assert!(rearm_ready > 0.0 && rearm_ready <= REARM_SECS);
        assert_eq!(sq.fuel, 100.0);
        assert_eq!(sq.missiles, 8);
        assert!(sq.planes.iter().all(|p| p.hp == p.max_hp));
        assert_eq!(
            world.issue(
                Side::Player,
                Command::SquadronOrder {
                    squadron: strike,
                    order: AirOrder::Patrol { pos: (-4.0, 0.0) },
                }
            ),
            Err(crate::game::world::Reject::NotReady)
        );

        run_steps(&mut world, REARM_SECS + 0.2);
        world
            .issue(
                Side::Player,
                Command::SquadronOrder {
                    squadron: strike,
                    order: AirOrder::Patrol { pos: (-4.0, 0.0) },
                },
            )
            .unwrap();
        assert!(matches!(world.squadron(strike).unwrap().state, SquadronState::Airborne));
    }

    #[test]
    fn one_squadron_recovers_at_a_time() {
        let mut world = World::default_scenario();
        let carrier = player_ship(&world, ShipKind::Carrier);
        let cpos = world.ship(carrier).unwrap().pos;
        let s1 = player_squadron(&world, SquadronKind::Strike, 0);
        let s2 = player_squadron(&world, SquadronKind::Strike, 1);

        for (i, &id) in [s1, s2].iter().enumerate() {
            world
                .issue(
                    Side::Player,
                    Command::SquadronOrder {
                        squadron: id,
                        order: AirOrder::Patrol { pos: (cpos.0 + 2.0 + i as f32, cpos.1) },
                    },
                )
                .map(|_| ())
                .ok();
            // Bypass the per-side launch cooldown for the setup.
            run_steps(&mut world, LAUNCH_COOLDOWN_SECS + 0.1);
        }
        assert!(world.squadron(s1).unwrap().is_airborne());
        assert!(world.squadron(s2).unwrap().is_airborne());

        // Bring both next to the carrier and order them home at the same time.
        place_squadron(&mut world, s1, (cpos.0 + 0.4, cpos.1));
        place_squadron(&mut world, s2, (cpos.0 + 0.4, cpos.1));
        for id in [s1, s2] {
            world
                .issue(
                    Side::Player,
                    Command::SquadronOrder {
                        squadron: id,
                        order: AirOrder::Return,
                    },
                )
                .unwrap();
        }
        run_steps(&mut world, 1.0);
        let hangar_count = [s1, s2]
            .iter()
            .filter(|&&id| matches!(world.squadron(id).unwrap().state, SquadronState::Hangar { .. }))
            .count();
        assert_eq!(hangar_count, 0, "recovery takes RECOVERY_SECS while Airborne");
        assert!(world.squadron(s1).unwrap().is_airborne());
        assert!(world.squadron(s2).unwrap().is_airborne());

        run_steps(&mut world, RECOVERY_SECS);
        let in_hangar: Vec<bool> = [s1, s2]
            .iter()
            .map(|&id| matches!(world.squadron(id).unwrap().state, SquadronState::Hangar { .. }))
            .collect();
        assert_eq!(in_hangar.iter().filter(|&&b| b).count(), 1, "one at a time");
        // The waiting squadron is still airborne, orbiting the carrier.
        let waiting = if in_hangar[0] { s2 } else { s1 };
        let wsq = world.squadron(waiting).unwrap();
        assert!(wsq.is_airborne());
        assert_eq!(wsq.order, AirOrder::Return);
        assert!(dist(wsq.pos, cpos) < 1.6);

        // After the first finishes, the second gets its own landing slot.
        run_steps(&mut world, RECOVERY_SECS + 1.0);
        for id in [s1, s2] {
            assert!(matches!(
                world.squadron(id).unwrap().state,
                SquadronState::Hangar { .. }
            ));
        }
    }

    #[test]
    fn squadron_is_destroyed_by_fuel_out_and_carrier_loss() {
        // Fuel exhaustion: all planes ditch, stats and log updated.
        let mut world = World::default_scenario();
        let strike = player_squadron(&world, SquadronKind::Strike, 0);
        world
            .issue(
                Side::Player,
                Command::SquadronOrder {
                    squadron: strike,
                    order: AirOrder::Patrol { pos: (0.0, 0.0) },
                },
            )
            .unwrap();
        if let Some(s) = world.squadrons.iter_mut().find(|s| s.id == strike) {
            s.fuel = 0.02;
        }
        let log_before = world.log.len();
        run_steps(&mut world, 0.5);
        let sq = world.squadron(strike).unwrap();
        assert!(!sq.is_alive());
        assert_eq!(sq.alive_planes(), 0);
        assert_eq!(world.stats.aircraft_lost, 4);
        assert!(world.log.len() > log_before);
        assert_eq!(
            world.issue(
                Side::Player,
                Command::SquadronOrder {
                    squadron: strike,
                    order: AirOrder::Patrol { pos: (0.0, 0.0) },
                }
            ),
            Err(crate::game::world::Reject::CannotOrder)
        );

        // Automatic return when fuel drops to 25 %.
        let mut world = World::default_scenario();
        let strike = player_squadron(&world, SquadronKind::Strike, 0);
        world
            .issue(
                Side::Player,
                Command::SquadronOrder {
                    squadron: strike,
                    order: AirOrder::Patrol { pos: (-4.0, 4.0) },
                },
            )
            .unwrap();
        if let Some(s) = world.squadrons.iter_mut().find(|s| s.id == strike) {
            s.fuel = 25.1;
        }
        run_steps(&mut world, 0.5);
        assert_eq!(world.squadron(strike).unwrap().order, AirOrder::Return);

        // Anti-aircraft fire damages and eventually destroys aircraft.
        let mut world = World::default_scenario();
        let strike = player_squadron(&world, SquadronKind::Strike, 0);
        world
            .issue(
                Side::Player,
                Command::SquadronOrder {
                    squadron: strike,
                    order: AirOrder::Patrol { pos: (7.0, 0.0) },
                },
            )
            .unwrap();
        place_squadron(&mut world, strike, (7.0, 0.0));
        let total_hp = |w: &World| -> f32 {
            w.squadron(strike).unwrap().planes.iter().map(|p| p.hp.max(0.0)).sum()
        };
        let hp_before = total_hp(&world);
        run_steps(&mut world, 1.0);
        assert!(total_hp(&world) < hp_before, "AA should hit aircraft");

        // Direct plane kills update stats, log and remove the squadron once
        // every plane is gone.
        let mut world = World::default_scenario();
        let strike = player_squadron(&world, SquadronKind::Strike, 0);
        world
            .issue(
                Side::Player,
                Command::SquadronOrder {
                    squadron: strike,
                    order: AirOrder::Patrol { pos: (-4.0, 0.0) },
                },
            )
            .unwrap();
        let log_before = world.log.len();
        for _ in 0..4 {
            world.apply_plane_damage(strike, 1000.0);
        }
        let sq = world.squadron(strike).unwrap();
        assert!(!sq.is_alive());
        assert_eq!(sq.alive_planes(), 0);
        assert_eq!(world.stats.aircraft_lost, 4);
        assert!(world.log.len() > log_before);
        assert_eq!(
            world.issue(
                Side::Player,
                Command::SquadronOrder {
                    squadron: strike,
                    order: AirOrder::Patrol { pos: (-4.0, 0.0) },
                }
            ),
            Err(crate::game::world::Reject::CannotOrder)
        );

        // Carrier sunk: airborne squadrons are lost after 20 s.
        let mut world = World::default_scenario();
        let awacs = player_squadron(&world, SquadronKind::Awacs, 0);
        world
            .issue(
                Side::Player,
                Command::SquadronOrder {
                    squadron: awacs,
                    order: AirOrder::Patrol { pos: (-4.0, 0.0) },
                },
            )
            .unwrap();
        let carrier = player_ship(&world, ShipKind::Carrier);
        world.apply_damage(carrier, 1.0e6);
        run_steps(&mut world, 19.0);
        assert!(world.squadron(awacs).unwrap().is_airborne());
        assert!(world.squadron(awacs).unwrap().is_alive());
        run_steps(&mut world, 2.0);
        let sq = world.squadron(awacs).unwrap();
        assert!(!sq.is_alive());
        assert_eq!(sq.alive_planes(), 0);
        assert_eq!(world.stats.aircraft_lost, 1);

        // No launching without a carrier.
        let strike = player_squadron(&world, SquadronKind::Strike, 0);
        assert_eq!(
            world.issue(
                Side::Player,
                Command::SquadronOrder {
                    squadron: strike,
                    order: AirOrder::Patrol { pos: (0.0, 0.0) },
                }
            ),
            Err(crate::game::world::Reject::CannotOrder)
        );
    }

    // ------------------------------------------------------------------
    // Combat and victory conditions
    // ------------------------------------------------------------------

    #[test]
    fn victory_conditions_and_end_reasons() {
        let objectives = Objectives::default_scenario();

        // Carrier sunk -> loss and CarrierSunk (escorts still afloat).
        let mut world = World::default_scenario();
        let carrier = player_ship(&world, ShipKind::Carrier);
        world.apply_damage(carrier, 1.0e6);
        assert_eq!(objectives.check_result(&world), GameResult::EnemyWins);
        assert_eq!(
            objectives.end_reason(&world, GameResult::EnemyWins),
            EndReason::CarrierSunk
        );

        // All surface ships sunk -> FleetDestroyed (takes priority).
        let mut world = World::default_scenario();
        let enemy_ships: Vec<ShipId> = world
            .ships
            .iter()
            .filter(|s| s.side == Side::Enemy)
            .map(|s| s.id)
            .collect();
        for id in enemy_ships {
            world.apply_damage(id, 1.0e6);
        }
        assert_eq!(objectives.check_result(&world), GameResult::PlayerWins);
        assert_eq!(
            objectives.end_reason(&world, GameResult::PlayerWins),
            EndReason::FleetDestroyed
        );

        // Timeout: higher total hull HP of afloat surface ships wins.
        let mut world = World::default_scenario();
        let enemy_carrier = enemy_ship(&world, ShipKind::Carrier);
        world.apply_damage(enemy_carrier, 50.0);
        world.clock = TIMEOUT_SECS - 0.01;
        run_steps(&mut world, 0.1);
        assert!(world.clock >= TIMEOUT_SECS);
        assert_eq!(objectives.check_result(&world), GameResult::PlayerWins);
        assert_eq!(
            objectives.end_reason(&world, GameResult::PlayerWins),
            EndReason::Timeout
        );

        // Timeout with the player weaker: enemy wins.
        let mut world = World::default_scenario();
        let player_carrier = player_ship(&world, ShipKind::Carrier);
        world.apply_damage(player_carrier, 50.0);
        world.clock = TIMEOUT_SECS - 0.01;
        run_steps(&mut world, 0.1);
        assert_eq!(objectives.check_result(&world), GameResult::EnemyWins);
        assert_eq!(
            objectives.end_reason(&world, GameResult::EnemyWins),
            EndReason::Timeout
        );

        // Timeout with equal HP: the player loses ties.
        let mut world = World::default_scenario();
        world.clock = TIMEOUT_SECS;
        assert_eq!(objectives.check_result(&world), GameResult::EnemyWins);
        assert_eq!(
            objectives.end_reason(&world, GameResult::EnemyWins),
            EndReason::Timeout
        );

        // Simultaneous destruction: both carriers sunk in the same step ->
        // the player loses ties.
        let mut world = World::default_scenario();
        let pc = player_ship(&world, ShipKind::Carrier);
        let ec = enemy_ship(&world, ShipKind::Carrier);
        world.apply_damage(pc, 1.0e6);
        world.apply_damage(ec, 1.0e6);
        assert_eq!(objectives.check_result(&world), GameResult::EnemyWins);
        assert_eq!(
            objectives.end_reason(&world, GameResult::EnemyWins),
            EndReason::CarrierSunk
        );

        // All ships of both sides sunk -> player loses (tie) -> FleetDestroyed.
        let mut world = World::default_scenario();
        let all: Vec<ShipId> = world.ships.iter().map(|s| s.id).collect();
        for id in all {
            world.apply_damage(id, 1.0e6);
        }
        assert_eq!(objectives.check_result(&world), GameResult::EnemyWins);
        assert_eq!(
            objectives.end_reason(&world, GameResult::EnemyWins),
            EndReason::FleetDestroyed
        );
    }

    #[test]
    fn simultaneous_fire_resolves_symmetrically() {
        // Two identical destroyers in range of each other with lethal
        // damage both fire on the same step: both shots apply.
        let mut world = World::default_scenario();
        let p = player_ship(&world, ShipKind::Destroyer);
        let e = enemy_ship(&world, ShipKind::Destroyer);
        let far = (17.0, 17.0);
        for s in &mut world.ships {
            if s.id != p && s.id != e {
                s.pos = far;
            }
        }
        let anchor = (0.0, 0.0);
        place(&mut world, p, anchor);
        place(&mut world, e, (2.0, 0.0));
        world.fleets[0].order = FleetOrder::Hold;
        world.fleets[1].order = FleetOrder::Hold;
        // Both need a valid contact for auto-fire; make them see each other
        // (player sees enemy in ship radar; enemy sees player too).
        update_detection(&mut world, DT);
        assert!(world.is_detected(Side::Player, e));
        assert!(world.is_detected(Side::Enemy, p));
        for s in &mut world.ships {
            if s.id == p || s.id == e {
                s.hp = 1.0;
                s.cooldown = 0.0;
            }
        }
        step(&mut world, DT);
        assert_eq!(world.ship(p).unwrap().hp, 0.0, "player destroyer should sink");
        assert_eq!(world.ship(e).unwrap().hp, 0.0, "enemy destroyer should sink");
        assert_eq!(world.stats.ships_lost, 1);
        assert_eq!(world.stats.enemy_ships_lost, 1);
    }

    // ------------------------------------------------------------------
    // Determinism and balance
    // ------------------------------------------------------------------

    fn mix(h: &mut u64, v: u64) {
        *h ^= v;
        *h = h.wrapping_mul(0x100000001b3);
    }

    fn mix_f32(h: &mut u64, v: f32) {
        mix(h, v.to_bits() as u64);
    }

    fn mix_point(h: &mut u64, p: (f32, f32)) {
        mix_f32(h, p.0);
        mix_f32(h, p.1);
    }

    fn state_hash(world: &World) -> u64 {
        let mut h: u64 = 0xcbf29ce484222325;
        mix_f32(&mut h, world.clock);
        mix(&mut h, world.stats.ships_lost as u64);
        mix(&mut h, world.stats.aircraft_lost as u64);
        mix(&mut h, world.stats.missiles_fired as u64);
        mix(&mut h, world.stats.enemy_ships_lost as u64);
        mix(&mut h, world.stats.enemy_aircraft_lost as u64);
        for fleet in &world.fleets {
            mix(&mut h, fleet.formation as u64);
            mix_f32(&mut h, fleet.heading);
            match fleet.order {
                FleetOrder::Hold => mix(&mut h, 0),
                FleetOrder::Move { dest } => {
                    mix(&mut h, 1);
                    mix_point(&mut h, dest);
                }
                FleetOrder::Attack { target } => {
                    mix(&mut h, 2);
                    mix(&mut h, target.0);
                }
            }
        }
        for s in &world.ships {
            mix(&mut h, s.id.0);
            mix(&mut h, s.hp.to_bits() as u64);
            mix_f32(&mut h, s.cooldown);
            mix_f32(&mut h, s.aa_cooldown);
            mix_point(&mut h, s.pos);
            mix_f32(&mut h, s.heading);
            mix(&mut h, s.is_alive() as u64);
            match s.individual {
                None => mix(&mut h, 0),
                Some(crate::game::entities::ShipOrder::Move { dest }) => {
                    mix(&mut h, 1);
                    mix_point(&mut h, dest);
                }
                Some(crate::game::entities::ShipOrder::AttackShip { target }) => {
                    mix(&mut h, 2);
                    mix(&mut h, target.0);
                }
            }
        }
        for sq in &world.squadrons {
            mix(&mut h, sq.id.0);
            mix_f32(&mut h, sq.pos.0);
            mix_f32(&mut h, sq.pos.1);
            mix_f32(&mut h, sq.fuel);
            mix(&mut h, sq.missiles as u64);
            mix_f32(&mut h, sq.cooldown);
            match sq.state {
                SquadronState::Hangar { ready_in } => {
                    mix(&mut h, 0);
                    mix_f32(&mut h, ready_in);
                }
                SquadronState::Airborne => mix(&mut h, 1),
            }
            match sq.order {
                AirOrder::Patrol { pos } => {
                    mix(&mut h, 0);
                    mix_point(&mut h, pos);
                }
                AirOrder::AttackShip { target } => {
                    mix(&mut h, 1);
                    mix(&mut h, target.0);
                }
                AirOrder::AttackArea { pos } => {
                    mix(&mut h, 2);
                    mix_point(&mut h, pos);
                }
                AirOrder::Return => mix(&mut h, 3),
            }
            for p in &sq.planes {
                mix_f32(&mut h, p.hp);
            }
        }
        for c in world.contacts(Side::Player).iter().chain(world.contacts(Side::Enemy).iter()) {
            mix(&mut h, c.ship_id.map_or(0, |id| id.0));
            mix(&mut h, c.state as u64 + 1);
            mix(&mut h, c.ghost as u64 + 2);
            mix_point(&mut h, c.pos);
            mix(&mut h, c.age.to_bits() as u64);
        }
        h
    }

    #[test]
    fn simulation_is_deterministic() {
        let run = || {
            let mut world = World::default_scenario();
            let mut ai = Ai::new();
            let mut player = PlayerController::new(Strategy::FleetAttack);
            let mut hashes = Vec::new();
            for second in 0..90 {
                for _ in 0..60 {
                    player.update(&mut world, DT);
                    ai.update(&mut world, DT);
                }
                hashes.push(state_hash(&world));
                let _ = second;
            }
            hashes
        };
        let a = run();
        let b = run();
        assert_eq!(a, b, "identical orders must produce identical states");
        // The state must actually evolve (guard against a trivial hash).
        assert!(a.windows(2).any(|w| w[0] != w[1]));
    }

    #[test]
    fn enemy_cpu_beats_idle_player_within_timeout() {
        let out = simulate(Strategy::Idle, false);
        assert_eq!(out.result, GameResult::EnemyWins);
        assert!(out.seconds < TIMEOUT_SECS, "seconds = {}", out.seconds);
        assert!(out.player_carrier_hp <= 0.0 || out.ships_lost >= 1);
        assert!(out.seconds > 10.0, "idle player should not die instantly");
    }

    #[test]
    fn sensible_player_matches_last_between_90_and_180_seconds() {
        // Balance contract for the tuned scenario: the sensible player loses
        // or wins inside the 90..=180 s window, and never stalls.
        let out = simulate(Strategy::FleetAttack, false);
        assert_ne!(out.result, GameResult::Ongoing);
        assert!(
            (90.0..=180.0).contains(&out.seconds),
            "FleetAttack match lasted {:.1}s",
            out.seconds
        );
        assert!(out.missiles_fired > 0);
        assert!(out.enemy_carrier_hp < 720.0);
        assert!(out.enemy_ships_lost >= 1);
    }

    #[test]
    fn cpu_vs_cpu_mirrored_finishes_without_panic() {
        let mut world = World::default_scenario();
        let objectives = Objectives::default_scenario();
        let mut player_cpu = Ai::for_side(Side::Player);
        let mut enemy_cpu = Ai::for_side(Side::Enemy);
        let mut elapsed = 0.0_f32;
        let mut result = GameResult::Ongoing;
        while elapsed < 310.0 {
            player_cpu.update(&mut world, DT);
            enemy_cpu.update(&mut world, DT);
            elapsed += DT;
            result = objectives.check_result(&world);
            if result != GameResult::Ongoing {
                break;
            }
        }
        assert_ne!(result, GameResult::Ongoing);
        assert!(elapsed <= TIMEOUT_SECS + 1.0);
        // Mirrored logic must not leave the world in an inconsistent state.
        for s in &world.ships {
            assert!(s.hp >= 0.0 && s.hp <= s.max_hp + 1e-3);
            assert!(s.pos.0.abs() <= WORLD_HALF + 1e-3);
            assert!(s.pos.1.abs() <= WORLD_HALF + 1e-3);
        }
        assert!(world.clock <= TIMEOUT_SECS + 1.0);
        assert!(PLAYER_START.0 < 0.0 && ENEMY_START.0 > 0.0);
    }

    #[test]
    fn air_first_player_also_finishes_within_timeout() {
        let out = simulate(Strategy::AirFirst, false);
        assert_ne!(out.result, GameResult::Ongoing);
        assert!(out.seconds <= TIMEOUT_SECS);
        assert!(out.missiles_fired > 0 || out.aircraft_lost > 0);
    }

    #[test]
    fn combined_player_wins_in_target_window_but_not_trivially() {
        let out = simulate(Strategy::Combined, false);
        assert_eq!(out.result, GameResult::PlayerWins);
        assert_eq!(out.end_reason, Some(EndReason::CarrierSunk));
        assert!(
            (110.0..=170.0).contains(&out.seconds),
            "Combined match lasted {:.1}s",
            out.seconds
        );
        assert!(
            (1..=2).contains(&out.ships_lost),
            "Combined ships_lost = {}",
            out.ships_lost
        );
        assert!(
            out.aircraft_lost >= 3,
            "Combined aircraft_lost = {}",
            out.aircraft_lost
        );
        assert!(out.enemy_carrier_hp <= 0.0);
        assert!(out.missiles_fired > 0);
        // Deterministic repeat.
        let again = simulate(Strategy::Combined, false);
        assert_eq!(out.seconds, again.seconds);
        assert_eq!(out.ships_lost, again.ships_lost);
        assert_eq!(out.aircraft_lost, again.aircraft_lost);
    }
}
