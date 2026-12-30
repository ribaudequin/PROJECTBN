//! Palette and typography for the interface (embedded Inter fonts).
//! Colours are sampled from the reference mockups in `docs/mockups`.

use std::sync::Arc;

use egui::{Color32, FontFamily, FontId};

pub struct Theme;

impl Theme {
    /// Near-black petrol blue used as the main background.
    pub const BG_DARK: Color32 = Color32::from_rgb(7, 26, 36);
    /// Panels (top bar, sidebar, combat log).
    pub const PANEL: Color32 = Color32::from_rgb(11, 37, 49);
    /// Primary text / light buttons.
    pub const PALE: Color32 = Color32::from_rgb(214, 232, 236);
    /// Highlight cyan (allied units, primary buttons).
    pub const CYAN: Color32 = Color32::from_rgb(95, 211, 232);
    /// Lighter cyan used for hover states.
    pub const CYAN_LIGHT: Color32 = Color32::from_rgb(155, 222, 234);
    /// Secondary text.
    pub const MUTED: Color32 = Color32::from_rgb(143, 171, 180);
    /// Hairline borders between panels and radar rings.
    pub const BORDER: Color32 = Color32::from_rgb(40, 85, 102);
    /// Dimmer horizontal radar line.
    pub const BORDER_DIM: Color32 = Color32::from_rgb(32, 70, 85);
    /// Isometric grid on the tactical map.
    pub const GRID: Color32 = Color32::from_rgb(23, 58, 72);
    /// Background of the status bars.
    pub const TRACK: Color32 = Color32::from_rgb(28, 66, 80);
    /// Fill of allied ship hulls.
    pub const SHIP_FILL: Color32 = Color32::from_rgb(14, 52, 66);
    /// Confirmed enemy contact.
    pub const ORANGE: Color32 = Color32::from_rgb(255, 138, 76);
    /// Fill of enemy icons.
    pub const ORANGE_FILL: Color32 = Color32::from_rgb(53, 32, 26);
    /// Uncertain contact.
    pub const YELLOW: Color32 = Color32::from_rgb(232, 211, 95);
    /// Fill of the active formation button.
    pub const ACTIVE_FILL: Color32 = Color32::from_rgb(22, 70, 87);
    /// Dark ink used on light buttons.
    pub const INK: Color32 = Color32::from_rgb(7, 26, 36);
    /// Hover colour for pale buttons.
    pub const PALE_HOVER: Color32 = Color32::from_rgb(232, 243, 246);
}

/// Inter weight used for a piece of text.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Weight {
    Regular,
    Medium,
    SemiBold,
    Bold,
}

impl Weight {
    pub fn family_name(self) -> &'static str {
        match self {
            Weight::Regular => "inter-regular",
            Weight::Medium => "inter-medium",
            Weight::SemiBold => "inter-semibold",
            Weight::Bold => "inter-bold",
        }
    }

    pub fn family(self) -> FontFamily {
        FontFamily::Name(Arc::from(self.family_name()))
    }
}

/// Builds a `FontId` in the Inter family with the requested weight.
pub fn font(size: f32, weight: Weight) -> FontId {
    FontId::new(size, weight.family())
}
