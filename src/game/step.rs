//! Deterministic simulation step: ship movement, aircraft orders, recovery
//! queue, auto-fire, anti-aircraft fire, detection, fuel and timers.
//! Pure function of the world state — no UI or wall-clock reads.

use crate::game::entities::{
    AirOrder, ShipId, ShipKind, ShipOrder, Side, Squadron, SquadronId, SquadronKind,
    SquadronState,
};
use crate::game::world::{
    ATTACK_RANGE, AUTO_RETURN_FUEL, AWACS_SPEED, CARRIER_LOST_AIRCRAFT_SECS, FLEET_TURN_RATE,
    FUEL_BURN_PER_SEC, FleetOrder, MISSILE_DAMAGE, ORBIT_RADIUS, RECOVERY_SECS, REARM_SECS,
    RecoverySlot, SALVO_INTERVAL, SALVO_SIZE, STRIKE_MISSILES, STRIKE_SPEED, TARGET_DEGRADE_SECS,
    WAIT_ORBIT_RADIUS, World, LogTone, bearing, clamp_world, dist, move_toward, rotate_into,
    slot_offset, turn_toward, update_detection,
};

const ESCORT_TURN_RATE: f32 = 90.0;
const EPS: f32 = 1e-4;

/// What a queued shot hits.
#[derive(Debug, Clone, Copy)]
enum ShotTarget {
    Ship(ShipId),
    Plane(SquadronId),
}

/// One shot fired this step. All shots are computed before any damage is
/// applied, so both sides exchange fire simultaneously.
#[derive(Debug, Clone, Copy)]
struct ShotEvent {
    target: ShotTarget,
    amount: f32,
}

/// Advances the battle by `dt` seconds (call with small fixed steps, e.g.
/// 1/60 s). Deterministic: no randomness, fixed iteration order.
pub fn step(world: &mut World, dt: f32) {
    if dt <= 0.0 {
        return;
    }
    world.clock += dt;
    tick_timers(world, dt);
    update_carrier_lost(world, dt);
    let mut shots: Vec<ShotEvent> = Vec::new();
    update_squadrons(world, dt, &mut shots);
    update_ships(world, dt);
    update_detection(world, dt);
    ship_fire(world, &mut shots);
    ship_aa(world, &mut shots);
    apply_shots(world, shots);
}

fn tick_timers(world: &mut World, dt: f32) {
    for ship in &mut world.ships {
        if !ship.is_alive() {
            continue;
        }
        ship.cooldown = (ship.cooldown - dt).max(0.0);
        ship.aa_cooldown = (ship.aa_cooldown - dt).max(0.0);
    }
    for sq in &mut world.squadrons {
        if !sq.is_alive() {
            continue;
        }
        sq.cooldown = (sq.cooldown - dt).max(0.0);
    }
    for cd in &mut world.launch_cooldown {
        *cd = (*cd - dt).max(0.0);
    }
}

/// Once a carrier has been sunk for 20 s, its airborne squadrons are lost.
fn update_carrier_lost(world: &mut World, dt: f32) {
    for side in Side::ALL {
        let idx = side.index();
        let carrier_alive = world
            .ships
            .iter()
            .any(|s| s.side == side && s.kind == ShipKind::Carrier && s.is_alive());
        if carrier_alive {
            world.carrier_lost[idx] = None;
            continue;
        }
        let timer = match world.carrier_lost[idx] {
            Some(t) => t,
            None => {
                world.carrier_lost[idx] = Some(0.0);
                continue;
            }
        };
        let timer = timer + dt;
        world.carrier_lost[idx] = Some(timer);
        if timer >= CARRIER_LOST_AIRCRAFT_SECS {
            let doomed: Vec<SquadronId> = world
                .squadrons
                .iter()
                .filter(|s| s.side == side && s.is_alive() && s.is_airborne())
                .map(|s| s.id)
                .collect();
            for id in doomed {
                world.destroy_squadron(id, "porta-aviões afundado");
            }
        }
    }
}

// ----------------------------------------------------------------------
// Ship movement
// ----------------------------------------------------------------------

fn update_ships(world: &mut World, dt: f32) {
    let ship_count = world.ships.len();
    for side in Side::ALL {
        let side_idx = side.index();
        let order = world.fleets[side_idx].order;
        let carrier_idx = world
            .ships
            .iter()
            .position(|s| s.side == side && s.kind == ShipKind::Carrier && s.is_alive());
        for i in 0..ship_count {
            if world.ships[i].side != side || !world.ships[i].is_alive() {
                continue;
            }
            if Some(i) == carrier_idx {
                update_anchor_ship(world, i, side, order, dt);
                continue;
            }
            if let Some(individual) = world.ships[i].individual {
                if update_individual_ship(world, i, side, individual, dt) {
                    continue;
                }
            }
            let slot_idx = world.ships[..i]
                .iter()
                .filter(|s| s.side == side && s.kind != ShipKind::Carrier)
                .count();
            let Some(anchor) = world.fleet_anchor(side) else {
                continue;
            };
            let formation = world.fleets[side_idx].formation;
            let fleet_heading = world.fleets[side_idx].heading;
            let local = slot_offset(formation, slot_idx);
            let target = match order {
                FleetOrder::Hold => rotate_into(anchor, fleet_heading, local),
                FleetOrder::Move { dest } => {
                    if carrier_idx.is_some() {
                        rotate_into(anchor, fleet_heading, local)
                    } else {
                        rotate_into(dest, fleet_heading, local)
                    }
                }
                FleetOrder::Attack { target } => {
                    if carrier_idx.is_some() {
                        rotate_into(anchor, fleet_heading, local)
                    } else if let Some(tpos) = attack_target_pos(world, side, target) {
                        rotate_into(tpos, fleet_heading, local)
                    } else {
                        rotate_into(anchor, fleet_heading, local)
                    }
                }
            };
            let speed = world.ships[i].speed;
            move_ship_toward(world, i, target, speed * dt, ESCORT_TURN_RATE * dt);
        }
    }
}

/// Target position of a fleet/ship attack order: the enemy ship's live
/// position, its ghost memory, or `None` when the target is dead or unknown.
fn attack_target_pos(world: &World, side: Side, target: ShipId) -> Option<(f32, f32)> {
    let ship = world.ship(target)?;
    if !ship.is_alive() {
        return None;
    }
    world.known_enemy_pos(side, target)
}

/// Moves a ship toward `target` by at most `max_step` and turns its heading
/// toward the movement direction.
fn move_ship_toward(world: &mut World, i: usize, target: (f32, f32), max_step: f32, turn: f32) {
    let pos = world.ships[i].pos;
    if max_step <= 0.0 {
        return;
    }
    let (next, arrived) = move_toward(pos, target, max_step);
    if arrived || next != pos {
        let desired = bearing(pos, target);
        let heading = world.ships[i].heading;
        world.ships[i].heading = turn_toward(heading, desired, turn.max(5.0));
        world.ships[i].pos = clamp_world(next);
    }
}

/// Movement of the fleet anchor ship (the carrier while it is afloat).
fn update_anchor_ship(world: &mut World, i: usize, side: Side, order: FleetOrder, dt: f32) {
    let side_idx = side.index();
    let pos = world.ships[i].pos;
    let fleet_heading = world.fleets[side_idx].heading;

    if let Some(individual) = world.ships[i].individual {
        match individual {
            ShipOrder::Move { dest } => {
                let speed = world.ships[i].speed;
                let (next, arrived) = move_toward(pos, dest, speed * dt);
                if next != pos {
                    let desired = bearing(pos, dest);
                    let heading = turn_toward(
                        fleet_heading,
                        desired,
                        FLEET_TURN_RATE * dt,
                    );
                    world.fleets[side_idx].heading = heading;
                    world.ships[i].heading = heading;
                }
                world.ships[i].pos = clamp_world(next);
                if arrived {
                    world.ships[i].individual = None;
                }
            }
            ShipOrder::AttackShip { target } => {
                let Some(tpos) = attack_target_pos(world, side, target) else {
                    world.ships[i].individual = None;
                    return;
                };
                let stop = world.ships[i].fire_range * 0.85;
                let d = dist(pos, tpos);
                if d > stop {
                    let speed = world.ships[i].speed;
                    let step = (speed * dt).min(d - stop);
                    let (next, _) = move_toward(pos, tpos, step);
                    world.ships[i].pos = clamp_world(next);
                }
                if pos != tpos {
                    let desired = bearing(pos, tpos);
                    let heading = turn_toward(
                        fleet_heading,
                        desired,
                        FLEET_TURN_RATE * dt,
                    );
                    world.fleets[side_idx].heading = heading;
                    world.ships[i].heading = heading;
                }
            }
        }
        return;
    }

    let fleet_speed = world.fleet_speed(side);
    match order {
        FleetOrder::Hold => {}
        FleetOrder::Move { dest } => {
            if dist(pos, dest) > 0.2 {
                let (next, _) = move_toward(pos, dest, fleet_speed * dt);
                world.ships[i].pos = clamp_world(next);
                let desired = bearing(pos, dest);
                let heading = turn_toward(
                    fleet_heading,
                    desired,
                    FLEET_TURN_RATE * dt,
                );
                world.fleets[side_idx].heading = heading;
                world.ships[i].heading = heading;
            }
        }
        FleetOrder::Attack { target } => {
            let Some(tpos) = attack_target_pos(world, side, target) else {
                return;
            };
            let stop = world.ships[i].fire_range;
            let d = dist(pos, tpos);
            if d > stop {
                let step = (fleet_speed * dt).min(d - stop);
                let (next, _) = move_toward(pos, tpos, step);
                world.ships[i].pos = clamp_world(next);
                let desired = bearing(pos, tpos);
                let heading = turn_toward(
                    fleet_heading,
                    desired,
                    FLEET_TURN_RATE * dt,
                );
                world.fleets[side_idx].heading = heading;
                world.ships[i].heading = heading;
            }
        }
    }
}

/// Handles an escort's individual order. Returns `true` while the override is
/// still active; `false` when it was cleared and normal slot movement applies.
fn update_individual_ship(
    world: &mut World,
    i: usize,
    side: Side,
    order: ShipOrder,
    dt: f32,
) -> bool {
    let pos = world.ships[i].pos;
    match order {
        ShipOrder::Move { dest } => {
            let d = dist(pos, dest);
            if d <= 0.15 {
                world.ships[i].individual = None;
                return false;
            }
            let speed = world.ships[i].speed;
            let (next, arrived) = move_toward(pos, dest, speed * dt);
            let desired = bearing(pos, dest);
            let heading = world.ships[i].heading;
            world.ships[i].heading =
                turn_toward(heading, desired, ESCORT_TURN_RATE * dt);
            world.ships[i].pos = clamp_world(next);
            if arrived {
                world.ships[i].individual = None;
            }
            true
        }
        ShipOrder::AttackShip { target } => {
            let Some(tpos) = attack_target_pos(world, side, target) else {
                world.ships[i].individual = None;
                return false;
            };
            let stop = world.ships[i].fire_range * 0.85;
            let d = dist(pos, tpos);
            if d > stop {
                let speed = world.ships[i].speed;
                let step = (speed * dt).min(d - stop);
                let (next, _) = move_toward(pos, tpos, step);
                let desired = bearing(pos, tpos);
                let heading = world.ships[i].heading;
                world.ships[i].heading =
                    turn_toward(heading, desired, ESCORT_TURN_RATE * dt);
                world.ships[i].pos = clamp_world(next);
            }
            true
        }
    }
}

// ----------------------------------------------------------------------
// Squadrons
// ----------------------------------------------------------------------

fn update_squadrons(world: &mut World, dt: f32, shots: &mut Vec<ShotEvent>) {
    for idx in 0..world.squadrons.len() {
        update_squadron(world, idx, dt, shots);
    }
}

fn update_squadron(world: &mut World, idx: usize, dt: f32, shots: &mut Vec<ShotEvent>) {
    if !world.squadrons[idx].is_alive() {
        return;
    }
    let mut sq = world.squadrons[idx].clone();
    let side = sq.side;
    let side_idx = side.index();

    // Hangar countdown.
    if let SquadronState::Hangar { ready_in } = sq.state {
        let ready = (ready_in - dt).max(0.0);
        world.squadrons[idx].state = SquadronState::Hangar { ready_in: ready };
        return;
    }

    let speed = match sq.kind {
        SquadronKind::Strike => STRIKE_SPEED,
        SquadronKind::Awacs => AWACS_SPEED,
    };
    let carrier_pos = world.alive_carrier(side).map(|c| c.pos);

    // Forced return: strike squadron out of missiles, or any squadron low on fuel.
    if sq.order != AirOrder::Return {
        let out_of_missiles = sq.kind == SquadronKind::Strike && sq.missiles == 0;
        if out_of_missiles || sq.fuel <= AUTO_RETURN_FUEL {
            sq.order = AirOrder::Return;
            sq.target = None;
            sq.target_dead = false;
            sq.target_hidden = 0.0;
        }
    }

    // Fuel burn and ditching.
    sq.fuel = (sq.fuel - FUEL_BURN_PER_SEC * dt).max(0.0);
    if sq.fuel <= 0.0 {
        world.squadrons[idx] = sq;
        let id = world.squadrons[idx].id;
        world.destroy_squadron(id, "combustível esgotado");
        return;
    }

    let mut engage: Option<ShipId> = None;

    match sq.order {
        AirOrder::Return => {
            if let Some(cpos) = carrier_pos {
                if world.recovery[side_idx].squadron == Some(sq.id) {
                    // Active landing slot: stay on the carrier while the timer runs.
                    let (next, _) = move_toward(sq.pos, cpos, speed * dt);
                    if next != sq.pos {
                        sq.heading = bearing(sq.pos, cpos);
                    }
                    sq.pos = next;
                    let remaining = world.recovery[side_idx].timer - dt;
                    if remaining <= 0.0 {
                        world.recovery[side_idx] = RecoverySlot::default();
                        recover_squadron(&mut sq);
                        world.squadrons[idx] = sq;
                        if side == Side::Player {
                            let name = world.squadrons[idx].name;
                            world.push_log(
                                LogTone::Muted,
                                format!("Esquadrilha {name} rearmada a bordo."),
                            );
                        }
                        return;
                    }
                    world.recovery[side_idx].timer = remaining;
                } else {
                    let d = dist(sq.pos, cpos);
                    // Small capture margin avoids floating-point stalls when
                    // the aircraft asymptotically approaches the orbit radius.
                    if d > ORBIT_RADIUS + 0.02 {
                        let step = (speed * dt).min(d - ORBIT_RADIUS);
                        let (next, _) = move_toward(sq.pos, cpos, step);
                        if next != sq.pos {
                            sq.heading = bearing(sq.pos, cpos);
                        }
                        sq.pos = next;
                    } else if world.recovery[side_idx].squadron.is_none() {
                        world.recovery[side_idx] = RecoverySlot {
                            squadron: Some(sq.id),
                            timer: RECOVERY_SECS,
                        };
                    } else {
                        // Another squadron is landing: wait in orbit.
                        orbit_step(&mut sq, cpos, WAIT_ORBIT_RADIUS, speed, dt);
                    }
                }
            } else {
                // No carrier to land on: fly on until the carrier-lost timer
                // (or fuel) destroys the squadron.
                let rad = sq.heading.to_radians();
                sq.pos = clamp_world((
                    sq.pos.0 + rad.cos() * speed * dt,
                    sq.pos.1 + rad.sin() * speed * dt,
                ));
            }
        }
        AirOrder::Patrol { pos } => {
            let d = dist(sq.pos, pos);
            if d > ORBIT_RADIUS {
                let step = (speed * dt).min(d - ORBIT_RADIUS);
                fly_step(&mut sq, pos, step);
            } else {
                orbit_step(&mut sq, pos, ORBIT_RADIUS, speed, dt);
            }
            if sq.kind == SquadronKind::Strike {
                match nearest_live_target(world, side, sq.pos, ATTACK_RANGE) {
                    Some(tid) => {
                        sq.target = Some(tid);
                        engage = Some(tid);
                    }
                    None => sq.target = None,
                }
            }
        }
        AirOrder::AttackShip { target } => {
            let target_alive = world.ship(target).map_or(false, |s| s.is_alive());
            if !target_alive {
                // Target gone: degrade to its last known area.
                sq.target_dead = true;
                sq.order = AirOrder::AttackArea { pos: sq.target_pos };
            } else if let Some(tpos) = live_target_pos(world, side, target) {
                sq.target_pos = tpos;
                sq.target_hidden = 0.0;
                sq.target_dead = false;
                sq.target = Some(target);
                let stop = ATTACK_RANGE * 0.9;
                let d = dist(sq.pos, tpos);
                if d > stop {
                    let step = (speed * dt).min(d - stop);
                    fly_step(&mut sq, tpos, step);
                } else if sq.pos != tpos {
                    sq.heading = bearing(sq.pos, tpos);
                }
                if dist(sq.pos, tpos) <= ATTACK_RANGE {
                    engage = Some(target);
                }
            } else {
                // Target hidden from detection.
                sq.target_hidden += dt;
                if sq.target_hidden > TARGET_DEGRADE_SECS {
                    sq.order = AirOrder::AttackArea { pos: sq.target_pos };
                    sq.target_hidden = 0.0;
                } else {
                    let last_pos = sq.target_pos;
                    let d = dist(sq.pos, last_pos);
                    if d > 0.05 {
                        let step = (speed * dt).min(d);
                        fly_step(&mut sq, last_pos, step);
                    }
                    if let Some(tid) = nearest_live_target(world, side, sq.pos, ATTACK_RANGE) {
                        sq.target = Some(tid);
                        engage = Some(tid);
                    }
                }
            }
        }
        AirOrder::AttackArea { pos } => {
            if let Some(tid) = nearest_live_target(world, side, sq.pos, ATTACK_RANGE) {
                sq.target = Some(tid);
                let tpos = world.ship(tid).map_or(pos, |s| s.pos);
                let stop = ATTACK_RANGE * 0.9;
                let d = dist(sq.pos, tpos);
                if d > stop {
                    let step = (speed * dt).min(d - stop);
                    fly_step(&mut sq, tpos, step);
                } else if sq.pos != tpos {
                    sq.heading = bearing(sq.pos, tpos);
                }
                if dist(sq.pos, tpos) <= ATTACK_RANGE {
                    engage = Some(tid);
                }
            } else if sq.target_dead {
                // Degraded area attack with nothing left to shoot at.
                sq.order = AirOrder::Return;
                sq.target = None;
                sq.target_dead = false;
                sq.target_hidden = 0.0;
            } else {
                let d = dist(sq.pos, pos);
                if d > ORBIT_RADIUS {
                    let step = (speed * dt).min(d - ORBIT_RADIUS);
                    fly_step(&mut sq, pos, step);
                } else {
                    orbit_step(&mut sq, pos, ORBIT_RADIUS, speed, dt);
                }
            }
        }
    }

    // Missile salvo against the engaged target.
    if let Some(tid) = engage {
        if sq.kind == SquadronKind::Strike && sq.missiles > 0 && sq.cooldown <= EPS {
            if let Some(target_ship) = world.ship(tid).filter(|s| s.is_alive()) {
                let salvo = sq.missiles.min(SALVO_SIZE);
                sq.missiles -= salvo;
                sq.cooldown = SALVO_INTERVAL;
                let outgoing = world.fleets[side_idx].formation.outgoing();
                let incoming = world.fleets[target_ship.side.index()].formation.incoming();
                if side == Side::Player {
                    world.stats.missiles_fired += salvo;
                }
                shots.push(ShotEvent {
                    target: ShotTarget::Ship(tid),
                    amount: MISSILE_DAMAGE * salvo as f32 * outgoing * incoming,
                });
                sq.target = Some(tid);
            }
        }
    }

    sq.pos = clamp_world(sq.pos);
    world.squadrons[idx] = sq;
}

/// Restores a recovered squadron to full readiness in the hangar.
fn recover_squadron(sq: &mut Squadron) {
    sq.state = SquadronState::Hangar {
        ready_in: REARM_SECS,
    };
    sq.fuel = 100.0;
    sq.missiles = match sq.kind {
        SquadronKind::Strike => STRIKE_MISSILES,
        SquadronKind::Awacs => 0,
    };
    for plane in &mut sq.planes {
        if plane.is_alive() {
            plane.hp = plane.max_hp;
        }
    }
    sq.order = AirOrder::Return;
    sq.target = None;
    sq.target_dead = false;
    sq.target_hidden = 0.0;
    sq.cooldown = 0.0;
    sq.orbit_angle = 0.0;
}

/// Moves a squadron toward `dest` by `step` units, facing the destination.
fn fly_step(sq: &mut Squadron, dest: (f32, f32), step: f32) {
    if step <= 0.0 {
        return;
    }
    let (next, _) = move_toward(sq.pos, dest, step);
    if next != sq.pos {
        sq.heading = bearing(sq.pos, dest);
    }
    sq.pos = next;
}

/// Advances a circular orbit around `center`, tangent heading.
fn orbit_step(sq: &mut Squadron, center: (f32, f32), radius: f32, speed: f32, dt: f32) {
    let rel = (sq.pos.0 - center.0, sq.pos.1 - center.1);
    let angle = if rel.0.abs() + rel.1.abs() > 1e-4 {
        rel.1.atan2(rel.0)
    } else {
        sq.orbit_angle
    };
    let next = angle + speed / radius * dt;
    let (sin, cos) = next.sin_cos();
    sq.orbit_angle = next.rem_euclid(std::f32::consts::TAU);
    sq.pos = (center.0 + cos * radius, center.1 + sin * radius);
    sq.heading = (next.to_degrees() + 90.0).rem_euclid(360.0);
}

/// Live detected position of an enemy ship (only when currently detected).
fn live_target_pos(world: &World, side: Side, target: ShipId) -> Option<(f32, f32)> {
    if world.is_detected(side, target) {
        world.ship(target).filter(|s| s.is_alive()).map(|s| s.pos)
    } else {
        None
    }
}

/// Nearest live-detected enemy ship within `range` of `pos`.
fn nearest_live_target(world: &World, side: Side, pos: (f32, f32), range: f32) -> Option<ShipId> {
    let mut best: Option<(f32, ShipId)> = None;
    for (id, _level, _stored) in world.detected_enemy_ships(side) {
        let Some(ship) = world.ship(id) else {
            continue;
        };
        if !ship.is_alive() {
            continue;
        }
        let d = dist(pos, ship.pos);
        if d <= range && best.map_or(true, |b| (d, id.0) < (b.0, b.1.0)) {
            best = Some((d, id));
        }
    }
    best.map(|b| b.1)
}

// ----------------------------------------------------------------------
// Ship fire and anti-aircraft fire
// ----------------------------------------------------------------------

fn ship_fire(world: &mut World, shots: &mut Vec<ShotEvent>) {
    for side in Side::ALL {
        let detected = world.detected_enemy_ships(side);
        if detected.is_empty() {
            continue;
        }
        let side_idx = side.index();
        let fleet_order = world.fleets[side_idx].order;
        let outgoing = world.fleets[side_idx].formation.outgoing();
        for i in 0..world.ships.len() {
            let ship = &world.ships[i];
            if ship.side != side || !ship.is_alive() || ship.cooldown > EPS {
                continue;
            }
            let pos = ship.pos;
            let range = ship.fire_range;
            let fire_interval = ship.fire_interval;
            let damage = ship.damage;
            let individual_target = match ship.individual {
                Some(ShipOrder::AttackShip { target }) => Some(target),
                _ => None,
            };
            let priority = individual_target.or(match fleet_order {
                FleetOrder::Attack { target } => Some(target),
                _ => None,
            });
            // Candidate with the best (distance, id): priority target first.
            let mut best: Option<(f32, ShipId, Side)> = None;
            for &(tid, _level, _stored) in &detected {
                let Some(target) = world.ship(tid) else {
                    continue;
                };
                if !target.is_alive() {
                    continue;
                }
                let d = dist(pos, target.pos);
                if d > range {
                    continue;
                }
                let candidate = (d, tid, target.side);
                if best.map_or(true, |b| (d, tid.0) < (b.0, b.1.0)) {
                    best = Some(candidate);
                }
            }
            let Some((_, _nearest, _)) = best else {
                continue;
            };
            let chosen = match priority {
                Some(p) => {
                    let in_range = detected.iter().any(|&(tid, _, _)| {
                        tid == p
                            && world
                                .ship(tid)
                                .map_or(false, |t| t.is_alive() && dist(pos, t.pos) <= range)
                    });
                    if in_range {
                        Some(p)
                    } else {
                        best.map(|b| b.1)
                    }
                }
                None => best.map(|b| b.1),
            };
            let Some(tid) = chosen else {
                continue;
            };
            let Some(target_side) = world.ship(tid).map(|t| t.side) else {
                continue;
            };
            world.ships[i].cooldown = fire_interval;
            if side == Side::Player {
                world.stats.missiles_fired += 1;
            }
            let incoming = world.fleets[target_side.index()].formation.incoming();
            shots.push(ShotEvent {
                target: ShotTarget::Ship(tid),
                amount: damage * outgoing * incoming,
            });
        }
    }
}

fn ship_aa(world: &mut World, shots: &mut Vec<ShotEvent>) {
    for side in Side::ALL {
        let side_idx = side.index();
        let outgoing = world.fleets[side_idx].formation.outgoing();
        let airborne: Vec<(SquadronId, (f32, f32))> = world
            .squadrons
            .iter()
            .filter(|s| s.side != side && s.is_alive() && s.is_airborne())
            .map(|s| (s.id, s.pos))
            .collect();
        if airborne.is_empty() {
            continue;
        }
        for i in 0..world.ships.len() {
            let ship = &world.ships[i];
            if ship.side != side || !ship.is_alive() || ship.aa_cooldown > EPS {
                continue;
            }
            let pos = ship.pos;
            let range = ship.aa_range;
            let interval = ship.aa_interval;
            let damage = ship.aa_damage;
            let mut best: Option<(f32, SquadronId)> = None;
            for &(sid, spos) in &airborne {
                let d = dist(pos, spos);
                if d <= range && best.map_or(true, |b| (d, sid.0) < (b.0, b.1.0)) {
                    best = Some((d, sid));
                }
            }
            let Some((_, sid)) = best else {
                continue;
            };
            world.ships[i].aa_cooldown = interval;
            shots.push(ShotEvent {
                target: ShotTarget::Plane(sid),
                amount: damage * outgoing,
            });
        }
    }
}

fn apply_shots(world: &mut World, shots: Vec<ShotEvent>) {
    for shot in shots {
        match shot.target {
            ShotTarget::Ship(id) => {
                world.apply_damage(id, shot.amount);
            }
            ShotTarget::Plane(id) => {
                world.apply_plane_damage(id, shot.amount);
            }
        }
    }
}
