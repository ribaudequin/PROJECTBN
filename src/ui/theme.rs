/// Paleta de cores estilo sonar/radar (sem dependência de egui na lógica pura).

use egui::Color32;

pub struct Theme;

impl Theme {
    /// Fundo azul-petróleo escuro.
    pub const BG_DARK: Color32 = Color32::from_rgb(8, 24, 32);
    /// Grelha fraca.
    pub const GRID: Color32 = Color32::from_rgb(30, 60, 75);
    /// Ciano para unidades aliadas.
    pub const ALLIED: Color32 = Color32::from_rgb(0, 220, 220);
    /// Laranja para inimigos confirmados.
    pub const ENEMY: Color32 = Color32::from_rgb(255, 110, 40);
    /// Amarelo para contactos incertos.
    pub const UNCERTAIN: Color32 = Color32::from_rgb(255, 210, 60);
    /// Ciano ténue para anéis de alcance.
    pub const RANGE_RING: Color32 = Color32::from_rgb(60, 180, 180);
    /// Texto.
    pub const TEXT: Color32 = Color32::from_rgb(220, 235, 240);
    /// Texto secundário.
    pub const TEXT_MUTED: Color32 = Color32::from_rgb(140, 170, 180);
    /// Borda de painéis.
    pub const BORDER: Color32 = Color32::from_rgb(60, 110, 130);
}
