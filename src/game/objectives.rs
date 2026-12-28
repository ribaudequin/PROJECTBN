/// Objetivos de cada lado (headless).

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Objective {
    SinkEnemyCarrier,
    ProtectOwnShips,
    EscortTarget(u64),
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
}
