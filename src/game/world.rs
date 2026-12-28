use crate::game::entities::{Side, Unit};

/// Estado do mundo de batalha (headless).
pub struct World {
    pub units: Vec<Unit>,
    pub next_id: u64,
}

impl World {
    pub fn new() -> Self {
        Self {
            units: Vec::new(),
            next_id: 1,
        }
    }

    pub fn add_unit(&mut self, side: Side, kind: crate::game::entities::UnitKind, pos: (f32, f32)) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        self.units.push(Unit::new(id, side, kind, pos));
        id
    }

    pub fn player_units(&self) -> Vec<&Unit> {
        self.units.iter().filter(|u| u.side == Side::Player).collect()
    }

    pub fn enemy_units(&self) -> Vec<&Unit> {
        self.units.iter().filter(|u| u.side == Side::Enemy).collect()
    }
}

impl Default for World {
    fn default() -> Self {
        Self::new()
    }
}
