/// Objetivos de cada lado e lógica de vitória/derrota (headless).

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Objective {
    SinkEnemyCarrier,
    ProtectOwnShips,
    EscortTarget(u64),
}

/// Resultado do jogo: qual lado venceu (ou ainda em curso).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GameResult {
    Ongoing,
    PlayerWins,
    EnemyWins,
}

/// Motivo do fim de jogo (para exibição no ecrã de fim).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EndReason {
    CarrierSunk,      // Porta-aviões afundado
    AllShipsLost,     // Todos os navios perdidos
}

#[derive(Debug, Clone)]
pub struct Objectives {
    pub player: Objective,
    pub enemy: Objective,
}

impl Objectives {
    pub fn default_scenario() -> Self {
        Self {
            player: Objective::SinkEnemyCarrier,
            enemy: Objective::SinkEnemyCarrier,
        }
    }

    /// Verificar se o jogo terminou e quem venceu, com base no mundo atual.
    pub fn check_result(&self, world: &crate::game::world::World) -> GameResult {
        let player_carrier_sunk = world
            .player_units()
            .iter()
            .any(|u| u.kind == crate::game::entities::UnitKind::Carrier && u.hp <= 0.0);
        let enemy_carrier_sunk = world
            .enemy_units()
            .iter()
            .any(|u| u.kind == crate::game::entities::UnitKind::Carrier && u.hp <= 0.0);

        match (player_carrier_sunk, enemy_carrier_sunk) {
            (true, true) => GameResult::EnemyWins, // ambos afundados — empate conta como derrota do jogador
            (true, false) => GameResult::EnemyWins,
            (false, true) => GameResult::PlayerWins,
            (false, false) => GameResult::Ongoing,
        }
    }

    /// Obter a unidade alvo do jogador (porta-aviões inimigo).
    pub fn player_target<'a>(
        &self,
        world: &'a crate::game::world::World,
    ) -> Option<&'a crate::game::entities::Unit> {
        match self.player {
            Objective::SinkEnemyCarrier => world
                .enemy_units()
                .iter()
                .find(|u| u.kind == crate::game::entities::UnitKind::Carrier)
                .copied(),
            Objective::ProtectOwnShips => None,
            Objective::EscortTarget(id) => world.get_unit(id),
        }
    }

    /// Obter a unidade alvo do inimigo (porta-aviões do jogador).
    pub fn enemy_target<'a>(
        &self,
        world: &'a crate::game::world::World,
    ) -> Option<&'a crate::game::entities::Unit> {
        match self.enemy {
            Objective::SinkEnemyCarrier => world
                .player_units()
                .iter()
                .find(|u| u.kind == crate::game::entities::UnitKind::Carrier)
                .copied(),
            Objective::ProtectOwnShips => None,
            Objective::EscortTarget(id) => world.get_unit(id),
        }
    }

    /// O porta-aviões do jogador foi destruído?
    pub fn player_carrier_destroyed(&self, world: &crate::game::world::World) -> bool {
        world
            .player_units()
            .iter()
            .any(|u| u.kind == crate::game::entities::UnitKind::Carrier && u.hp <= 0.0)
    }

    /// O porta-aviões inimigo foi destruído?
    pub fn enemy_carrier_destroyed(&self, world: &crate::game::world::World) -> bool {
        world
            .enemy_units()
            .iter()
            .any(|u| u.kind == crate::game::entities::UnitKind::Carrier && u.hp <= 0.0)
    }
}

impl Default for Objectives {
    fn default() -> Self {
        Self::default_scenario()
    }
}
