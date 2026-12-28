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
}

impl Unit {
    pub fn new(id: u64, side: Side, kind: UnitKind, pos: (f32, f32)) -> Self {
        Self {
            id,
            side,
            kind,
            state: ContactState::Allied,
            pos,
            heading: 0.0,
            hp: 100.0,
            max_hp: 100.0,
        }
    }
}
