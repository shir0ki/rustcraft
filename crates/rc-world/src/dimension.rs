//! Dual-Dimension Support (`Overworld` <-> `Nether`) with 1:1 Vanilla 8:1 coordinate scaling.

/// Bootstrap block IDs for Nether & Enchanting (synchronized with `rc_data::blocks`).
pub use crate::blocks::{ENCHANTING_TABLE, NETHER_PORTAL, NETHERRACK, OBSIDIAN, SOUL_SAND};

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
                (pos[0] / 8.0).clamp(-29_999_984.0, 29_999_984.0),
                pos[1].clamp(5.0, 120.0),
                (pos[2] / 8.0).clamp(-29_999_984.0, 29_999_984.0),
            ],
            (Self::Nether, Self::Overworld) => [
                (pos[0] * 8.0).clamp(-29_999_984.0, 29_999_984.0),
                pos[1].clamp(-60.0, 315.0),
                (pos[2] * 8.0).clamp(-29_999_984.0, 29_999_984.0),
            ],
            _ => pos,
        }
    }
}

/// Vanilla world border coordinate clamp for portal teleport destinations.
pub const WORLD_BORDER_CLAMP: f64 = 29_999_872.0;

/// Validate a Vanilla Nether portal obsidian frame (`4..=23` x `5..=23`, corners optional).
pub fn is_valid_nether_portal_frame(
    world: &crate::World,
    origin: [i32; 3],
    axis_x: bool,
    width: i32,
    height: i32,
) -> bool {
    if !(4..=23).contains(&width) || !(5..=23).contains(&height) {
        return false;
    }
    let [ox, oy, oz] = origin;
    for v in 0..height {
        for u in 0..width {
            let is_u_edge = u == 0 || u == width - 1;
            let is_v_edge = v == 0 || v == height - 1;
            if is_u_edge && is_v_edge {
                continue;
            }
            let Some(wy) = oy.checked_add(v) else {
                return false;
            };
            let (wx, wz) = if axis_x {
                let Some(wx) = ox.checked_add(u) else {
                    return false;
                };
                (wx, oz)
            } else {
                let Some(wz) = oz.checked_add(u) else {
                    return false;
                };
                (ox, wz)
            };
            let block = world.get_block(wx, wy, wz);
            if is_u_edge || is_v_edge {
                if block != OBSIDIAN {
                    return false;
                }
            } else if block != crate::blocks::AIR && block != NETHER_PORTAL {
                return false;
            }
        }
    }
    true
}

/// Validate a Vanilla Nether portal obsidian frame (`4..=23` x `5..=23`, corners optional)
/// using canonical names from the live `BlockRegistry` (version-independent across MC updates).
pub fn is_valid_nether_portal_frame_with_registry(
    world: &crate::World,
    registry: &crate::BlockRegistry,
    origin: [i32; 3],
    axis_x: bool,
    width: i32,
    height: i32,
) -> bool {
    if !(4..=23).contains(&width) || !(5..=23).contains(&height) {
        return false;
    }
    let [ox, oy, oz] = origin;
    for v in 0..height {
        for u in 0..width {
            let is_u_edge = u == 0 || u == width - 1;
            let is_v_edge = v == 0 || v == height - 1;
            if is_u_edge && is_v_edge {
                continue;
            }
            let Some(wy) = oy.checked_add(v) else {
                return false;
            };
            let (wx, wz) = if axis_x {
                let Some(wx) = ox.checked_add(u) else {
                    return false;
                };
                (wx, oz)
            } else {
                let Some(wz) = oz.checked_add(u) else {
                    return false;
                };
                (ox, wz)
            };
            let block = world.get_block(wx, wy, wz);
            let name = registry.get(block).name.as_ref();
            let short = name.strip_prefix("minecraft:").unwrap_or(name);
            if is_u_edge || is_v_edge {
                if short != "obsidian" {
                    return false;
                }
            } else if block != crate::blocks::AIR && short != "nether_portal" {
                return false;
            }
        }
    }
    true
}

/// Convert portal coordinates using Vanilla 8:1 scaling and clamp X/Z to `±29_999_872.0`.
pub fn nether_portal_target_clamped(pos: [f64; 3], from: Dimension, to: Dimension) -> [f64; 3] {
    let safe = pos.map(|c| if c.is_nan() { 0.0 } else { c });
    let scaled = Dimension::convert_coords(safe, from, to);
    [
        scaled[0].clamp(-WORLD_BORDER_CLAMP, WORLD_BORDER_CLAMP),
        if scaled[1].is_finite() {
            scaled[1]
        } else {
            0.0
        },
        scaled[2].clamp(-WORLD_BORDER_CLAMP, WORLD_BORDER_CLAMP),
    ]
}

/// Vanilla Respawn Anchor charge state (`0..=4` glowstone charges).
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Default)]
pub struct RespawnAnchorState {
    pub charges: u8,
}

impl RespawnAnchorState {
    pub const MAX_CHARGES: u8 = 4;

    pub fn new(charges: u8) -> Self {
        Self {
            charges: charges.min(Self::MAX_CHARGES),
        }
    }

    pub fn charge(&mut self) -> bool {
        if self.charges < Self::MAX_CHARGES {
            self.charges += 1;
            true
        } else {
            false
        }
    }

    pub fn consume(&mut self) -> bool {
        if self.charges > 0 {
            self.charges -= 1;
            true
        } else {
            false
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq)]
pub enum BedUseOutcome {
    SetSpawn,
    Explode { power: f32 },
}

#[derive(Copy, Clone, Debug, PartialEq)]
pub enum AnchorUseOutcome {
    SetSpawn,
    Explode { power: f32 },
    NotCharged,
}

pub fn use_bed_in_dimension(dim: Dimension) -> BedUseOutcome {
    match dim {
        Dimension::Overworld => BedUseOutcome::SetSpawn,
        Dimension::Nether | Dimension::TheEnd => BedUseOutcome::Explode { power: 5.0 },
    }
}

pub fn use_respawn_anchor_in_dimension(
    dim: Dimension,
    anchor: &RespawnAnchorState,
) -> AnchorUseOutcome {
    if anchor.charges == 0 {
        return AnchorUseOutcome::NotCharged;
    }
    match dim {
        Dimension::Nether => AnchorUseOutcome::SetSpawn,
        Dimension::Overworld | Dimension::TheEnd => AnchorUseOutcome::Explode { power: 5.0 },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_frame(
        origin: [i32; 3],
        axis_x: bool,
        width: i32,
        height: i32,
        include_corners: bool,
    ) -> crate::World {
        let mut world = crate::World::new();
        let [ox, oy, oz] = origin;
        for v in 0..height {
            for u in 0..width {
                let is_u_edge = u == 0 || u == width - 1;
                let is_v_edge = v == 0 || v == height - 1;
                if is_u_edge && is_v_edge && !include_corners {
                    continue;
                }
                if is_u_edge || is_v_edge {
                    let (wx, wy, wz) = if axis_x {
                        (ox + u, oy + v, oz)
                    } else {
                        (ox, oy + v, oz + u)
                    };
                    world.set_block(wx, wy, wz, OBSIDIAN);
                }
            }
        }
        world
    }

    #[test]
    fn nether_coordinate_scaling_is_8_to_1() {
        let n =
            Dimension::convert_coords([64.0, 20.0, -32.0], Dimension::Overworld, Dimension::Nether);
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

    #[test]
    fn nether_portal_frame_validation_matches_vanilla_rules() {
        let world_x = build_frame([0, 64, 0], true, 4, 5, false);
        assert!(is_valid_nether_portal_frame(
            &world_x,
            [0, 64, 0],
            true,
            4,
            5
        ));

        let mut world_z = build_frame([2, 10, -4], false, 5, 6, true);
        world_z.set_block(2, 11, -3, NETHER_PORTAL);
        assert!(is_valid_nether_portal_frame(
            &world_z,
            [2, 10, -4],
            false,
            5,
            6
        ));

        world_z.set_block(2, 12, -2, OBSIDIAN);
        assert!(!is_valid_nether_portal_frame(
            &world_z,
            [2, 10, -4],
            false,
            5,
            6
        ));

        let mut broken = build_frame([0, 64, 0], true, 4, 5, true);
        broken.set_block(1, 64, 0, crate::blocks::AIR);
        assert!(!is_valid_nether_portal_frame(
            &broken,
            [0, 64, 0],
            true,
            4,
            5
        ));

        assert!(!is_valid_nether_portal_frame(
            &world_x,
            [0, 64, 0],
            true,
            3,
            5
        ));
        assert!(!is_valid_nether_portal_frame(
            &world_x,
            [0, 64, 0],
            true,
            4,
            4
        ));
        assert!(!is_valid_nether_portal_frame(
            &world_x,
            [0, 64, 0],
            true,
            24,
            5
        ));
        assert!(!is_valid_nether_portal_frame(
            &world_x,
            [0, 64, 0],
            true,
            4,
            24
        ));
    }

    #[test]
    fn nether_portal_target_clamps_to_vanilla_world_border() {
        let clamped = nether_portal_target_clamped(
            [4_000_000.0, 64.0, -4_000_000.0],
            Dimension::Nether,
            Dimension::Overworld,
        );
        assert_eq!(clamped[0], WORLD_BORDER_CLAMP);
        assert_eq!(clamped[2], -WORLD_BORDER_CLAMP);

        let scaled = nether_portal_target_clamped(
            [80.0, 70.0, -160.0],
            Dimension::Overworld,
            Dimension::Nether,
        );
        assert!((scaled[0] - 10.0).abs() < 1e-6);
        assert!((scaled[2] + 20.0).abs() < 1e-6);
    }

    #[test]
    fn bed_and_respawn_anchor_follow_vanilla_dimension_rules() {
        assert_eq!(
            use_bed_in_dimension(Dimension::Overworld),
            BedUseOutcome::SetSpawn
        );
        assert_eq!(
            use_bed_in_dimension(Dimension::Nether),
            BedUseOutcome::Explode { power: 5.0 }
        );
        assert_eq!(
            use_bed_in_dimension(Dimension::TheEnd),
            BedUseOutcome::Explode { power: 5.0 }
        );

        let mut anchor = RespawnAnchorState::default();
        assert_eq!(anchor.charges, 0);
        assert!(!anchor.consume());
        assert_eq!(
            use_respawn_anchor_in_dimension(Dimension::Nether, &anchor),
            AnchorUseOutcome::NotCharged
        );
        assert_eq!(
            use_respawn_anchor_in_dimension(Dimension::Overworld, &anchor),
            AnchorUseOutcome::NotCharged
        );
        assert_eq!(
            use_respawn_anchor_in_dimension(Dimension::TheEnd, &anchor),
            AnchorUseOutcome::NotCharged
        );

        for _ in 0..4 {
            assert!(anchor.charge());
        }
        assert_eq!(anchor.charges, 4);
        assert!(!anchor.charge());
        assert_eq!(
            use_respawn_anchor_in_dimension(Dimension::Nether, &anchor),
            AnchorUseOutcome::SetSpawn
        );
        assert_eq!(
            use_respawn_anchor_in_dimension(Dimension::Overworld, &anchor),
            AnchorUseOutcome::Explode { power: 5.0 }
        );
        assert_eq!(
            use_respawn_anchor_in_dimension(Dimension::TheEnd, &anchor),
            AnchorUseOutcome::Explode { power: 5.0 }
        );
        assert!(anchor.consume());
        assert_eq!(anchor.charges, 3);
    }
}
