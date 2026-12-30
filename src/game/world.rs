//! Battle world state (headless): ships, air squadrons, fleets, orders,
//! detection/fog of war, clock, log and stats.
//!
//! The battle is symmetric: both sides have one carrier, four escorts, two
//! strike squadrons and one AWACS squadron, and both use the same command
//! API ([`World::issue`]) and the same deterministic simulation step
//! ([`step`]).

use crate::game::entities::{
    AirOrder, ContactLevel, ContactState, Explosion, Plane, Ship, ShipId, ShipKind, ShipOrder,
    Side, Squadron, SquadronId, SquadronKind, SquadronState,
};

/// Half-size of the square world: x, y in [-WORLD_HALF, WORLD_HALF].
pub const WORLD_HALF: f32 = 18.0;
/// Surface ships per side (1 carrier + 2 destroyers + 2 frigates).
pub const SHIP_TOTAL: u32 = 5;
/// Aircraft per side (2 strike squadrons of 4 + 1 AWACS).
pub const AIRCRAFT_TOTAL: u32 = 9;
/// Gameplay seconds before the battle ends on time (higher total ship HP wins).
pub const TIMEOUT_SECS: f32 = 300.0;
/// Mission wall-clock at the start of the battle (14:32:08).
pub const CLOCK_START_SECS: u32 = 14 * 3600 + 32 * 60 + 8;
/// Mission seconds that pass per real-time gameplay second at 1x speed.
pub const MISSION_TIME_SCALE: f32 = 60.0;

/// Seconds before the same carrier can launch another squadron.
pub const LAUNCH_COOLDOWN_SECS: f32 = 4.0;
/// Seconds a squadron takes to land and shut down.
pub const RECOVERY_SECS: f32 = 5.0;
/// Seconds a recovered squadron spends in the hangar before being ready.
pub const REARM_SECS: f32 = 5.0;
/// Airborne squadrons are lost this long after their carrier sinks.
pub const CARRIER_LOST_AIRCRAFT_SECS: f32 = 20.0;
/// Seconds an enemy ghost contact stays in the contact picture.
pub const GHOST_SECS: f32 = 30.0;
/// Fuel percentage burned per second while airborne.
pub const FUEL_BURN_PER_SEC: f32 = 0.5;
/// A squadron automatically returns when its fuel drops to this percentage.
pub const AUTO_RETURN_FUEL: f32 = 25.0;
/// Missiles carried by a strike squadron when launched.
pub const STRIKE_MISSILES: u32 = 8;
/// Missiles fired per salvo.
pub const SALVO_SIZE: u32 = 2;
/// Seconds between missile salvos.
pub const SALVO_INTERVAL: f32 = 2.4;
/// Damage of one air-to-ground missile (before formation modifiers).
pub const MISSILE_DAMAGE: f32 = 8.0;
/// Air-to-air / air-to-ground attack range of aircraft.
pub const ATTACK_RANGE: f32 = 1.5;
/// Orbit radius used when loitering at a patrol or attack point.
pub const ORBIT_RADIUS: f32 = 0.6;
/// A ship target hidden for longer than this degrades an attack to its area.
pub const TARGET_DEGRADE_SECS: f32 = 5.0;
/// Aircraft speeds (world units per second).
pub const STRIKE_SPEED: f32 = 1.4;
pub const AWACS_SPEED: f32 = 1.2;
/// Radar ranges (world units): ships, airborne AWACS, strike aircraft.
pub const SHIP_RADAR_RANGE: f32 = 5.0;
pub const AWACS_RADAR_RANGE: f32 = 9.0;
pub const STRIKE_RADAR_RANGE: f32 = 1.5;
/// Detection thresholds as a fraction of the radar range.
const CONFIRM_FRACTION: f32 = 0.65;
const DETECT_FRACTION: f32 = 1.0;
const CONFIRMED_KEEP_FRACTION: f32 = 1.15;
const UNCERTAIN_KEEP_FRACTION: f32 = 1.10;
/// Fleet anchor turn rate (degrees per second).
pub(crate) const FLEET_TURN_RATE: f32 = 15.0;
/// Radius at which returning squadrons wait for the landing slot.
pub(crate) const WAIT_ORBIT_RADIUS: f32 = 0.9;

/// Base positions of the two fleet centres at the start of the battle.
pub const PLAYER_START: (f32, f32) = (-6.5, 0.0);
pub const ENEMY_START: (f32, f32) = (6.5, 0.0);

/// Escort slots in the fleet-local frame (+x forward): ring and column.
const RING_SLOTS: [(f32, f32); 4] = [(1.9, 1.9), (1.9, -1.9), (-1.9, 1.9), (-1.9, -1.9)];
const COLUMN_SLOTS: [(f32, f32); 4] = [(-2.8, -1.4), (-2.8, 1.4), (-5.8, -1.4), (-5.8, 1.4)];

/// Fleet formation. Modifiers apply symmetrically to both sides.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Formation {
    /// Defensive ring: less damage taken, slightly less damage dealt.
    Ring,
    /// Offensive column: more damage dealt, much more damage taken.
    Column,
}

impl Formation {
    /// Multiplier applied to damage dealt by the fleet.
    pub fn outgoing(self) -> f32 {
        match self {
            Formation::Ring => 0.90,
            Formation::Column => 1.20,
        }
    }

    /// Multiplier applied to damage received by the fleet.
    pub fn incoming(self) -> f32 {
        match self {
            Formation::Ring => 0.80,
            Formation::Column => 1.35,
        }
    }
}

/// Tone of a combat log line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogTone {
    Muted,
    Yellow,
    Orange,
    Pale,
}

/// One line in the combat log.
#[derive(Debug, Clone)]
pub struct LogEntry {
    pub time: String,
    pub text: String,
    pub tone: LogTone,
}

/// Mission statistics. `ships_lost`, `aircraft_lost` and `missiles_fired`
/// are the player's; the `enemy_*` fields mirror them for the opponent.
#[derive(Debug, Clone, Default)]
pub struct Stats {
    pub ships_lost: u32,
    pub aircraft_lost: u32,
    pub missiles_fired: u32,
    pub enemy_ships_lost: u32,
    pub enemy_aircraft_lost: u32,
}

/// Fleet-level order. Individual ship orders ([`ShipOrder`]) override it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FleetOrder {
    Hold,
    Move { dest: (f32, f32) },
    Attack { target: ShipId },
}

/// Per-side fleet state: formation, order and anchor heading.
#[derive(Debug, Clone)]
pub struct Fleet {
    pub formation: Formation,
    pub order: FleetOrder,
    /// Heading of the fleet anchor in degrees (escort slots rotate with it).
    pub heading: f32,
}

/// Command accepted by [`World::issue`]. Used by both the UI and the AI.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Command {
    FleetMove { dest: (f32, f32) },
    FleetAttack { target: ShipId },
    #[allow(dead_code)]
    ShipMove { ship: ShipId, dest: (f32, f32) },
    #[allow(dead_code)]
    ShipAttack { ship: ShipId, target: ShipId },
    SetFormation { formation: Formation },
    SquadronOrder { squadron: SquadronId, order: AirOrder },
}

/// Reason a command was rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reject {
    /// No ship has that id.
    UnknownShip,
    /// No squadron has that id.
    UnknownSquadron,
    /// The unit belongs to the other side.
    NotOwned,
    /// The target is missing, dead, unfriendly or not detected.
    InvalidTarget,
    /// The order is not valid for that kind of unit (e.g. AWACS attack).
    WrongUnitKind,
    /// The unit cannot act (dead, no carrier, ...).
    CannotOrder,
    /// The unit is not ready yet (hangar, launch cooldown).
    NotReady,
}

/// Contact picture entry returned to the UI for one observer side.
#[derive(Debug, Clone, Copy)]
pub struct ContactView {
    /// `Some` while the contact is currently visible (live), `None` for ghosts.
    #[allow(dead_code)]
    pub ship_id: Option<ShipId>,
    /// Ship name; only revealed when the contact is [`ContactState::Confirmed`].
    pub name: Option<&'static str>,
    /// Ship kind; only revealed when the contact is [`ContactState::Confirmed`].
    pub kind: Option<ShipKind>,
    /// Last known position in world units.
    pub pos: (f32, f32),
    /// Knowledge level (ghosts are always `Uncertain`).
    pub state: ContactState,
    /// Seconds since the contact was lost (0 for live contacts).
    pub age: f32,
    /// `true` for a ghost (memory of a lost contact).
    pub ghost: bool,
}

/// Live contact tracked for one observer side.
#[derive(Debug, Clone, Copy)]
pub(crate) struct LiveContact {
    pub(crate) ship: ShipId,
    pub(crate) level: ContactState,
    pub(crate) last_pos: (f32, f32),
}

/// Memory of a contact that dropped out of radar range.
#[derive(Debug, Clone, Copy)]
pub(crate) struct GhostContact {
    pub(crate) ship: ShipId,
    pub(crate) pos: (f32, f32),
    pub(crate) age: f32,
}

/// Contact memory of one observer side (sorted by ship id).
#[derive(Debug, Clone, Default)]
pub(crate) struct ObserverMemory {
    pub(crate) contacts: Vec<LiveContact>,
    pub(crate) ghosts: Vec<GhostContact>,
}

/// Landing queue of one carrier: only one squadron recovers at a time.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct RecoverySlot {
    pub(crate) squadron: Option<SquadronId>,
    pub(crate) timer: f32,
}

/// Battle world state.
pub struct World {
    pub ships: Vec<Ship>,
    pub squadrons: Vec<Squadron>,
    /// Fleet state indexed by [`Side::index`].
    pub fleets: [Fleet; 2],
    pub clock: f32,
    pub stats: Stats,
    pub log: Vec<LogEntry>,
    pub explosions: Vec<Explosion>,
    pub(crate) memory: [ObserverMemory; 2],
    /// Seconds until each side's carrier can launch another squadron.
    pub(crate) launch_cooldown: [f32; 2],
    pub(crate) recovery: [RecoverySlot; 2],
    /// Seconds since each side's carrier sank (`None` while afloat).
    pub(crate) carrier_lost: [Option<f32>; 2],
    pub(crate) next_ship_id: u64,
    pub(crate) next_squadron_id: u64,
}

impl World {
    /// Empty world (no ships, no squadrons).
    pub fn new() -> Self {
        Self {
            ships: Vec::new(),
            squadrons: Vec::new(),
            fleets: [
                Fleet {
                    formation: Formation::Ring,
                    order: FleetOrder::Hold,
                    heading: 0.0,
                },
                Fleet {
                    formation: Formation::Ring,
                    order: FleetOrder::Hold,
                    heading: 180.0,
                },
            ],
            clock: 0.0,
            stats: Stats::default(),
            log: Vec::new(),
            explosions: Vec::new(),
            memory: [ObserverMemory::default(), ObserverMemory::default()],
            launch_cooldown: [0.0; 2],
            recovery: [RecoverySlot::default(); 2],
            carrier_lost: [None; 2],
            next_ship_id: 1,
            next_squadron_id: 1,
        }
    }

    /// Builds the symmetric two-carrier-group scenario.
    ///
    /// Each side: 1 carrier, 2 destroyers, 2 frigates in a ring around the
    /// carrier, 2 strike squadrons (4 planes each) and 1 AWACS squadron in
    /// the hangar. Fleet centres are 13 units apart and no contact exists
    /// at the start.
    pub fn default_scenario() -> Self {
        let mut world = Self::new();
        world.build_side(
            Side::Player,
            PLAYER_START,
            0.0,
            [
                "PA Atlântico",
                "ND Lisboa",
                "ND Porto",
                "NF Bartolomeu Dias",
                "NF Corte-Real",
            ],
            ["Falcão 1", "Falcão 2", "Sentinela"],
        );
        world.build_side(
            Side::Enemy,
            ENEMY_START,
            180.0,
            [
                "PA Tempestade",
                "ND Ciclone",
                "ND Maremoto",
                "NF Lâmina",
                "NF Cerco",
            ],
            ["Águia 1", "Águia 2", "Vigia"],
        );
        world
    }

    fn build_side(
        &mut self,
        side: Side,
        anchor: (f32, f32),
        heading: f32,
        ship_names: [&'static str; 5],
        squadron_names: [&'static str; 3],
    ) {
        let side_idx = side.index();
        self.fleets[side_idx].heading = heading;
        let formation = self.fleets[side_idx].formation;
        let carrier = self.add_ship(side, ShipKind::Carrier, ship_names[0], anchor, heading);
        let escorts = [
            (ShipKind::Destroyer, ship_names[1]),
            (ShipKind::Destroyer, ship_names[2]),
            (ShipKind::Frigate, ship_names[3]),
            (ShipKind::Frigate, ship_names[4]),
        ];
        for (i, (kind, name)) in escorts.into_iter().enumerate() {
            let (lx, ly) = slot_offset(formation, i);
            let pos = clamp_world(rotate_into(anchor, heading, (lx, ly)));
            self.add_ship(side, kind, name, pos, heading);
        }
        let carrier_pos = self.ship(carrier).map_or(anchor, |s| s.pos);
        // Two strike squadrons then one AWACS squadron, all in the hangar.
        for (i, name) in squadron_names.into_iter().enumerate() {
            let kind = if i < 2 {
                SquadronKind::Strike
            } else {
                SquadronKind::Awacs
            };
            self.add_squadron(side, kind, name, carrier_pos);
        }
    }

    fn add_ship(
        &mut self,
        side: Side,
        kind: ShipKind,
        name: &'static str,
        pos: (f32, f32),
        heading: f32,
    ) -> ShipId {
        let id = ShipId(self.next_ship_id);
        self.next_ship_id += 1;
        let stats = ShipStats::for_kind(kind);
        self.ships.push(Ship {
            id,
            side,
            kind,
            name,
            pos,
            heading,
            hp: stats.hp,
            max_hp: stats.hp,
            speed: stats.speed,
            fire_range: stats.fire_range,
            fire_interval: stats.fire_interval,
            damage: stats.damage,
            cooldown: 0.0,
            aa_range: stats.aa_range,
            aa_interval: stats.aa_interval,
            aa_damage: stats.aa_damage,
            aa_cooldown: 0.0,
            radar_range: SHIP_RADAR_RANGE,
            damage_flash: 0.0,
            trail: [(0.0, 0.0); 4],
            trail_len: 0,
            individual: None,
        });
        id
    }

    fn add_squadron(
        &mut self,
        side: Side,
        kind: SquadronKind,
        name: &'static str,
        pos: (f32, f32),
    ) -> SquadronId {
        let id = SquadronId(self.next_squadron_id);
        self.next_squadron_id += 1;
        let (plane_count, plane_hp, missiles) = match kind {
            SquadronKind::Strike => (4usize, 16.0f32, STRIKE_MISSILES),
            SquadronKind::Awacs => (1usize, 24.0f32, 0),
        };
        let planes = vec![
            Plane {
                hp: plane_hp,
                max_hp: plane_hp,
            };
            plane_count
        ];
        self.squadrons.push(Squadron {
            id,
            side,
            name,
            kind,
            planes,
            state: SquadronState::Hangar { ready_in: 0.0 },
            pos,
            heading: match side {
                Side::Player => 0.0,
                Side::Enemy => 180.0,
            },
            fuel: 100.0,
            missiles,
            cooldown: 0.0,
            order: AirOrder::Return,
            target: None,
            target_pos: pos,
            target_hidden: 0.0,
            target_dead: false,
            orbit_angle: 0.0,
            trail: [(0.0, 0.0); 4],
            trail_len: 0,
        });
        id
    }

    // ------------------------------------------------------------------
    // Clock and log
    // ------------------------------------------------------------------

    /// Mission time in seconds since the start of the battle.
    pub fn mission_secs(&self) -> u32 {
        (self.clock.max(0.0) * MISSION_TIME_SCALE) as u32
    }

    /// Mission clock as `(hours, minutes, seconds)`.
    pub fn clock_hms(&self) -> (u32, u32, u32) {
        split_hms(CLOCK_START_SECS + self.mission_secs())
    }

    /// Elapsed mission time formatted as `HH:MM:SS`.
    pub fn elapsed_hms(&self) -> String {
        let total = self.mission_secs();
        format!(
            "{:02}:{:02}:{:02}",
            total / 3600,
            (total % 3600) / 60,
            total % 60
        )
    }

    /// Clock formatted as `HH:MM:SS` for the top bar.
    pub fn clock_text(&self) -> String {
        let (h, m, s) = self.clock_hms();
        format!("{h:02}:{m:02}:{s:02}")
    }

    /// `HH:MM` timestamp for log entries, relative to the current clock.
    pub fn log_time(&self) -> String {
        let (h, m, _) = self.clock_hms();
        format!("{h:02}:{m:02}")
    }

    /// Appends a line to the combat log (keeps the last 16 entries).
    pub fn push_log(&mut self, tone: LogTone, text: impl Into<String>) {
        let time = self.log_time();
        self.log.push(LogEntry {
            time,
            text: text.into(),
            tone,
        });
        if self.log.len() > 16 {
            let overflow = self.log.len() - 16;
            self.log.drain(0..overflow);
        }
    }

    // ------------------------------------------------------------------
    // Accessors
    // ------------------------------------------------------------------

    pub fn ship(&self, id: ShipId) -> Option<&Ship> {
        self.ships.iter().find(|s| s.id == id)
    }

    pub fn ship_mut(&mut self, id: ShipId) -> Option<&mut Ship> {
        self.ships.iter_mut().find(|s| s.id == id)
    }

    pub fn squadron(&self, id: SquadronId) -> Option<&Squadron> {
        self.squadrons.iter().find(|s| s.id == id)
    }

    /// Carrier of `side`, alive or sunk.
    pub fn carrier(&self, side: Side) -> Option<&Ship> {
        self.ships
            .iter()
            .find(|s| s.side == side && s.kind == ShipKind::Carrier)
    }

    /// Carrier of `side` if it is still afloat.
    pub fn alive_carrier(&self, side: Side) -> Option<&Ship> {
        self.carrier(side).filter(|s| s.is_alive())
    }

    pub fn player_carrier(&self) -> Option<&Ship> {
        self.carrier(Side::Player)
    }

    pub fn enemy_carrier(&self) -> Option<&Ship> {
        self.carrier(Side::Enemy)
    }

    #[allow(dead_code)]
    pub fn player_carrier_destroyed(&self) -> bool {
        self.alive_carrier(Side::Player).is_none()
    }

    #[allow(dead_code)]
    pub fn enemy_carrier_destroyed(&self) -> bool {
        self.alive_carrier(Side::Enemy).is_none()
    }

    /// Number of surface ships of `side` still afloat.
    pub fn alive_ship_count(&self, side: Side) -> usize {
        self.ships
            .iter()
            .filter(|s| s.side == side && s.is_alive())
            .count()
    }

    /// Formation currently selected by `side`.
    pub fn formation(&self, side: Side) -> Formation {
        self.fleets[side.index()].formation
    }

    /// Current fleet order of `side`.
    #[allow(dead_code)]
    pub fn fleet_order(&self, side: Side) -> FleetOrder {
        self.fleets[side.index()].order
    }

    /// Fleet anchor: the carrier while afloat, else the centroid of the
    /// remaining ships.
    pub fn fleet_anchor(&self, side: Side) -> Option<(f32, f32)> {
        if let Some(carrier) = self.alive_carrier(side) {
            return Some(carrier.pos);
        }
        let mut sx = 0.0;
        let mut sy = 0.0;
        let mut n = 0usize;
        for ship in &self.ships {
            if ship.side == side && ship.is_alive() {
                sx += ship.pos.0;
                sy += ship.pos.1;
                n += 1;
            }
        }
        if n == 0 {
            None
        } else {
            Some((sx / n as f32, sy / n as f32))
        }
    }

    /// World position where `ship` sits when in its fleet formation slot.
    #[allow(dead_code)]
    pub fn formation_slot(&self, side: Side, ship: ShipId) -> Option<(f32, f32)> {
        let target = self.ship(ship)?;
        if target.side != side || target.kind == ShipKind::Carrier {
            return None;
        }
        let mut escort_idx = 0usize;
        for s in &self.ships {
            if s.side != side || s.kind == ShipKind::Carrier {
                continue;
            }
            if s.id == ship {
                break;
            }
            escort_idx += 1;
        }
        let anchor = self.fleet_anchor(side)?;
        let fleet = &self.fleets[side.index()];
        let (lx, ly) = slot_offset(fleet.formation, escort_idx);
        Some(clamp_world(rotate_into(anchor, fleet.heading, (lx, ly))))
    }

    /// Fleet speed: the slowest ship still afloat (0 if none).
    pub(crate) fn fleet_speed(&self, side: Side) -> f32 {
        let mut speed = f32::INFINITY;
        for ship in &self.ships {
            if ship.side == side && ship.is_alive() {
                speed = speed.min(ship.speed);
            }
        }
        if speed.is_finite() { speed } else { 0.0 }
    }
}

// ----------------------------------------------------------------------
// Orders API
// ----------------------------------------------------------------------

impl World {
    /// Issues a command on behalf of `side`. All input is validated; invalid
    /// commands leave the world untouched and return a [`Reject`].
    pub fn issue(&mut self, side: Side, cmd: Command) -> Result<(), Reject> {
        match cmd {
            Command::SetFormation { formation } => {
                self.fleets[side.index()].formation = formation;
                Ok(())
            }
            Command::FleetMove { dest } => {
                if self.fleet_anchor(side).is_none() {
                    return Err(Reject::CannotOrder);
                }
                let dest = clamp_world(dest);
                self.clear_individual_orders(side);
                self.fleets[side.index()].order = FleetOrder::Move { dest };
                Ok(())
            }
            Command::FleetAttack { target } => {
                let Some(ship) = self.ship(target) else {
                    return Err(Reject::UnknownShip);
                };
                if ship.side == side || !ship.is_alive() || !self.is_detected(side, target) {
                    return Err(Reject::InvalidTarget);
                }
                if self.fleet_anchor(side).is_none() {
                    return Err(Reject::CannotOrder);
                }
                self.clear_individual_orders(side);
                self.fleets[side.index()].order = FleetOrder::Attack { target };
                Ok(())
            }
            Command::ShipMove { ship, dest } => {
                let Some(s) = self.ship(ship) else {
                    return Err(Reject::UnknownShip);
                };
                if s.side != side {
                    return Err(Reject::NotOwned);
                }
                if !s.is_alive() {
                    return Err(Reject::CannotOrder);
                }
                let dest = clamp_world(dest);
                if let Some(s) = self.ship_mut(ship) {
                    s.individual = Some(ShipOrder::Move { dest });
                }
                Ok(())
            }
            Command::ShipAttack { ship, target } => {
                let Some(s) = self.ship(ship) else {
                    return Err(Reject::UnknownShip);
                };
                if s.side != side {
                    return Err(Reject::NotOwned);
                }
                if !s.is_alive() {
                    return Err(Reject::CannotOrder);
                }
                self.validate_attack_target(side, target)?;
                if let Some(s) = self.ship_mut(ship) {
                    s.individual = Some(ShipOrder::AttackShip { target });
                }
                Ok(())
            }
            Command::SquadronOrder { squadron, order } => {
                self.issue_squadron_order(side, squadron, order)
            }
        }
    }

    fn clear_individual_orders(&mut self, side: Side) {
        for ship in &mut self.ships {
            if ship.side == side {
                ship.individual = None;
            }
        }
    }

    /// Target must be an alive enemy ship currently detected by `side`.
    fn validate_attack_target(&self, side: Side, target: ShipId) -> Result<(), Reject> {
        let Some(ship) = self.ship(target) else {
            return Err(Reject::UnknownShip);
        };
        if ship.side == side || !ship.is_alive() || !self.is_detected(side, target) {
            return Err(Reject::InvalidTarget);
        }
        Ok(())
    }

    fn issue_squadron_order(
        &mut self,
        side: Side,
        squadron: SquadronId,
        order: AirOrder,
    ) -> Result<(), Reject> {
        let Some(sq) = self.squadron(squadron) else {
            return Err(Reject::UnknownSquadron);
        };
        let sq_side = sq.side;
        let sq_kind = sq.kind;
        let sq_alive = sq.is_alive();
        let sq_state = sq.state;
        let sq_name = sq.name;
        let sq_target_pos = sq.target_pos;
        if sq_side != side {
            return Err(Reject::NotOwned);
        }
        if !sq_alive {
            return Err(Reject::CannotOrder);
        }
        if sq_kind == SquadronKind::Awacs
            && matches!(order, AirOrder::AttackShip { .. } | AirOrder::AttackArea { .. })
        {
            return Err(Reject::WrongUnitKind);
        }
        match sq_state {
            SquadronState::Hangar { ready_in } => match order {
                // Nothing to return to when already in the hangar.
                AirOrder::Return => Ok(()),
                _ => {
                    if ready_in > 0.0 || self.launch_cooldown[side.index()] > 0.0 {
                        return Err(Reject::NotReady);
                    }
                    let Some(carrier_pos) = self.alive_carrier(side).map(|c| c.pos) else {
                        return Err(Reject::CannotOrder);
                    };
                    let order = normalize_order(order);
                    let (target, target_pos) = match order {
                        AirOrder::AttackShip { target } => {
                            self.validate_attack_target(side, target)?;
                            let pos = self.known_enemy_pos(side, target).unwrap_or(carrier_pos);
                            (Some(target), pos)
                        }
                        _ => (None, carrier_pos),
                    };
                    if let Some(s) = self.squadrons.iter_mut().find(|s| s.id == squadron) {
                        s.state = SquadronState::Airborne;
                        s.pos = carrier_pos;
                        s.heading = self.fleets[side.index()].heading;
                        s.fuel = 100.0;
                        s.missiles = match s.kind {
                            SquadronKind::Strike => STRIKE_MISSILES,
                            SquadronKind::Awacs => 0,
                        };
                        s.cooldown = 0.0;
                        s.order = order;
                        s.target = target;
                        s.target_pos = target_pos;
                        s.target_hidden = 0.0;
                        s.target_dead = false;
                        s.orbit_angle = 0.0;
                    }
                    self.launch_cooldown[side.index()] = LAUNCH_COOLDOWN_SECS;
                    if side == Side::Player {
                        self.push_log(
                            LogTone::Muted,
                            format!("Esquadrilha {sq_name} descolou."),
                        );
                    }
                    Ok(())
                }
            },
            SquadronState::Airborne => {
                let order = normalize_order(order);
                let (target, target_pos) = match order {
                    AirOrder::AttackShip { target } => {
                        self.validate_attack_target(side, target)?;
                        let pos = self.known_enemy_pos(side, target).unwrap_or(sq_target_pos);
                        (Some(target), pos)
                    }
                    AirOrder::Patrol { .. } | AirOrder::AttackArea { .. } | AirOrder::Return => {
                        (None, sq_target_pos)
                    }
                };
                if let Some(s) = self.squadrons.iter_mut().find(|s| s.id == squadron) {
                    s.order = order;
                    s.target = target;
                    if target.is_some() {
                        s.target_pos = target_pos;
                        s.target_hidden = 0.0;
                        s.target_dead = false;
                    } else {
                        s.target_dead = false;
                        s.target_hidden = 0.0;
                    }
                }
                Ok(())
            }
        }
    }
}

/// Clamps world positions and points to the playable square.
fn normalize_order(order: AirOrder) -> AirOrder {
    match order {
        AirOrder::Patrol { pos } => AirOrder::Patrol {
            pos: clamp_world(pos),
        },
        AirOrder::AttackArea { pos } => AirOrder::AttackArea {
            pos: clamp_world(pos),
        },
        other => other,
    }
}

// ----------------------------------------------------------------------
// Damage and losses
// ----------------------------------------------------------------------

impl World {
    /// Applies raw damage to a ship. Returns `true` if it was sunk by this hit
    /// (bookkeeping, explosion and log are handled here).
    pub fn apply_damage(&mut self, ship: ShipId, amount: f32) -> bool {
        if amount <= 0.0 {
            return false;
        }
        let Some(idx) = self.ships.iter().position(|s| s.id == ship) else {
            return false;
        };
        if self.ships[idx].hp <= 0.0 {
            return false;
        }
        self.ships[idx].hp -= amount;
        self.ships[idx].damage_flash = 0.45;
        if self.ships[idx].hp <= 0.0 {
            self.ships[idx].hp = 0.0;
            self.on_ship_sunk(idx);
            true
        } else {
            false
        }
    }

    fn on_ship_sunk(&mut self, idx: usize) {
        let side = self.ships[idx].side;
        let kind = self.ships[idx].kind;
        let name = self.ships[idx].name;
        let pos = self.ships[idx].pos;
        let ship_id = self.ships[idx].id;
        self.explosions.push(Explosion::new(pos));
        let adjective = if kind == ShipKind::Frigate {
            "afundada"
        } else {
            "afundado"
        };
        if side == Side::Player {
            self.stats.ships_lost += 1;
            self.push_log(LogTone::Orange, format!("{name} {adjective}."));
        } else {
            self.stats.enemy_ships_lost += 1;
            self.push_log(LogTone::Pale, format!("{name} {adjective}."));
        }
        // A sunk ship is removed from every contact picture.
        for mem in &mut self.memory {
            mem.contacts.retain(|c| c.ship != ship_id);
            mem.ghosts.retain(|g| g.ship != ship_id);
        }
        // Individual attack orders on the sunk ship are cancelled.
        for ship in &mut self.ships {
            if let Some(ShipOrder::AttackShip { target }) = ship.individual {
                if target == ship_id {
                    ship.individual = None;
                }
            }
        }
        // Fleet attack orders on the sunk ship fall back to Hold.
        for fleet in &mut self.fleets {
            if let FleetOrder::Attack { target } = fleet.order {
                if target == ship_id {
                    fleet.order = FleetOrder::Hold;
                }
            }
        }
        if kind == ShipKind::Carrier {
            self.carrier_lost[side.index()] = Some(0.0);
        }
    }

    /// Damages the first plane still flying in `squadron`. Returns `true` if a
    /// plane was destroyed by this hit (stats, logs and squadron loss handled).
    pub fn apply_plane_damage(&mut self, squadron: SquadronId, amount: f32) -> bool {
        if amount <= 0.0 {
            return false;
        }
        let Some(idx) = self.squadrons.iter().position(|s| s.id == squadron) else {
            return false;
        };
        if !self.squadrons[idx].is_alive() {
            return false;
        }
        let side = self.squadrons[idx].side;
        let name = self.squadrons[idx].name;
        let Some(plane_idx) = self.squadrons[idx]
            .planes
            .iter()
            .position(|p| p.is_alive())
        else {
            return false;
        };
        let plane = &mut self.squadrons[idx].planes[plane_idx];
        plane.hp -= amount;
        if plane.hp > 0.0 {
            return false;
        }
        plane.hp = 0.0;
        if side == Side::Player {
            self.stats.aircraft_lost += 1;
        } else {
            self.stats.enemy_aircraft_lost += 1;
        }
        let tone = if side == Side::Player {
            LogTone::Orange
        } else {
            LogTone::Pale
        };
        self.push_log(tone, format!("{}-{} abatido.", name, plane_idx + 1));
        if !self.squadrons[idx].is_alive() {
            for slot in &mut self.recovery {
                if slot.squadron == Some(squadron) {
                    *slot = RecoverySlot::default();
                }
            }
            self.push_log(tone, format!("Esquadrilha {name} perdida."));
        }
        true
    }

    /// Destroys every plane still alive in `squadron` (fuel out, carrier lost).
    pub fn destroy_squadron(&mut self, squadron: SquadronId, cause: &str) {
        let Some(idx) = self.squadrons.iter().position(|s| s.id == squadron) else {
            return;
        };
        if !self.squadrons[idx].is_alive() {
            return;
        }
        let side = self.squadrons[idx].side;
        let name = self.squadrons[idx].name;
        let remaining = self.squadrons[idx].alive_planes() as u32;
        for plane in &mut self.squadrons[idx].planes {
            plane.hp = 0.0;
        }
        for slot in &mut self.recovery {
            if slot.squadron == Some(squadron) {
                *slot = RecoverySlot::default();
            }
        }
        if side == Side::Player {
            self.stats.aircraft_lost += remaining;
        } else {
            self.stats.enemy_aircraft_lost += remaining;
        }
        let tone = if side == Side::Player {
            LogTone::Orange
        } else {
            LogTone::Pale
        };
        self.push_log(
            tone,
            format!("Esquadrilha {name} perdida ({cause})."),
        );
    }
}

// ----------------------------------------------------------------------
// Detection / contacts
// ----------------------------------------------------------------------

impl World {
    /// Contact picture of `observer`: live contacts first (in ship id order),
    /// then ghost contacts (memory of lost contacts, older than 30 s pruned).
    /// Seconds until the side's carrier may launch its next squadron.
    pub fn launch_cooldown(&self, side: Side) -> f32 {
        self.launch_cooldown[side.index()]
    }

    pub fn contacts(&self, observer: Side) -> Vec<ContactView> {
        let mem = &self.memory[observer.index()];
        let mut out = Vec::with_capacity(mem.contacts.len() + mem.ghosts.len());
        for c in &mem.contacts {
            let (name, kind) = if c.level == ContactState::Confirmed {
                match self.ship(c.ship) {
                    Some(s) => (Some(s.name), Some(s.kind)),
                    None => (None, None),
                }
            } else {
                (None, None)
            };
            out.push(ContactView {
                ship_id: Some(c.ship),
                name,
                kind,
                pos: c.last_pos,
                state: c.level,
                age: 0.0,
                ghost: false,
            });
        }
        for g in &mem.ghosts {
            out.push(ContactView {
                ship_id: None,
                name: None,
                kind: None,
                pos: g.pos,
                state: ContactState::Uncertain,
                age: g.age,
                ghost: true,
            });
        }
        out
    }

    /// Live enemy ships currently detected by `side` (Confirmed or Uncertain),
    /// with their level and last known position. Used by AI and auto-fire.
    pub fn detected_enemy_ships(&self, side: Side) -> Vec<(ShipId, ContactLevel, (f32, f32))> {
        self.memory[side.index()]
            .contacts
            .iter()
            .map(|c| (c.ship, c.level, c.last_pos))
            .collect()
    }

    /// Current knowledge level of `ship` for `observer`, if it is live.
    pub fn contact_level(&self, observer: Side, ship: ShipId) -> Option<ContactLevel> {
        self.memory[observer.index()]
            .contacts
            .iter()
            .find(|c| c.ship == ship)
            .map(|c| c.level)
    }

    /// `true` when `ship` is a live (currently visible) contact of `observer`.
    pub fn is_detected(&self, observer: Side, ship: ShipId) -> bool {
        self.contact_level(observer, ship).is_some()
    }

    /// Last known position of an enemy ship: live contact position, else the
    /// ghost contact position, else `None`. (`None` for own or unknown ships.)
    pub fn known_enemy_pos(&self, observer: Side, ship: ShipId) -> Option<(f32, f32)> {
        if self.ship(ship).map_or(false, |s| s.side == observer) {
            return None;
        }
        let mem = &self.memory[observer.index()];
        if let Some(c) = mem.contacts.iter().find(|c| c.ship == ship) {
            return Some(c.last_pos);
        }
        mem.ghosts.iter().find(|g| g.ship == ship).map(|g| g.pos)
    }
}

/// Recomputes both contact pictures from current positions. Live contacts use
/// thresholds with hysteresis; contacts that drop out become ghosts.
pub(crate) fn update_detection(world: &mut World, dt: f32) {
    for side in Side::ALL {
        let mem = &mut world.memory[side.index()];
        for g in &mut mem.ghosts {
            g.age += dt;
        }
        mem.ghosts.retain(|g| g.age <= GHOST_SECS);
    }

    for observer in Side::ALL {
        let observer_idx = observer.index();
        let mut mem = world.memory[observer_idx].clone();

        // Radar sources: alive ships and airborne squadrons of the observer.
        let mut sources: Vec<((f32, f32), f32)> = Vec::new();
        for s in &world.ships {
            if s.side == observer && s.is_alive() && s.radar_range > 0.0 {
                sources.push((s.pos, s.radar_range));
            }
        }
        for sq in &world.squadrons {
            if sq.side == observer && sq.is_alive() && sq.is_airborne() {
                let range = match sq.kind {
                    SquadronKind::Awacs => AWACS_RADAR_RANGE,
                    SquadronKind::Strike => STRIKE_RADAR_RANGE,
                };
                sources.push((sq.pos, range));
            }
        }

        // Snapshot of enemy ships (id, position, alive).
        let enemies: Vec<(ShipId, (f32, f32), bool)> = world
            .ships
            .iter()
            .filter(|s| s.side != observer)
            .map(|s| (s.id, s.pos, s.is_alive()))
            .collect();

        // Dead ships leave the contact picture (including ghost memory).
        mem.contacts
            .retain(|c| enemies.iter().any(|(id, _, alive)| *id == c.ship && *alive));
        mem.ghosts
            .retain(|g| enemies.iter().any(|(id, _, alive)| *id == g.ship && *alive));

        for (ship, pos, alive) in enemies {
            if !alive {
                continue;
            }
            let existing = mem
                .contacts
                .iter()
                .find(|c| c.ship == ship)
                .map(|c| c.level);
            let best = sources
                .iter()
                .map(|&(spos, range)| dist(spos, pos) / range.max(1e-6))
                .fold(f32::INFINITY, f32::min);
            let next = match existing {
                Some(ContactState::Confirmed) => {
                    if best <= CONFIRMED_KEEP_FRACTION {
                        Some(ContactState::Confirmed)
                    } else {
                        None
                    }
                }
                Some(ContactState::Uncertain) => {
                    if best <= CONFIRM_FRACTION {
                        Some(ContactState::Confirmed)
                    } else if best <= UNCERTAIN_KEEP_FRACTION {
                        Some(ContactState::Uncertain)
                    } else {
                        None
                    }
                }
                None => {
                    if best <= CONFIRM_FRACTION {
                        Some(ContactState::Confirmed)
                    } else if best <= DETECT_FRACTION {
                        Some(ContactState::Uncertain)
                    } else {
                        None
                    }
                }
            };
            match next {
                Some(level) => {
                    if let Some(c) = mem.contacts.iter_mut().find(|c| c.ship == ship) {
                        c.level = level;
                        c.last_pos = pos;
                    } else {
                        mem.contacts.push(LiveContact {
                            ship,
                            level,
                            last_pos: pos,
                        });
                        mem.contacts.sort_by_key(|c| c.ship);
                    }
                    mem.ghosts.retain(|g| g.ship != ship);
                    if observer == Side::Player
                        && existing != Some(ContactState::Confirmed)
                        && level == ContactState::Confirmed
                    {
                        if let Some(s) = world.ship(ship) {
                            world.push_log(
                                LogTone::Orange,
                                format!("Contacto confirmado: {} ({}).", s.name, s.kind.label_pt()),
                            );
                        }
                    }
                }
                None => {
                    if let Some(c) = mem.contacts.iter().find(|c| c.ship == ship).copied() {
                        mem.contacts.retain(|c| c.ship != ship);
                        if let Some(g) = mem.ghosts.iter_mut().find(|g| g.ship == ship) {
                            g.pos = c.last_pos;
                            g.age = 0.0;
                        } else {
                            mem.ghosts.push(GhostContact {
                                ship,
                                pos: c.last_pos,
                                age: 0.0,
                            });
                            mem.ghosts.sort_by_key(|g| g.ship);
                        }
                        if observer == Side::Player {
                            world.push_log(
                                LogTone::Yellow,
                                "Contacto perdido — último sinal conhecido.".to_string(),
                            );
                        }
                    }
                }
            }
        }
        world.memory[observer_idx] = mem;
    }
}

// ----------------------------------------------------------------------
// Cosmetic effects and helpers
// ----------------------------------------------------------------------

impl World {
    /// Advances explosions, motion trails and hit flashes.
    pub fn update_effects(&mut self, dt: f32) {
        self.explosions.retain_mut(|e| {
            e.age += dt;
            e.age < e.duration
        });
        for ship in &mut self.ships {
            for i in (1..ship.trail.len()).rev() {
                ship.trail[i] = ship.trail[i - 1];
            }
            ship.trail[0] = ship.pos;
            if ship.trail_len < ship.trail.len() {
                ship.trail_len += 1;
            }
            if ship.damage_flash > 0.0 {
                ship.damage_flash = (ship.damage_flash - dt).max(0.0);
            }
        }
        for sq in &mut self.squadrons {
            if !sq.is_alive() {
                continue;
            }
            for i in (1..sq.trail.len()).rev() {
                sq.trail[i] = sq.trail[i - 1];
            }
            sq.trail[0] = sq.pos;
            if sq.trail_len < sq.trail.len() {
                sq.trail_len += 1;
            }
        }
    }
}

impl Default for World {
    fn default() -> Self {
        Self::new()
    }
}

/// Base statistics of one ship kind.
struct ShipStats {
    hp: f32,
    speed: f32,
    fire_range: f32,
    fire_interval: f32,
    damage: f32,
    aa_range: f32,
    aa_interval: f32,
    aa_damage: f32,
}

impl ShipStats {
    fn for_kind(kind: ShipKind) -> Self {
        match kind {
            ShipKind::Carrier => Self {
                hp: 720.0,
                speed: 0.5,
                fire_range: 3.2,
                fire_interval: 4.0,
                damage: 5.0,
                aa_range: 2.0,
                aa_interval: 2.5,
                aa_damage: 4.0,
            },
            ShipKind::Destroyer => Self {
                hp: 450.0,
                speed: 0.7,
                fire_range: 3.5,
                fire_interval: 3.0,
                damage: 6.0,
                aa_range: 2.0,
                aa_interval: 2.5,
                aa_damage: 4.0,
            },
            ShipKind::Frigate => Self {
                hp: 300.0,
                speed: 0.8,
                fire_range: 3.0,
                fire_interval: 2.2,
                damage: 4.0,
                aa_range: 2.0,
                aa_interval: 2.5,
                aa_damage: 4.0,
            },
        }
    }
}

fn split_hms(total: u32) -> (u32, u32, u32) {
    (total / 3600 % 24, (total % 3600) / 60, total % 60)
}

/// Euclidean distance between two points.
pub(crate) fn dist(a: (f32, f32), b: (f32, f32)) -> f32 {
    let dx = a.0 - b.0;
    let dy = a.1 - b.1;
    (dx * dx + dy * dy).sqrt()
}

/// Clamps a point to the playable square.
pub(crate) fn clamp_world(p: (f32, f32)) -> (f32, f32) {
    (
        p.0.clamp(-WORLD_HALF, WORLD_HALF),
        p.1.clamp(-WORLD_HALF, WORLD_HALF),
    )
}

/// Local escort slot offset for a formation.
pub(crate) fn slot_offset(formation: Formation, escort_idx: usize) -> (f32, f32) {
    let slots = match formation {
        Formation::Ring => RING_SLOTS,
        Formation::Column => COLUMN_SLOTS,
    };
    slots[escort_idx % slots.len()]
}

/// Rotates a fleet-local offset by `heading_deg` and adds it to `anchor`.
pub(crate) fn rotate_into(anchor: (f32, f32), heading_deg: f32, local: (f32, f32)) -> (f32, f32) {
    let (sin, cos) = heading_deg.to_radians().sin_cos();
    (
        anchor.0 + local.0 * cos - local.1 * sin,
        anchor.1 + local.0 * sin + local.1 * cos,
    )
}

/// Compass bearing from `from` to `to` in degrees (0..360).
pub(crate) fn bearing(from: (f32, f32), to: (f32, f32)) -> f32 {
    (to.1 - from.1)
        .atan2(to.0 - from.0)
        .to_degrees()
        .rem_euclid(360.0)
}

/// Turns `current` toward `target` by at most `max_delta` degrees.
pub(crate) fn turn_toward(current: f32, target: f32, max_delta: f32) -> f32 {
    let diff = (target - current + 180.0).rem_euclid(360.0) - 180.0;
    let step = diff.clamp(-max_delta, max_delta);
    (current + step).rem_euclid(360.0)
}

/// Moves from `from` toward `to` by at most `max_dist`. Returns the new
/// position and whether the destination was reached.
pub(crate) fn move_toward(from: (f32, f32), to: (f32, f32), max_dist: f32) -> ((f32, f32), bool) {
    let dx = to.0 - from.0;
    let dy = to.1 - from.1;
    let d = (dx * dx + dy * dy).sqrt();
    if d <= max_dist || d < 1e-6 {
        return (to, true);
    }
    let ratio = max_dist / d;
    ((from.0 + dx * ratio, from.1 + dy * ratio), false)
}

/// Re-export of the deterministic simulation step.
#[allow(unused_imports)]
pub use crate::game::step::step;
