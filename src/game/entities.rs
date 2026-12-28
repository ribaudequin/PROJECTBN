/// Entidades navais e aéreas (módulo headless, sem dependência de UI).

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Player,
    Enemy,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnitKind {
    Carrier,
    Destroyer,
    Frigate,
    Aircraft,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContactState {
    Allied,    // ciano
    Confirmed, // laranja
    Uncertain, // amarelo
}

#[derive(Debug, Clone, Copy)]
pub struct Unit {
    pub id: u64,
    pub side: Side,
    pub kind: UnitKind,
    pub state: ContactState,
    /// Posição no espaço isométrico (x, y em unidades de mundo).
    pub pos: (f32, f32),
    /// Rumo em graus.
    pub heading: f32,
    pub hp: f32,
    pub max_hp: f32,
    /// ID da unidade que esta unidade está a atacar (se houver).
    pub target_id: Option<u64>,
    /// Alcance de ataque em unidades de mundo.
    pub attack_range: f32,
    /// Velocidade de movimento em unidades de mundo por segundo.
    pub speed: f32,
}

impl Unit {
    pub fn new(id: u64, side: Side, kind: UnitKind, pos: (f32, f32)) -> Self {
        let (attack_range, speed) = match kind {
            UnitKind::Carrier => (8.0, 1.0),
            UnitKind::Destroyer => (6.0, 2.0),
            UnitKind::Frigate => (5.0, 2.5),
            UnitKind::Aircraft => (4.0, 5.0),
        };
        Self {
            id,
            side,
            kind,
            state: ContactState::Allied,
            pos,
            heading: 0.0,
            hp: 100.0,
            max_hp: 100.0,
            target_id: None,
            attack_range,
            speed,
        }
    }
}
