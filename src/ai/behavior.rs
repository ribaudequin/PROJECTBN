use crate::game::world::World;

/// Comportamento da IA adversária (headless).
pub struct Ai;

impl Ai {
    pub fn new() -> Self {
        Self
    }

    pub fn update(&mut self, _world: &mut World) {
        // Placeholder: lógica de IA a ser implementada.
    }
}
