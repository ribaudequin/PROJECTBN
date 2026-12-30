//! Enemy CPU commander and the `Ai` driver.
//!
//! The commander is symmetric and deterministic: it only reads the public
//! world queries (`contacts`, `detected_enemy_ships`, fleet state) and only
//! changes the world through `World::issue(side, Command)`. It runs on a
//! fixed 0.5 s decision interval.

use crate::game::entities::{
    AirOrder, ContactLevel, ContactState, ShipId, ShipKind, Side, SquadronId, SquadronKind,
    SquadronState,
};
use crate::game::objectives::{GameResult, Objectives};
use crate::game::step::step;
use crate::game::world::{
    Command, ContactView, ENEMY_START, FleetOrder, PLAYER_START, World,
};

const STEP: f32 = 1.0 / 60.0;
/// Seconds between commander decisions.
pub const DECISION_INTERVAL: f32 = 0.5;
/// How far ahead of the fleet the AWACS patrols.
const AWACS_LEAD: f32 = 4.5;

/// Simulation driver: advances the world in fixed 1/60 s sub-steps and lets
/// the commander of `side` issue orders every 0.5 s.
pub struct Ai {
    side: Side,
    decision_timer: f32,
}

impl Ai {
    /// Enemy AI (commands [`Side::Enemy`]).
    pub fn new() -> Self {
        Self {
            side: Side::Enemy,
            decision_timer: 0.0,
        }
    }

    /// AI for an arbitrary side (used for mirrored CPU-vs-CPU runs).
    #[allow(dead_code)]
    pub fn for_side(side: Side) -> Self {
        Self {
            side,
            decision_timer: 0.0,
        }
    }

    /// Advances the simulation by `dt` real seconds (already scaled by the
    /// selected game speed). Runs commander decisions, simulation sub-steps
    /// and cosmetic effects.
    pub fn update(&mut self, world: &mut World, dt: f32) {
        if dt <= 0.0 {
            return;
        }
        let dt = dt.min(0.5);
        let objectives = Objectives::default_scenario();
        if objectives.check_result(world) != GameResult::Ongoing {
            world.update_effects(dt);
            return;
        }
        let mut remaining = dt;
        while remaining > 1e-6 {
            let sub = remaining.min(STEP);
            self.decision_timer -= sub;
            if self.decision_timer <= 0.0 {
                self.decision_timer += DECISION_INTERVAL;
                commander_decide(world, self.side);
            }
            step(world, sub);
            remaining -= sub;
            if objectives.check_result(world) != GameResult::Ongoing {
                break;
            }
        }
        world.update_effects(dt);
    }
}

impl Default for Ai {
    fn default() -> Self {
        Self::new()
    }
}

/// One commander decision for `side`. Safe to call for either side.
pub fn commander_decide(world: &mut World, side: Side) {
    let Some(anchor) = world.fleet_anchor(side) else {
        return;
    };
    let opponent_home = match side {
        Side::Player => ENEMY_START,
        Side::Enemy => PLAYER_START,
    };
    let detected = world.detected_enemy_ships(side);
    let contacts = world.contacts(side);
    let carrier_alive = world.alive_carrier(side).is_some();

    // 1. AWACS: launch on patrol ahead of the fleet; relaunch after recovery.
    if carrier_alive {
        let awacs = world
            .squadrons
            .iter()
            .find(|s| s.side == side && s.kind == SquadronKind::Awacs && s.is_alive())
            .map(|s| (s.id, s.state));
        if let Some((id, SquadronState::Hangar { ready_in })) = awacs {
            if ready_in <= 0.0 {
                let point = awacs_patrol_point(anchor, &detected, &contacts, opponent_home);
                let _ = world.issue(
                    side,
                    Command::SquadronOrder {
                        squadron: id,
                        order: AirOrder::Patrol { pos: point },
                    },
                );
            }
        }
    }

    // 2. Fleet: attack a confirmed target (carrier preferred); otherwise
    // advance on the last known contact or the opponent's starting area.
    let confirmed: Vec<(ShipId, (f32, f32))> = detected
        .iter()
        .filter(|(_, level, _)| *level == ContactLevel::Confirmed)
        .map(|(id, _, pos)| (*id, *pos))
        .collect();
    let fleet_target = pick_ship_target(world, anchor, &confirmed, true);
    if let Some(target) = fleet_target {
        if world.fleets[side.index()].order != (FleetOrder::Attack { target }) {
            let _ = world.issue(side, Command::FleetAttack { target });
        }
    } else {
        let dest = detected
            .first()
            .map(|(_, _, pos)| *pos)
            .or_else(|| contacts.iter().find(|c| c.ghost).map(|c| c.pos))
            .unwrap_or(opponent_home);
        if world.fleets[side.index()].order != (FleetOrder::Move { dest }) {
            let _ = world.issue(side, Command::FleetMove { dest });
        }
    }

    // 3. Strike squadrons: concentrated wave on detected ships (carrier
    // preferred when confirmed). Rearmed squadrons relaunch automatically.
    let strike_target = pick_strike_target(world, anchor, &detected);
    let strikes: Vec<(SquadronId, SquadronState, AirOrder)> = world
        .squadrons
        .iter()
        .filter(|s| s.side == side && s.kind == SquadronKind::Strike && s.is_alive())
        .map(|s| (s.id, s.state, s.order))
        .collect();
    for (id, state, order) in strikes {
        match state {
            SquadronState::Hangar { ready_in } if ready_in <= 0.0 => {
                if carrier_alive {
                    if let Some(target) = strike_target {
                        let _ = world.issue(
                            side,
                            Command::SquadronOrder {
                                squadron: id,
                                order: AirOrder::AttackShip { target },
                            },
                        );
                    }
                }
            }
            SquadronState::Airborne => {
                let Some(target) = strike_target else {
                    continue;
                };
                let keep = match order {
                    AirOrder::Return => true,
                    AirOrder::AttackShip { target: current } => {
                        current == target && world.is_detected(side, current)
                    }
                    _ => false,
                };
                if !keep && order != AirOrder::Return {
                    let _ = world.issue(
                        side,
                        Command::SquadronOrder {
                            squadron: id,
                            order: AirOrder::AttackShip { target },
                        },
                    );
                }
            }
            _ => {}
        }
    }
}

/// Patrol point for the AWACS: `AWACS_LEAD` units ahead of the fleet toward
/// the nearest known contact, or toward the opponent's home area.
fn awacs_patrol_point(
    anchor: (f32, f32),
    detected: &[(ShipId, ContactLevel, (f32, f32))],
    contacts: &[ContactView],
    opponent_home: (f32, f32),
) -> (f32, f32) {
    let goal = detected
        .first()
        .map(|(_, _, pos)| *pos)
        .or_else(|| contacts.first().map(|c| c.pos))
        .unwrap_or(opponent_home);
    let dx = goal.0 - anchor.0;
    let dy = goal.1 - anchor.1;
    let d = (dx * dx + dy * dy).sqrt();
    if d <= AWACS_LEAD {
        return goal;
    }
    (
        anchor.0 + dx / d * AWACS_LEAD,
        anchor.1 + dy / d * AWACS_LEAD,
    )
}

/// Picks a target from `candidates`: the enemy carrier when `prefer_carrier`
/// (confirmed contacts only), else the candidate nearest to `anchor`.
fn pick_ship_target(
    world: &World,
    anchor: (f32, f32),
    candidates: &[(ShipId, (f32, f32))],
    prefer_carrier: bool,
) -> Option<ShipId> {
    if prefer_carrier {
        for &(id, _) in candidates {
            if world
                .ship(id)
                .map_or(false, |s| s.is_alive() && s.kind == ShipKind::Carrier)
            {
                return Some(id);
            }
        }
    }
    let mut best: Option<(f32, ShipId)> = None;
    for &(id, _) in candidates {
        let Some(ship) = world.ship(id) else {
            continue;
        };
        if !ship.is_alive() {
            continue;
        }
        let dx = ship.pos.0 - anchor.0;
        let dy = ship.pos.1 - anchor.1;
        let d = dx * dx + dy * dy;
        if best.map_or(true, |b| (d, id.0) < (b.0, b.1.0)) {
            best = Some((d, id));
        }
    }
    best.map(|b| b.1)
}

/// Strike target: a confirmed carrier if known, else the nearest confirmed
/// ship, else the nearest live (possibly uncertain) contact.
fn pick_strike_target(
    world: &World,
    anchor: (f32, f32),
    detected: &[(ShipId, ContactLevel, (f32, f32))],
) -> Option<ShipId> {
    let confirmed: Vec<(ShipId, (f32, f32))> = detected
        .iter()
        .filter(|(_, level, _)| *level == ContactState::Confirmed)
        .map(|(id, _, pos)| (*id, *pos))
        .collect();
    if let Some(target) = pick_ship_target(world, anchor, &confirmed, true) {
        return Some(target);
    }
    let all: Vec<(ShipId, (f32, f32))> = detected
        .iter()
        .map(|(id, _, pos)| (*id, *pos))
        .collect();
    pick_ship_target(world, anchor, &all, false)
}
