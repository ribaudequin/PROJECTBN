use crate::game::entities::{Explosion, Side, Unit, UnitKind};

/// Estado do mundo de batalha (headless).
pub struct World {
    pub units: Vec<Unit>,
    pub explosions: Vec<Explosion>,
    pub next_id: u64,
}

impl World {
    pub fn new() -> Self {
        Self {
            units: Vec::new(),
            explosions: Vec::new(),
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

    /// Spawnar uma nova unidade no mundo (para unidades aéreas, reforços, etc.).
    pub fn spawn_unit(&mut self, side: Side, kind: UnitKind, pos: (f32, f32)) -> u64 {
        self.add_unit(side, kind, pos)
    }

    /// Contar unidades de um tipo e lado específicos.
    pub fn count_units_of_kind(&self, side: Side, kind: UnitKind) -> usize {
        self.units
            .iter()
            .filter(|u| u.side == side && u.kind == kind)
            .count()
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

    /// Obter uma referência mutável a uma unidade pelo ID.
    pub fn get_unit_mut(&mut self, id: u64) -> Option<&mut Unit> {
        self.units.iter_mut().find(|u| u.id == id)
    }

    /// Obter uma referência imutável a uma unidade pelo ID.
    pub fn get_unit(&self, id: u64) -> Option<&Unit> {
        self.units.iter().find(|u| u.id == id)
    }

    /// Encontrar o porta-aviões do jogador (se existir).
    pub fn player_carrier(&self) -> Option<&Unit> {
        self.player_units()
            .iter()
            .find(|u| u.kind == UnitKind::Carrier)
            .copied()
    }

    /// Encontrar a unidade do jogador mais próxima de uma posição.
    pub fn nearest_player_unit(&self, pos: (f32, f32)) -> Option<&Unit> {
        self.player_units()
            .iter()
            .min_by_key(|u| {
                let dx = u.pos.0 - pos.0;
                let dy = u.pos.1 - pos.1;
                ((dx * dx + dy * dy) * 1000.0) as i64
            })
            .copied()
    }

    /// Aplicar dano a uma unidade. Retorna true se a unidade foi destruída.
    pub fn apply_damage(&mut self, id: u64, amount: f32) -> bool {
        if let Some(unit) = self.get_unit_mut(id) {
            unit.hp -= amount;
            unit.hp = unit.hp.max(0.0);
            unit.damage_flash = 0.4; // efeito de piscar por 0.4s
            return unit.hp <= 0.0;
        }
        false
    }

    /// Remover unidades destruídas (hp <= 0), criando explosão para cada uma.
    pub fn remove_destroyed_units(&mut self) {
        let destroyed: Vec<(f32, f32)> = self
            .units
            .iter()
            .filter(|u| u.hp <= 0.0)
            .map(|u| u.pos)
            .collect();

        for pos in destroyed {
            self.explosions.push(Explosion::new(pos));
        }

        self.units.retain(|u| u.hp > 0.0);
    }

    /// Atualizar explosões e rastro de movimento (chamado a cada frame).
    pub fn update_effects(&mut self, dt: f32) {
        // Atualizar explosões.
        self.explosions.retain_mut(|e| {
            e.age += dt;
            e.age < e.duration
        });

        // Atualizar rastro de movimento das unidades vivas.
        for unit in &mut self.units {
            // Deslocar entradas do rastro.
            for i in (1..unit.trail.len()).rev() {
                unit.trail[i] = unit.trail[i - 1];
            }
            unit.trail[0] = unit.pos;
            if unit.trail_len < unit.trail.len() {
                unit.trail_len += 1;
            }
        }

        // Atualizar temporizador de dano flash.
        for unit in &mut self.units {
            if unit.damage_flash > 0.0 {
                unit.damage_flash -= dt;
                if unit.damage_flash < 0.0 {
                    unit.damage_flash = 0.0;
                }
            }
        }
    }

    /// Verificar se o jogador perdeu o porta-aviões.
    pub fn player_carrier_destroyed(&self) -> bool {
        self.player_units()
            .iter()
            .any(|u| u.kind == UnitKind::Carrier && u.hp <= 0.0)
    }

    /// Verificar se o inimigo perdeu o porta-aviões.
    pub fn enemy_carrier_destroyed(&self) -> bool {
        self.enemy_units()
            .iter()
            .any(|u| u.kind == UnitKind::Carrier && u.hp <= 0.0)
    }
}

impl Default for World {
    fn default() -> Self {
        Self::new()
    }
}
