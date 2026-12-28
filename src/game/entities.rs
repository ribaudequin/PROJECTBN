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
    /// Tempo (segundos) desde o último dano recebido (para efeito de piscar).
    pub damage_flash: f32,
    /// Últimas posições para rastro de movimento (usado por aviões).
    pub trail: [(f32, f32); 4],
    /// Quantas entradas do rastro estão ativas.
    pub trail_len: usize,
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
            damage_flash: 0.0,
            trail: [(0.0, 0.0); 4],
            trail_len: 0,
        }
    }
}

/// Partícula de explosão (para efeito visual quando uma unidade é destruída).
#[derive(Debug, Clone, Copy)]
pub struct Explosion {
    pub pos: (f32, f32),
    /// Tempo decorrido desde a criação (segundos).
    pub age: f32,
    /// Duração total da explosão (segundos).
    pub duration: f32,
}

impl Explosion {
    pub fn new(pos: (f32, f32)) -> Self {
        Self {
            pos,
            age: 0.0,
            duration: 0.6,
        }
    }
}
