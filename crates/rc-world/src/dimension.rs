//! Dual-Dimension Support (`Overworld` <-> `Nether`) with 1:1 Vanilla 8:1 coordinate scaling.

use crate::BlockStateId;

/// Bootstrap block IDs for Nether & Enchanting (synchronized with `rc_data::blocks`).
pub const OBSIDIAN: BlockStateId = BlockStateId(34);
pub const NETHER_PORTAL: BlockStateId = BlockStateId(35);
pub const NETHERRACK: BlockStateId = BlockStateId(36);
pub const SOUL_SAND: BlockStateId = BlockStateId(37);
pub const ENCHANTING_TABLE: BlockStateId = BlockStateId(38);

#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Default)]
pub enum Dimension {
    #[default]
    Overworld,
    Nether,
    TheEnd,
}

impl Dimension {
    pub fn label(self) -> &'static str {
        match self {
            Self::Overworld => "OVERWORLD",
            Self::Nether => "THE NETHER",
            Self::TheEnd => "THE END",
        }
    }

    pub fn shader_id(self) -> f32 {
        match self {
            Self::Overworld => 0.0,
            Self::Nether => 1.0,
            Self::TheEnd => 2.0,
        }
    }

    pub fn from_identifier(id: &str) -> Self {
        let low = id.to_ascii_lowercase();
        if low.contains("end") {
            Self::TheEnd
        } else if low.contains("nether") {
            Self::Nether
        } else {
            Self::Overworld
        }
    }

    /// Vanilla minimum chunk section Y (`-4` = y=-64 in Overworld; `0` = y=0 in Nether & The End).
    pub fn min_section_y(self) -> i32 {
        match self {
            Self::Overworld => -4,
            Self::Nether | Self::TheEnd => 0,
        }
    }

    /// Vanilla vertical chunk section count (`24` in Overworld; `16` in Nether & The End).
    pub fn section_count(self) -> usize {
        match self {
            Self::Overworld => 24,
            Self::Nether | Self::TheEnd => 16,
        }
    }

    pub fn opposite(self) -> Self {
        match self {
            Self::Overworld => Self::Nether,
            Self::Nether => Self::Overworld,
            Self::TheEnd => Self::Overworld,
        }
    }

    /// 1:1 Vanilla Nether 8:1 horizontal coordinate scaling (`x, z` scaled by 1/8 or x8).
    pub fn convert_coords(pos: [f64; 3], from: Self, to: Self) -> [f64; 3] {
        if from == to {
            return pos;
        }
        match (from, to) {
            (Self::Overworld, Self::Nether) => [
                (pos[0] / 8.0).clamp(-48.0, 48.0),
                14.0,
                (pos[2] / 8.0).clamp(-48.0, 48.0),
            ],
            (Self::Nether, Self::Overworld) => [
                (pos[0] * 8.0).clamp(-64.0, 64.0),
                15.0,
                (pos[2] * 8.0).clamp(-64.0, 64.0),
            ],
            _ => pos,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nether_coordinate_scaling_is_8_to_1() {
        let n = Dimension::convert_coords([64.0, 20.0, -32.0], Dimension::Overworld, Dimension::Nether);
        assert!((n[0] - 8.0).abs() < 1e-6);
        assert!((n[2] + 4.0).abs() < 1e-6);
        let o = Dimension::convert_coords(n, Dimension::Nether, Dimension::Overworld);
        assert!((o[0] - 64.0).abs() < 1e-6);
        assert!((o[2] + 32.0).abs() < 1e-6);
    }

    #[test]
    fn dimension_chunk_vertical_layout_matches_vanilla() {
        assert_eq!(Dimension::Overworld.min_section_y(), -4);
        assert_eq!(Dimension::Overworld.section_count(), 24);
        assert_eq!(Dimension::Nether.min_section_y(), 0);
        assert_eq!(Dimension::Nether.section_count(), 16);
        assert_eq!(Dimension::TheEnd.min_section_y(), 0);
        assert_eq!(Dimension::TheEnd.section_count(), 16);
    }
}
