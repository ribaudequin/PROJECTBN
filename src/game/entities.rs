//! Naval and air entities (headless module, no UI dependency).

/// Side of the battle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Side {
    Player,
    Enemy,
}

impl Side {
    /// Both sides in fixed processing order (deterministic simulation).
    pub const ALL: [Side; 2] = [Side::Player, Side::Enemy];

    /// Array index used by per-side world tables.
    pub fn index(self) -> usize {
        match self {
            Side::Player => 0,
            Side::Enemy => 1,
        }
    }

    /// The opposing side.
    #[allow(dead_code)]
    pub fn other(self) -> Side {
        match self {
            Side::Player => Side::Enemy,
            Side::Enemy => Side::Player,
        }
    }
}

/// Stable identifier of a surface ship.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ShipId(pub u64);

/// Stable identifier of an air squadron.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SquadronId(pub u64);

/// Kind of surface ship.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShipKind {
    Carrier,
    Destroyer,
    Frigate,
}

impl ShipKind {
    /// Portuguese type label used in log lines and UI.
    pub fn label_pt(self) -> &'static str {
        match self {
            ShipKind::Carrier => "Porta-aviões",
            ShipKind::Destroyer => "Destróier",
            ShipKind::Frigate => "Fragata",
        }
    }
}

/// Per-ship individual order that overrides the fleet formation slot.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ShipOrder {
    /// Sail directly to a world position; cleared on arrival.
    Move { dest: (f32, f32) },
    /// Pursue a target ship until it is dead or lost; cleared with a fleet order.
    AttackShip { target: ShipId },
}

/// A surface ship.
#[derive(Debug, Clone)]
pub struct Ship {
    pub id: ShipId,
    pub side: Side,
    pub kind: ShipKind,
    pub name: &'static str,
    /// Position in world units (x, y in [-WORLD_HALF, WORLD_HALF]).
    pub pos: (f32, f32),
    /// Heading in degrees (0 = +x, counter-clockwise).
    pub heading: f32,
    pub hp: f32,
    pub max_hp: f32,
    /// Movement speed in world units per second.
    pub speed: f32,
    /// Surface fire range, interval (seconds), damage per shot.
    pub fire_range: f32,
    pub fire_interval: f32,
    pub damage: f32,
    /// Seconds until the next surface shot.
    pub cooldown: f32,
    /// Anti-air range, interval (seconds), damage per shot.
    pub aa_range: f32,
    pub aa_interval: f32,
    pub aa_damage: f32,
    /// Seconds until the next anti-air shot.
    pub aa_cooldown: f32,
    /// Radar range in world units.
    pub radar_range: f32,
    /// Seconds since the last damage taken (used for hit flashes).
    pub damage_flash: f32,
    /// Previous positions for motion trails.
    pub trail: [(f32, f32); 4],
    pub trail_len: usize,
    /// Individual order overriding the fleet formation slot, if any.
    pub individual: Option<ShipOrder>,
}

impl Ship {
    pub fn is_alive(&self) -> bool {
        self.hp > 0.0
    }

    /// HP as a fraction of the maximum (0.0..=1.0).
    pub fn hp_fraction(&self) -> f32 {
        if self.max_hp <= 0.0 {
            0.0
        } else {
            (self.hp / self.max_hp).clamp(0.0, 1.0)
        }
    }

    /// `true` for frigates (feminine nouns in Portuguese log lines).
    pub fn is_feminine(&self) -> bool {
        self.kind == ShipKind::Frigate
    }
}

/// Level of knowledge about an enemy ship in one side's contact picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContactState {
    /// Generic contact: identity and kind are hidden.
    Uncertain,
    /// Identified contact: name and kind are revealed.
    Confirmed,
}

/// Alias used by the detection query API (same meaning as [`ContactState`]).
pub type ContactLevel = ContactState;

/// One plane inside a squadron.
#[derive(Debug, Clone, Copy)]
pub struct Plane {
    pub hp: f32,
    pub max_hp: f32,
}

impl Plane {
    pub fn is_alive(&self) -> bool {
        self.hp > 0.0
    }
}

/// Kind of air squadron.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SquadronKind {
    Strike,
    Awacs,
}

/// Deployment state of a squadron.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SquadronState {
    /// On board; `ready_in` seconds until it can launch again (0 = ready).
    Hangar { ready_in: f32 },
    /// Flying.
    Airborne,
}

/// Order given to an airborne squadron.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum AirOrder {
    /// Fly to a point and orbit there.
    Patrol { pos: (f32, f32) },
    /// Attack a specific ship (strike squadrons only).
    AttackShip { target: ShipId },
    /// Attack detected ships in the area around a point (strike squadrons only).
    AttackArea { pos: (f32, f32) },
    /// Fly back to the carrier and recover.
    Return,
}

/// An air squadron (strike wing or AWACS).
#[derive(Debug, Clone)]
pub struct Squadron {
    pub id: SquadronId,
    pub side: Side,
    pub name: &'static str,
    pub kind: SquadronKind,
    pub planes: Vec<Plane>,
    pub state: SquadronState,
    /// Position in world units.
    pub pos: (f32, f32),
    /// Heading in degrees.
    pub heading: f32,
    /// Fuel percentage (0..=100).
    pub fuel: f32,
    /// Remaining air-to-ground missiles (strike squadrons).
    pub missiles: u32,
    /// Seconds until the next missile salvo.
    pub cooldown: f32,
    /// Current order.
    pub order: AirOrder,
    /// Last / live attack target.
    pub target: Option<ShipId>,
    /// Last known position of the attack target (updated while detected).
    pub target_pos: (f32, f32),
    /// Seconds the current attack target has been hidden from detection.
    pub target_hidden: f32,
    /// Set when an AttackShip target died and the order degraded to AttackArea.
    pub target_dead: bool,
    /// Orbit phase angle in radians.
    pub orbit_angle: f32,
    /// Previous positions for motion trails.
    pub trail: [(f32, f32); 4],
    pub trail_len: usize,
}

impl Squadron {
    pub fn alive_planes(&self) -> usize {
        self.planes.iter().filter(|p| p.is_alive()).count()
    }

    pub fn is_alive(&self) -> bool {
        self.planes.iter().any(|p| p.is_alive())
    }

    /// `true` when the squadron is flying.
    pub fn is_airborne(&self) -> bool {
        self.state == SquadronState::Airborne
    }

    /// Total remaining HP of the squadron's planes as a fraction (0.0..=1.0).
    #[allow(dead_code)]
    pub fn hp_fraction(&self) -> f32 {
        let total: f32 = self.planes.iter().map(|p| p.max_hp.max(0.0)).sum();
        if total <= 0.0 {
            return 0.0;
        }
        let alive: f32 = self.planes.iter().map(|p| p.hp.max(0.0)).sum();
        (alive / total).clamp(0.0, 1.0)
    }

    /// HP of the first plane still flying (0.0 when all are lost).
    #[allow(dead_code)]
    pub fn next_plane_hp(&self) -> f32 {
        self.planes
            .iter()
            .find(|p| p.is_alive())
            .map_or(0.0, |p| p.hp)
    }
}

/// Explosion marker created when a ship is destroyed.
#[derive(Debug, Clone, Copy)]
pub struct Explosion {
    pub pos: (f32, f32),
    /// Seconds since creation.
    pub age: f32,
    /// Total lifetime in seconds.
    pub duration: f32,
}

impl Explosion {
    pub fn new(pos: (f32, f32)) -> Self {
        Self {
            pos,
            age: 0.0,
            duration: 0.9,
        }
    }
}
