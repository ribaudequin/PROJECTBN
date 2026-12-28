use crate::game::entities::{ContactState, Side, UnitKind};
use crate::game::world::World;

/// Comportamento da IA adversária (headless).
pub struct Ai;

impl Ai {
    pub fn new() -> Self {
        Self
    }

    /// Atualiza todas as unidades inimigas para um frame de jogo.
    ///
    /// `dt` é o tempo decorrido em segundos desde a última atualização.
    pub fn update(&mut self, world: &mut World, dt: f32) {
        let enemy_units: Vec<u64> = world
            .enemy_units()
            .iter()
            .filter(|u| u.hp > 0.0)
            .map(|u| u.id)
            .collect();

        for unit_id in enemy_units {
            self.update_unit(world, unit_id, dt);
        }

        // Remover unidades destruídas.
        world.remove_destroyed_units();
    }

    fn update_unit(&self, world: &mut World, unit_id: u64, dt: f32) {
        // Obter referência à unidade inimiga.
        let (unit_pos, unit_kind, unit_range, unit_speed, current_target) = {
            let unit = match world.get_unit(unit_id) {
                Some(u) => u,
                None => return,
            };
            (
                unit.pos,
                unit.kind,
                unit.attack_range,
                unit.speed,
                unit.target_id,
            )
        };

        // Se não tem alvo ou o alvo foi destruído, encontrar um novo.
        let target_id = match current_target {
            Some(id) if world.get_unit(id).map_or(true, |u| u.hp <= 0.0) => None,
            Some(id) => Some(id),
            None => None,
        };

        let target_id = match target_id {
            Some(id) => id,
            None => {
                // Prioridade: porta-aviões do jogador. Senão, a unidade do jogador mais próxima.
                if let Some(carrier) = world.player_carrier() {
                    carrier.id
                } else if let Some(nearest) = world.nearest_player_unit(unit_pos) {
                    nearest.id
                } else {
                    // Não há alvos disponíveis.
                    return;
                }
            }
        };

        // Obter posição do alvo.
        let target_pos = match world.get_unit(target_id) {
            Some(u) => u.pos,
            None => return,
        };

        // Calcular direção e distância até ao alvo.
        let dx = target_pos.0 - unit_pos.0;
        let dy = target_pos.1 - unit_pos.1;
        let dist = (dx * dx + dy * dy).sqrt();

        // Atualizar rumo da unidade.
        let heading = dy.atan2(dx).to_degrees();

        // Se dentro do alcance de ataque, aplicar dano.
        if dist <= unit_range {
            // Dano baseado no tipo de unidade.
            let damage = match unit_kind {
                UnitKind::Carrier => 15.0,
                UnitKind::Destroyer => 10.0,
                UnitKind::Frigate => 8.0,
                UnitKind::Aircraft => 5.0,
            } * dt;

            world.apply_damage(target_id, damage);

            // Se o alvo for do jogador e era incerto, tornar-se confirmado.
            if let Some(t) = world.get_unit(target_id) {
                if t.side == Side::Player && t.state == ContactState::Uncertain {
                    if let Some(tu) = world.get_unit_mut(target_id) {
                        tu.state = ContactState::Confirmed;
                    }
                }
            }
        } else {
            // Mover em direção ao alvo.
            let move_dist = unit_speed * dt;
            let step = move_dist.min(dist);
            let new_pos = (
                unit_pos.0 + (dx / dist) * step,
                unit_pos.1 + (dy / dist) * step,
            );

            if let Some(unit) = world.get_unit_mut(unit_id) {
                unit.pos = new_pos;
                unit.heading = heading;
                unit.target_id = Some(target_id);

                // Se o alvo for do jogador e a unidade estiver perto, tornar-se confirmado.
                if let Some(target) = world.get_unit(target_id) {
                    if target.side == Side::Player && target.state == ContactState::Uncertain {
                        if dist <= unit_range * 2.0 {
                            if let Some(tu) = world.get_unit_mut(target_id) {
                                tu.state = ContactState::Confirmed;
                            }
                        }
                    }
                }
            }
        }
    }
}

impl Default for Ai {
    fn default() -> Self {
        Self::new()
    }
}
