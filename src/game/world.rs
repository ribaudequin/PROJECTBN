use crate::game::entities::{Side, Unit, UnitKind};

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

    /// Cria um cenário padrão com unidades de exemplo para ambos os lados.
    pub fn default_scenario() -> Self {
        let mut world = Self::new();

        // Jogador: porta-aviões + escoltas.
        world.add_unit(Side::Player, UnitKind::Carrier, (0.0, 0.0));
        world.add_unit(Side::Player, UnitKind::Destroyer, (-3.0, -1.0));
        world.add_unit(Side::Player, UnitKind::Frigate, (2.0, -2.0));

        // Inimigo: porta-aviões + escoltas + contacto incerto.
        world.add_unit(Side::Enemy, UnitKind::Carrier, (6.0, 2.0));
        world.add_unit(Side::Enemy, UnitKind::Destroyer, (4.0, 3.0));
        world.add_unit(Side::Enemy, UnitKind::Frigate, (1.0, -4.0));

        world
    }

    pub fn add_unit(
        &mut self,
        side: Side,
        kind: UnitKind,
        pos: (f32, f32),
    ) -> u64 {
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

    pub fn unit_count(&self) -> usize {
        self.units.len()
    }
}

impl Default for World {
    fn default() -> Self {
        Self::new()
    }
}
