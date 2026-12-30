//! Victory/defeat objectives and result evaluation (headless).

use crate::game::entities::Side;
use crate::game::world::{TIMEOUT_SECS, World};

/// Objective assigned to one side.
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(dead_code)]
pub enum Objective {
    SinkEnemyCarrier,
    ProtectOwnShips,
}

/// Outcome of the battle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GameResult {
    Ongoing,
    PlayerWins,
    EnemyWins,
}

/// Why the battle ended (shown on the end screen).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EndReason {
    /// The losing side's carrier was sunk (other ships may still be afloat).
    CarrierSunk,
    /// Every surface ship of the losing side was sunk.
    FleetDestroyed,
    /// The 300 s gameplay clock ran out; the side with more remaining ship HP
    /// wins (ties go to the enemy).
    Timeout,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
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

    /// A side loses when its carrier is sunk or all its surface ships are sunk.
    fn side_defeated(world: &World, side: Side) -> bool {
        world.alive_carrier(side).is_none() || world.alive_ship_count(side) == 0
    }

    /// Sum of remaining HP of the side's afloat surface ships.
    fn side_total_hp(world: &World, side: Side) -> f32 {
        world
            .ships
            .iter()
            .filter(|s| s.side == side && s.is_alive())
            .map(|s| s.hp.max(0.0))
            .sum()
    }

    /// Evaluates the current world state. Destroyed ships stay in the world
    /// with `hp <= 0`. Ties (both sides defeated in the same evaluation, or
    /// equal HP at timeout) are awarded to the enemy: the player loses ties.
    pub fn check_result(&self, world: &World) -> GameResult {
        let player_defeated = Self::side_defeated(world, Side::Player);
        let enemy_defeated = Self::side_defeated(world, Side::Enemy);
        if player_defeated {
            return GameResult::EnemyWins;
        }
        if enemy_defeated {
            return GameResult::PlayerWins;
        }
        if world.clock >= TIMEOUT_SECS {
            let player_hp = Self::side_total_hp(world, Side::Player);
            let enemy_hp = Self::side_total_hp(world, Side::Enemy);
            return if player_hp > enemy_hp {
                GameResult::PlayerWins
            } else {
                GameResult::EnemyWins
            };
        }
        GameResult::Ongoing
    }

    /// Reason for the given result, derived from the world state. For the
    /// losing side: no ships left -> FleetDestroyed, carrier sunk ->
    /// CarrierSunk, otherwise (timeout) Timeout.
    pub fn end_reason(&self, world: &World, result: GameResult) -> EndReason {
        let loser = match result {
            GameResult::PlayerWins => Some(Side::Enemy),
            GameResult::EnemyWins => Some(Side::Player),
            GameResult::Ongoing => None,
        };
        match loser {
            Some(side) => {
                if world.alive_ship_count(side) == 0 {
                    EndReason::FleetDestroyed
                } else if world.alive_carrier(side).is_none() {
                    EndReason::CarrierSunk
                } else {
                    EndReason::Timeout
                }
            }
            None => {
                if world.clock >= TIMEOUT_SECS {
                    EndReason::Timeout
                } else {
                    EndReason::CarrierSunk
                }
            }
        }
    }
}

impl Default for Objectives {
    fn default() -> Self {
        Self::default_scenario()
    }
}
