//! Vanilla 64×64 dual-layer player & mob skeletal box mesh generator (`entity_rig`).
//!
//! Generates normalized UV-mapped box geometry (`RigQuad`) for Vanilla Classic/Slim
//! player skins (base + inflated overlay layers) and common mobs, and evaluates
//! skeletal limb/head/crouch/swing pose transforms into entity-local quads ready
//! for `wgpu` rendering.

use std::f32::consts::{FRAC_PI_2, PI};

mod mobs;
use mobs::*;

/// Conversion factor from Minecraft model pixels (16 px = 1 block) to block units.
pub const PX_TO_BLOCK: f32 = 1.0 / 16.0;

/// Skeletal bone identifier for entity model parts.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
pub enum BoneId {
    Head,
    Body,
    RightArm,
    LeftArm,
    RightLeg,
    LeftLeg,
    Hat,
    Jacket,
    RightSleeve,
    LeftSleeve,
    RightPants,
    LeftPants,
    Accessory,
    LeftEar,
    RightEar,
}

impl BoneId {
    /// Returns the primary parent bone driving this bone's transform.
    #[inline]
    pub fn parent_bone(self) -> BoneId {
        match self {
            BoneId::Hat | BoneId::Accessory | BoneId::LeftEar | BoneId::RightEar => BoneId::Head,
            BoneId::Jacket => BoneId::Body,
            BoneId::RightSleeve => BoneId::RightArm,
            BoneId::LeftSleeve => BoneId::LeftArm,
            BoneId::RightPants => BoneId::RightLeg,
            BoneId::LeftPants => BoneId::LeftLeg,
            other => other,
        }
    }
}

/// Supported Vanilla humanoid and mob skeletal presets.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
pub enum EntityRigKind {
    PlayerClassic,
    PlayerSlim,
    Zombie,
    Skeleton,
    Piglin,
    Creeper,
    Villager,
    Witch,
    Illager,
    Ravager,
    QuadrupedCow,
    QuadrupedPig,
    QuadrupedSheep,
    Chicken,
    Wolf,
    Cat,
    Fox,
    Panda,
    Rabbit,
    Horse,
    Spider,
    Enderman,
    Slime,
    MagmaCube,
    IronGolem,
    CopperGolem,
    Ghast,
    Blaze,
}

/// Single box part inside a skeletal entity rig (all spatial coordinates in pixels, `Y = 0` at feet).
#[derive(Clone, Debug, PartialEq)]
pub struct ModelPartBox {
    pub bone: BoneId,
    /// Joint pivot in entity-local pixel space (`Y = 0` is ground/feet, `+Z` forward, `+X` left).
    pub pivot_px: [f32; 3],
    /// Minimum corner `[x, y, z]` of the uninflated box relative to `pivot_px`, in pixels.
    pub offset_px: [f32; 3],
    /// Box dimensions `[width_x, height_y, depth_z]` in pixels.
    pub size_px: [f32; 3],
    /// Top-left `(u, v)` origin of the Vanilla box UV net in texture pixels.
    pub uv_origin: [u16; 2],
    /// Uniform outward expansion per side in pixels (e.g., `0.25..=0.5` for dual-layer skin overlays).
    pub inflate_px: f32,
    /// True for outer skin overlay / clothing / wool layers.
    pub is_overlay: bool,
    /// Optional horizontal UV mirroring (used by legacy mirrored limbs).
    pub mirror_uv: bool,
    /// Intrinsic rest-pose X pitch rotation in radians (e.g. `+PI/2` for Vanilla quadruped torsos).
    pub base_pitch_rad: f32,
}

/// Complete skeletal entity rig definition with texture dimensions and part list.
#[derive(Clone, Debug, PartialEq)]
pub struct EntityRig {
    pub kind: EntityRigKind,
    pub tex_width: u16,
    pub tex_height: u16,
    pub parts: Vec<ModelPartBox>,
}

/// Evaluated textured quad in entity-local block coordinates (`16 px = 1.0 block`).
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct RigQuad {
    /// Four corners in counter-clockwise outward winding order.
    pub positions: [[f32; 3]; 4],
    /// Outward unit face normal.
    pub normal: [f32; 3],
    /// Normalized `[0.0, 1.0]` texture coordinates matching `positions`.
    pub uvs: [[f32; 2]; 4],
    pub bone: BoneId,
    pub is_overlay: bool,
}

/// Skeletal pose parameters compatible with `rc_sim::entity_interp::EntityAnimPose`.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct RigPose {
    /// Relative head yaw in radians (clamped safely during evaluation).
    pub head_yaw_rad: f32,
    /// Head pitch in radians (positive = looking down).
    pub head_pitch_rad: f32,
    /// Left leg swing pitch in radians.
    pub left_leg_pitch: f32,
    /// Right leg swing pitch in radians.
    pub right_leg_pitch: f32,
    /// Left arm swing pitch in radians.
    pub left_arm_pitch: f32,
    /// Right arm swing pitch in radians.
    pub right_arm_pitch: f32,
    /// Smooth sneaking/crouching blend in `[0.0, 1.0]`.
    pub crouch_blend: f32,
    /// Right-arm attack/interaction swing progress in `[0.0, 1.0]`.
    pub swing_progress: f32,
    /// Optional overall body facing yaw rotation around `+Y` in radians.
    pub body_yaw_rad: f32,
    /// Piglin ear flapping roll oscillation in radians (driven by walk phase).
    pub ear_flap_rad: f32,
    /// Baby mob proportions (0.75x head sitting at 0.5x body height, 0.5x torso & limbs).
    pub baby: bool,
    /// Uniform model scale multiplier (`0.0` or `1.0` = default 1.0x; e.g. `1.2` for Wither Skeleton).
    pub scale: f32,
}

impl EntityRig {
    /// Build a Vanilla skeletal rig preset for the requested [`EntityRigKind`].
    pub fn preset(kind: EntityRigKind) -> Self {
        match kind {
            EntityRigKind::PlayerClassic => build_humanoid_64x64(kind, false),
            EntityRigKind::PlayerSlim => build_humanoid_64x64(kind, true),
            EntityRigKind::Zombie => build_humanoid_64x64(kind, false),
            EntityRigKind::Skeleton => build_skeleton_64x32(),
            EntityRigKind::Piglin => build_piglin_64x64(),
            EntityRigKind::Creeper => build_creeper_64x32(),
            EntityRigKind::Villager => build_villager_64x64(),
            EntityRigKind::Witch => build_witch_64x128(),
            EntityRigKind::Illager => build_illager_64x64(),
            EntityRigKind::Ravager => build_ravager_128x128(),
            EntityRigKind::QuadrupedCow => build_quadruped_cow_64x32(),
            EntityRigKind::QuadrupedPig => build_quadruped_pig_64x32(),
            EntityRigKind::QuadrupedSheep => build_quadruped_sheep_64x32(),
            EntityRigKind::Chicken => build_chicken_64x32(),
            EntityRigKind::Wolf => build_wolf_64x32(),
            EntityRigKind::Cat => build_cat_64x32(),
            EntityRigKind::Fox => build_fox_48x32(),
            EntityRigKind::Panda => build_panda_64x64(),
            EntityRigKind::Rabbit => build_rabbit_64x32(),
            EntityRigKind::Horse => build_horse_64x64(),
            EntityRigKind::Spider => build_spider_64x32(),
            EntityRigKind::Enderman => build_enderman_64x32(),
            EntityRigKind::Slime => build_slime_64x32(),
            EntityRigKind::MagmaCube => build_magma_cube_64x32(),
            EntityRigKind::IronGolem => build_iron_golem_128x128(),
            EntityRigKind::CopperGolem => build_copper_golem_64x64(),
            EntityRigKind::Ghast => build_ghast_64x32(),
            EntityRigKind::Blaze => build_blaze_64x32(),
        }
    }

    /// Evaluate all parts in this rig under `pose` into entity-local [`RigQuad`] geometry.
    pub fn evaluate_quads(&self, pose: &RigPose) -> Vec<RigQuad> {
        evaluate_rig_quads(self, pose)
    }

    /// Build an inflated outer-layer rig (for Drowned seaweed, Stray clothes, Bogged moss/mushrooms).
    pub fn inflated_outer_layer(&self, extra_inflate_px: f32) -> Self {
        let mut parts = Vec::with_capacity(self.parts.len());
        for p in &self.parts {
            if !p.is_overlay {
                let mut cp = p.clone();
                cp.inflate_px += extra_inflate_px;
                cp.is_overlay = true;
                parts.push(cp);
            }
        }
        Self {
            kind: self.kind,
            tex_width: self.tex_width,
            tex_height: self.tex_height,
            parts,
        }
    }
}

fn build_humanoid_64x64(kind: EntityRigKind, slim: bool) -> EntityRig {
    let arm_w = if slim { 3.0 } else { 4.0 };
    // Right arm sits on -X side of the 8px-wide torso (x = -4..-4-arm_w);
    // pivot at shoulder (-5.0 for Classic, -4.5 for Slim; y = 22.0).
    let right_arm_pivot_x = if slim { -4.5 } else { -5.0 };
    let left_arm_pivot_x = if slim { 4.5 } else { 5.0 };
    let right_arm_off_x = if slim { -2.5 } else { -3.0 };
    let left_arm_off_x = if slim { -0.5 } else { -1.0 };

    let parts = vec![
        // Base layer (6 parts)
        ModelPartBox {
            bone: BoneId::Head,
            pivot_px: [0.0, 24.0, 0.0],
            offset_px: [-4.0, 0.0, -4.0],
            size_px: [8.0, 8.0, 8.0],
            uv_origin: [0, 0],
            inflate_px: 0.0,
            is_overlay: false,
            mirror_uv: false,
            base_pitch_rad: 0.0,
        },
        ModelPartBox {
            bone: BoneId::Body,
            pivot_px: [0.0, 24.0, 0.0],
            offset_px: [-4.0, -12.0, -2.0],
            size_px: [8.0, 12.0, 4.0],
            uv_origin: [16, 16],
            inflate_px: 0.0,
            is_overlay: false,
            mirror_uv: false,
            base_pitch_rad: 0.0,
        },
        ModelPartBox {
            bone: BoneId::RightArm,
            pivot_px: [right_arm_pivot_x, 22.0, 0.0],
            offset_px: [right_arm_off_x, -10.0, -2.0],
            size_px: [arm_w, 12.0, 4.0],
            uv_origin: [40, 16],
            inflate_px: 0.0,
            is_overlay: false,
            mirror_uv: false,
            base_pitch_rad: 0.0,
        },
        ModelPartBox {
            bone: BoneId::LeftArm,
            pivot_px: [left_arm_pivot_x, 22.0, 0.0],
            offset_px: [left_arm_off_x, -10.0, -2.0],
            size_px: [arm_w, 12.0, 4.0],
            uv_origin: [32, 48],
            inflate_px: 0.0,
            is_overlay: false,
            mirror_uv: false,
            base_pitch_rad: 0.0,
        },
        ModelPartBox {
            bone: BoneId::RightLeg,
            pivot_px: [-1.9, 12.0, 0.0],
            offset_px: [-2.0, -12.0, -2.0],
            size_px: [4.0, 12.0, 4.0],
            uv_origin: [0, 16],
            inflate_px: 0.0,
            is_overlay: false,
            mirror_uv: false,
            base_pitch_rad: 0.0,
        },
        ModelPartBox {
            bone: BoneId::LeftLeg,
            pivot_px: [1.9, 12.0, 0.0],
            offset_px: [-2.0, -12.0, -2.0],
            size_px: [4.0, 12.0, 4.0],
            uv_origin: [16, 48],
            inflate_px: 0.0,
            is_overlay: false,
            mirror_uv: false,
            base_pitch_rad: 0.0,
        },
        // Dual-layer outer overlays (6 parts, Vanilla 0.25..0.5 px inflation)
        ModelPartBox {
            bone: BoneId::Hat,
            pivot_px: [0.0, 24.0, 0.0],
            offset_px: [-4.0, 0.0, -4.0],
            size_px: [8.0, 8.0, 8.0],
            uv_origin: [32, 0],
            inflate_px: 0.5,
            is_overlay: true,
            mirror_uv: false,
            base_pitch_rad: 0.0,
        },
        ModelPartBox {
            bone: BoneId::Jacket,
            pivot_px: [0.0, 24.0, 0.0],
            offset_px: [-4.0, -12.0, -2.0],
            size_px: [8.0, 12.0, 4.0],
            uv_origin: [16, 32],
            inflate_px: 0.25,
            is_overlay: true,
            mirror_uv: false,
            base_pitch_rad: 0.0,
        },
        ModelPartBox {
            bone: BoneId::RightSleeve,
            pivot_px: [right_arm_pivot_x, 22.0, 0.0],
            offset_px: [right_arm_off_x, -10.0, -2.0],
            size_px: [arm_w, 12.0, 4.0],
            uv_origin: [40, 32],
            inflate_px: 0.25,
            is_overlay: true,
            mirror_uv: false,
            base_pitch_rad: 0.0,
        },
        ModelPartBox {
            bone: BoneId::LeftSleeve,
            pivot_px: [left_arm_pivot_x, 22.0, 0.0],
            offset_px: [left_arm_off_x, -10.0, -2.0],
            size_px: [arm_w, 12.0, 4.0],
            uv_origin: [48, 48],
            inflate_px: 0.25,
            is_overlay: true,
            mirror_uv: false,
            base_pitch_rad: 0.0,
        },
        ModelPartBox {
            bone: BoneId::RightPants,
            pivot_px: [-1.9, 12.0, 0.0],
            offset_px: [-2.0, -12.0, -2.0],
            size_px: [4.0, 12.0, 4.0],
            uv_origin: [0, 32],
            inflate_px: 0.25,
            is_overlay: true,
            mirror_uv: false,
            base_pitch_rad: 0.0,
        },
        ModelPartBox {
            bone: BoneId::LeftPants,
            pivot_px: [1.9, 12.0, 0.0],
            offset_px: [-2.0, -12.0, -2.0],
            size_px: [4.0, 12.0, 4.0],
            uv_origin: [0, 48],
            inflate_px: 0.25,
            is_overlay: true,
            mirror_uv: false,
            base_pitch_rad: 0.0,
        },
    ];

    EntityRig {
        kind,
        tex_width: 64,
        tex_height: 64,
        parts,
    }
}

fn build_skeleton_64x32() -> EntityRig {
    EntityRig {
        kind: EntityRigKind::Skeleton,
        tex_width: 64,
        tex_height: 32,
        parts: vec![
            ModelPartBox {
                bone: BoneId::Head,
                pivot_px: [0.0, 24.0, 0.0],
                offset_px: [-4.0, 0.0, -4.0],
                size_px: [8.0, 8.0, 8.0],
                uv_origin: [0, 0],
                inflate_px: 0.0,
                is_overlay: false,
                mirror_uv: false,
                base_pitch_rad: 0.0,
            },
            ModelPartBox {
                bone: BoneId::Hat,
                pivot_px: [0.0, 24.0, 0.0],
                offset_px: [-4.0, 0.0, -4.0],
                size_px: [8.0, 8.0, 8.0],
                uv_origin: [32, 0],
                inflate_px: 0.5,
                is_overlay: true,
                mirror_uv: false,
                base_pitch_rad: 0.0,
            },
            ModelPartBox {
                bone: BoneId::Body,
                pivot_px: [0.0, 24.0, 0.0],
                offset_px: [-4.0, -12.0, -2.0],
                size_px: [8.0, 12.0, 4.0],
                uv_origin: [16, 16],
                inflate_px: 0.0,
                is_overlay: false,
                mirror_uv: false,
                base_pitch_rad: 0.0,
            },
            ModelPartBox {
                bone: BoneId::RightArm,
                pivot_px: [-5.0, 22.0, 0.0],
                offset_px: [-1.0, -10.0, -1.0],
                size_px: [2.0, 12.0, 2.0],
                uv_origin: [40, 16],
                inflate_px: 0.0,
                is_overlay: false,
                mirror_uv: false,
                base_pitch_rad: 0.0,
            },
            ModelPartBox {
                bone: BoneId::LeftArm,
                pivot_px: [5.0, 22.0, 0.0],
                offset_px: [-1.0, -10.0, -1.0],
                size_px: [2.0, 12.0, 2.0],
                uv_origin: [40, 16],
                inflate_px: 0.0,
                is_overlay: false,
                mirror_uv: true,
                base_pitch_rad: 0.0,
            },
            ModelPartBox {
                bone: BoneId::RightLeg,
                pivot_px: [-2.0, 12.0, 0.0],
                offset_px: [-1.0, -12.0, -1.0],
                size_px: [2.0, 12.0, 2.0],
                uv_origin: [0, 16],
                inflate_px: 0.0,
                is_overlay: false,
                mirror_uv: false,
                base_pitch_rad: 0.0,
            },
            ModelPartBox {
                bone: BoneId::LeftLeg,
                pivot_px: [2.0, 12.0, 0.0],
                offset_px: [-1.0, -12.0, -1.0],
                size_px: [2.0, 12.0, 2.0],
                uv_origin: [0, 16],
                inflate_px: 0.0,
                is_overlay: false,
                mirror_uv: true,
                base_pitch_rad: 0.0,
            },
        ],
    }
}

fn build_piglin_64x64() -> EntityRig {
    EntityRig {
        kind: EntityRigKind::Piglin,
        tex_width: 64,
        tex_height: 64,
        parts: vec![
            // Wide Piglin head (10x8x8 px)
            ModelPartBox {
                bone: BoneId::Head,
                pivot_px: [0.0, 24.0, 0.0],
                offset_px: [-5.0, 0.0, -4.0],
                size_px: [10.0, 8.0, 8.0],
                uv_origin: [0, 0],
                inflate_px: 0.0,
                is_overlay: false,
                mirror_uv: false,
                base_pitch_rad: 0.0,
            },
            // 3D Piglin snout box (4x4x1 px protruding forward)
            ModelPartBox {
                bone: BoneId::Accessory,
                pivot_px: [0.0, 24.0, 0.0],
                offset_px: [-2.0, 0.0, 4.0],
                size_px: [4.0, 4.0, 1.0],
                uv_origin: [31, 1],
                inflate_px: 0.0,
                is_overlay: false,
                mirror_uv: false,
                base_pitch_rad: 0.0,
            },
            // Flapping fan-shaped Left Ear (1x5x4 px)
            ModelPartBox {
                bone: BoneId::LeftEar,
                pivot_px: [4.5, 30.0, 0.0],
                offset_px: [0.0, -5.0, -2.0],
                size_px: [1.0, 5.0, 4.0],
                uv_origin: [51, 6],
                inflate_px: 0.0,
                is_overlay: false,
                mirror_uv: false,
                base_pitch_rad: 0.0,
            },
            // Flapping fan-shaped Right Ear (1x5x4 px)
            ModelPartBox {
                bone: BoneId::RightEar,
                pivot_px: [-4.5, 30.0, 0.0],
                offset_px: [-1.0, -5.0, -2.0],
                size_px: [1.0, 5.0, 4.0],
                uv_origin: [39, 6],
                inflate_px: 0.0,
                is_overlay: false,
                mirror_uv: false,
                base_pitch_rad: 0.0,
            },
            // Torso + Jacket
            ModelPartBox {
                bone: BoneId::Body,
                pivot_px: [0.0, 24.0, 0.0],
                offset_px: [-4.0, -12.0, -2.0],
                size_px: [8.0, 12.0, 4.0],
                uv_origin: [16, 16],
                inflate_px: 0.0,
                is_overlay: false,
                mirror_uv: false,
                base_pitch_rad: 0.0,
            },
            ModelPartBox {
                bone: BoneId::Jacket,
                pivot_px: [0.0, 24.0, 0.0],
                offset_px: [-4.0, -12.0, -2.0],
                size_px: [8.0, 12.0, 4.0],
                uv_origin: [16, 32],
                inflate_px: 0.25,
                is_overlay: true,
                mirror_uv: false,
                base_pitch_rad: 0.0,
            },
            // Arms + Sleeves
            ModelPartBox {
                bone: BoneId::RightArm,
                pivot_px: [-5.0, 22.0, 0.0],
                offset_px: [-3.0, -10.0, -2.0],
                size_px: [4.0, 12.0, 4.0],
                uv_origin: [40, 16],
                inflate_px: 0.0,
                is_overlay: false,
                mirror_uv: false,
                base_pitch_rad: 0.0,
            },
            ModelPartBox {
                bone: BoneId::RightSleeve,
                pivot_px: [-5.0, 22.0, 0.0],
                offset_px: [-3.0, -10.0, -2.0],
                size_px: [4.0, 12.0, 4.0],
                uv_origin: [40, 32],
                inflate_px: 0.25,
                is_overlay: true,
                mirror_uv: false,
                base_pitch_rad: 0.0,
            },
            ModelPartBox {
                bone: BoneId::LeftArm,
                pivot_px: [5.0, 22.0, 0.0],
                offset_px: [-1.0, -10.0, -2.0],
                size_px: [4.0, 12.0, 4.0],
                uv_origin: [32, 48],
                inflate_px: 0.0,
                is_overlay: false,
                mirror_uv: false,
                base_pitch_rad: 0.0,
            },
            ModelPartBox {
                bone: BoneId::LeftSleeve,
                pivot_px: [5.0, 22.0, 0.0],
                offset_px: [-1.0, -10.0, -2.0],
                size_px: [4.0, 12.0, 4.0],
                uv_origin: [48, 48],
                inflate_px: 0.25,
                is_overlay: true,
                mirror_uv: false,
                base_pitch_rad: 0.0,
            },
            // Legs + Pants
            ModelPartBox {
                bone: BoneId::RightLeg,
                pivot_px: [-1.9, 12.0, 0.0],
                offset_px: [-2.0, -12.0, -2.0],
                size_px: [4.0, 12.0, 4.0],
                uv_origin: [0, 16],
                inflate_px: 0.0,
                is_overlay: false,
                mirror_uv: false,
                base_pitch_rad: 0.0,
            },
            ModelPartBox {
                bone: BoneId::RightPants,
                pivot_px: [-1.9, 12.0, 0.0],
                offset_px: [-2.0, -12.0, -2.0],
                size_px: [4.0, 12.0, 4.0],
                uv_origin: [0, 32],
                inflate_px: 0.25,
                is_overlay: true,
                mirror_uv: false,
                base_pitch_rad: 0.0,
            },
            ModelPartBox {
                bone: BoneId::LeftLeg,
                pivot_px: [1.9, 12.0, 0.0],
                offset_px: [-2.0, -12.0, -2.0],
                size_px: [4.0, 12.0, 4.0],
                uv_origin: [16, 48],
                inflate_px: 0.0,
                is_overlay: false,
                mirror_uv: false,
                base_pitch_rad: 0.0,
            },
            ModelPartBox {
                bone: BoneId::LeftPants,
                pivot_px: [1.9, 12.0, 0.0],
                offset_px: [-2.0, -12.0, -2.0],
                size_px: [4.0, 12.0, 4.0],
                uv_origin: [0, 48],
                inflate_px: 0.25,
                is_overlay: true,
                mirror_uv: false,
                base_pitch_rad: 0.0,
            },
        ],
    }
}

fn build_creeper_64x32() -> EntityRig {
    EntityRig {
        kind: EntityRigKind::Creeper,
        tex_width: 64,
        tex_height: 32,
        parts: vec![
            ModelPartBox {
                bone: BoneId::Head,
                pivot_px: [0.0, 18.0, 0.0],
                offset_px: [-4.0, 0.0, -4.0],
                size_px: [8.0, 8.0, 8.0],
                uv_origin: [0, 0],
                inflate_px: 0.0,
                is_overlay: false,
                mirror_uv: false,
                base_pitch_rad: 0.0,
            },
            ModelPartBox {
                bone: BoneId::Body,
                pivot_px: [0.0, 18.0, 0.0],
                offset_px: [-4.0, -12.0, -2.0],
                size_px: [8.0, 12.0, 4.0],
                uv_origin: [16, 16],
                inflate_px: 0.0,
                is_overlay: false,
                mirror_uv: false,
                base_pitch_rad: 0.0,
            },
            // Front-right leg
            ModelPartBox {
                bone: BoneId::RightArm,
                pivot_px: [-2.0, 6.0, 4.0],
                offset_px: [-2.0, -6.0, -2.0],
                size_px: [4.0, 6.0, 4.0],
                uv_origin: [0, 16],
                inflate_px: 0.0,
                is_overlay: false,
                mirror_uv: false,
                base_pitch_rad: 0.0,
            },
            // Front-left leg
            ModelPartBox {
                bone: BoneId::LeftArm,
                pivot_px: [2.0, 6.0, 4.0],
                offset_px: [-2.0, -6.0, -2.0],
                size_px: [4.0, 6.0, 4.0],
                uv_origin: [0, 16],
                inflate_px: 0.0,
                is_overlay: false,
                mirror_uv: true,
                base_pitch_rad: 0.0,
            },
            // Hind-right leg
            ModelPartBox {
                bone: BoneId::RightLeg,
                pivot_px: [-2.0, 6.0, -4.0],
                offset_px: [-2.0, -6.0, -2.0],
                size_px: [4.0, 6.0, 4.0],
                uv_origin: [0, 16],
                inflate_px: 0.0,
                is_overlay: false,
                mirror_uv: false,
                base_pitch_rad: 0.0,
            },
            // Hind-left leg
            ModelPartBox {
                bone: BoneId::LeftLeg,
                pivot_px: [2.0, 6.0, -4.0],
                offset_px: [-2.0, -6.0, -2.0],
                size_px: [4.0, 6.0, 4.0],
                uv_origin: [0, 16],
                inflate_px: 0.0,
                is_overlay: false,
                mirror_uv: true,
                base_pitch_rad: 0.0,
            },
        ],
    }
}

fn build_villager_64x64() -> EntityRig {
    EntityRig {
        kind: EntityRigKind::Villager,
        tex_width: 64,
        tex_height: 64,
        parts: vec![
            ModelPartBox {
                bone: BoneId::Head,
                pivot_px: [0.0, 24.0, 0.0],
                offset_px: [-4.0, 0.0, -4.0],
                size_px: [8.0, 10.0, 8.0],
                uv_origin: [0, 0],
                inflate_px: 0.0,
                is_overlay: false,
                mirror_uv: false,
                base_pitch_rad: 0.0,
            },
            ModelPartBox {
                bone: BoneId::Accessory,
                pivot_px: [0.0, 24.0, 0.0],
                offset_px: [-1.0, -1.0, 4.0],
                size_px: [2.0, 4.0, 2.0],
                uv_origin: [24, 0],
                inflate_px: 0.0,
                is_overlay: false,
                mirror_uv: false,
                base_pitch_rad: 0.0,
            },
            ModelPartBox {
                bone: BoneId::Body,
                pivot_px: [0.0, 24.0, 0.0],
                offset_px: [-4.0, -12.0, -3.0],
                size_px: [8.0, 12.0, 6.0],
                uv_origin: [16, 20],
                inflate_px: 0.0,
                is_overlay: false,
                mirror_uv: false,
                base_pitch_rad: 0.0,
            },
            ModelPartBox {
                bone: BoneId::Jacket,
                pivot_px: [0.0, 24.0, 0.0],
                offset_px: [-4.0, -18.0, -3.0],
                size_px: [8.0, 18.0, 6.0],
                uv_origin: [0, 38],
                inflate_px: 0.5,
                is_overlay: true,
                mirror_uv: false,
                base_pitch_rad: 0.0,
            },
            // Authentic Vanilla crossed arms folded across chest (-0.75 rad)
            ModelPartBox {
                bone: BoneId::RightArm,
                pivot_px: [0.0, 22.0, 0.0],
                offset_px: [-8.0, -6.0, -2.0],
                size_px: [4.0, 8.0, 4.0],
                uv_origin: [44, 22],
                inflate_px: 0.0,
                is_overlay: false,
                mirror_uv: false,
                base_pitch_rad: -0.75,
            },
            ModelPartBox {
                bone: BoneId::LeftArm,
                pivot_px: [0.0, 22.0, 0.0],
                offset_px: [4.0, -6.0, -2.0],
                size_px: [4.0, 8.0, 4.0],
                uv_origin: [44, 22],
                inflate_px: 0.0,
                is_overlay: false,
                mirror_uv: true,
                base_pitch_rad: -0.75,
            },
            ModelPartBox {
                bone: BoneId::Body,
                pivot_px: [0.0, 22.0, 0.0],
                offset_px: [-4.0, -6.0, -2.0],
                size_px: [8.0, 4.0, 4.0],
                uv_origin: [40, 38],
                inflate_px: 0.0,
                is_overlay: false,
                mirror_uv: false,
                base_pitch_rad: -0.75,
            },
            ModelPartBox {
                bone: BoneId::RightLeg,
                pivot_px: [-2.0, 12.0, 0.0],
                offset_px: [-2.0, -12.0, -2.0],
                size_px: [4.0, 12.0, 4.0],
                uv_origin: [0, 22],
                inflate_px: 0.0,
                is_overlay: false,
                mirror_uv: false,
                base_pitch_rad: 0.0,
            },
            ModelPartBox {
                bone: BoneId::LeftLeg,
                pivot_px: [2.0, 12.0, 0.0],
                offset_px: [-2.0, -12.0, -2.0],
                size_px: [4.0, 12.0, 4.0],
                uv_origin: [0, 22],
                inflate_px: 0.0,
                is_overlay: false,
                mirror_uv: true,
                base_pitch_rad: 0.0,
            },
        ],
    }
}

fn build_witch_64x128() -> EntityRig {
    let mut parts = build_villager_64x64().parts;
    // Nose wart (mole) sitting on the tip of the 2x4x2 nose
    parts.push(ModelPartBox {
        bone: BoneId::Accessory,
        pivot_px: [0.0, 24.0, 0.0],
        offset_px: [0.0, 1.0, 5.5],
        size_px: [1.0, 1.0, 1.0],
        uv_origin: [0, 0],
        inflate_px: 0.25,
        is_overlay: false,
        mirror_uv: false,
        base_pitch_rad: 0.0,
    });
    // Authentic 4-tier tapered & backward-tilted Witch Hat (64x128 UVs)
    parts.push(ModelPartBox {
        bone: BoneId::Hat,
        pivot_px: [0.0, 24.0, 0.0],
        offset_px: [-5.0, 8.0, -5.0],
        size_px: [10.0, 2.0, 10.0],
        uv_origin: [0, 64],
        inflate_px: 0.0,
        is_overlay: false,
        mirror_uv: false,
        base_pitch_rad: 0.0,
    });
    parts.push(ModelPartBox {
        bone: BoneId::Hat,
        pivot_px: [0.0, 24.0, 0.0],
        offset_px: [-3.5, 10.0, -3.75],
        size_px: [7.0, 4.0, 7.0],
        uv_origin: [0, 76],
        inflate_px: 0.0,
        is_overlay: false,
        mirror_uv: false,
        base_pitch_rad: -0.05,
    });
    parts.push(ModelPartBox {
        bone: BoneId::Hat,
        pivot_px: [0.0, 24.0, 0.0],
        offset_px: [-2.0, 14.0, -2.5],
        size_px: [4.0, 4.0, 4.0],
        uv_origin: [0, 87],
        inflate_px: 0.0,
        is_overlay: false,
        mirror_uv: false,
        base_pitch_rad: -0.10,
    });
    parts.push(ModelPartBox {
        bone: BoneId::Hat,
        pivot_px: [0.0, 24.0, 0.0],
        offset_px: [-0.5, 18.0, -1.25],
        size_px: [1.0, 2.0, 1.0],
        uv_origin: [0, 95],
        inflate_px: 0.25,
        is_overlay: false,
        mirror_uv: false,
        base_pitch_rad: -0.20,
    });
    EntityRig {
        kind: EntityRigKind::Witch,
        tex_width: 64,
        tex_height: 128,
        parts,
    }
}

fn build_illager_64x64() -> EntityRig {
    EntityRig {
        kind: EntityRigKind::Illager,
        tex_width: 64,
        tex_height: 64,
        parts: vec![
            ModelPartBox {
                bone: BoneId::Head,
                pivot_px: [0.0, 24.0, 0.0],
                offset_px: [-4.0, 0.0, -4.0],
                size_px: [8.0, 10.0, 8.0],
                uv_origin: [0, 0],
                inflate_px: 0.0,
                is_overlay: false,
                mirror_uv: false,
                base_pitch_rad: 0.0,
            },
            ModelPartBox {
                bone: BoneId::Accessory,
                pivot_px: [0.0, 24.0, 0.0],
                offset_px: [-1.0, -1.0, 4.0],
                size_px: [2.0, 4.0, 2.0],
                uv_origin: [24, 0],
                inflate_px: 0.0,
                is_overlay: false,
                mirror_uv: false,
                base_pitch_rad: 0.0,
            },
            ModelPartBox {
                bone: BoneId::Body,
                pivot_px: [0.0, 24.0, 0.0],
                offset_px: [-4.0, -12.0, -3.0],
                size_px: [8.0, 12.0, 6.0],
                uv_origin: [16, 20],
                inflate_px: 0.0,
                is_overlay: false,
                mirror_uv: false,
                base_pitch_rad: 0.0,
            },
            ModelPartBox {
                bone: BoneId::Jacket,
                pivot_px: [0.0, 24.0, 0.0],
                offset_px: [-4.0, -18.0, -3.0],
                size_px: [8.0, 18.0, 6.0],
                uv_origin: [0, 38],
                inflate_px: 0.5,
                is_overlay: true,
                mirror_uv: false,
                base_pitch_rad: 0.0,
            },
            // Articulated Illager arms (UV [40,46] 4x12x4) for crossbow, raised axe, or Evoker spellcasting
            ModelPartBox {
                bone: BoneId::RightArm,
                pivot_px: [-5.0, 22.0, 0.0],
                offset_px: [-3.0, -10.0, -2.0],
                size_px: [4.0, 12.0, 4.0],
                uv_origin: [40, 46],
                inflate_px: 0.0,
                is_overlay: false,
                mirror_uv: false,
                base_pitch_rad: 0.0,
            },
            ModelPartBox {
                bone: BoneId::LeftArm,
                pivot_px: [5.0, 22.0, 0.0],
                offset_px: [-1.0, -10.0, -2.0],
                size_px: [4.0, 12.0, 4.0],
                uv_origin: [40, 46],
                inflate_px: 0.0,
                is_overlay: false,
                mirror_uv: true,
                base_pitch_rad: 0.0,
            },
            ModelPartBox {
                bone: BoneId::RightLeg,
                pivot_px: [-2.0, 12.0, 0.0],
                offset_px: [-2.0, -12.0, -2.0],
                size_px: [4.0, 12.0, 4.0],
                uv_origin: [0, 22],
                inflate_px: 0.0,
                is_overlay: false,
                mirror_uv: false,
                base_pitch_rad: 0.0,
            },
            ModelPartBox {
                bone: BoneId::LeftLeg,
                pivot_px: [2.0, 12.0, 0.0],
                offset_px: [-2.0, -12.0, -2.0],
                size_px: [4.0, 12.0, 4.0],
                uv_origin: [0, 22],
                inflate_px: 0.0,
                is_overlay: false,
                mirror_uv: true,
                base_pitch_rad: 0.0,
            },
        ],
    }
}

fn build_ravager_128x128() -> EntityRig {
    EntityRig {
        kind: EntityRigKind::Ravager,
        tex_width: 128,
        tex_height: 128,
        parts: vec![
            // Armored upper torso (16x20x16 pitched horizontally) + lower hindquarters
            ModelPartBox {
                bone: BoneId::Body,
                pivot_px: [0.0, 23.0, 2.0],
                offset_px: [-8.0, -10.0, -7.0],
                size_px: [16.0, 20.0, 16.0],
                uv_origin: [0, 55],
                inflate_px: 0.0,
                is_overlay: false,
                mirror_uv: false,
                base_pitch_rad: FRAC_PI_2,
            },
            ModelPartBox {
                bone: BoneId::Body,
                pivot_px: [0.0, 23.0, -10.0],
                offset_px: [-7.0, -6.0, -7.0],
                size_px: [14.0, 6.0, 14.0],
                uv_origin: [0, 91],
                inflate_px: 0.0,
                is_overlay: false,
                mirror_uv: false,
                base_pitch_rad: FRAC_PI_2,
            },
            // Thick neck connecting chest to head
            ModelPartBox {
                bone: BoneId::Body,
                pivot_px: [0.0, 24.0, 10.0],
                offset_px: [-5.0, -4.0, -6.0],
                size_px: [10.0, 10.0, 14.0],
                uv_origin: [68, 73],
                inflate_px: 0.0,
                is_overlay: false,
                mirror_uv: false,
                base_pitch_rad: 0.0,
            },
            // Giant armored bull head (16x20x16) + nose + curved twin horns
            ModelPartBox {
                bone: BoneId::Head,
                pivot_px: [0.0, 26.0, 18.0],
                offset_px: [-8.0, -10.0, -4.0],
                size_px: [16.0, 16.0, 16.0],
                uv_origin: [0, 0],
                inflate_px: 0.0,
                is_overlay: false,
                mirror_uv: false,
                base_pitch_rad: 0.0,
            },
            ModelPartBox {
                bone: BoneId::Accessory,
                pivot_px: [0.0, 26.0, 18.0],
                offset_px: [-2.0, -9.0, 12.0],
                size_px: [4.0, 8.0, 4.0],
                uv_origin: [0, 0],
                inflate_px: 0.0,
                is_overlay: false,
                mirror_uv: false,
                base_pitch_rad: 0.0,
            },
            // Curved twin horns (UV [74,55] 2x14x4 pitched forward)
            ModelPartBox {
                bone: BoneId::Hat,
                pivot_px: [-9.0, 29.0, 22.0],
                offset_px: [-1.0, 0.0, -2.0],
                size_px: [2.0, 14.0, 4.0],
                uv_origin: [74, 55],
                inflate_px: 0.0,
                is_overlay: false,
                mirror_uv: false,
                base_pitch_rad: 1.05,
            },
            ModelPartBox {
                bone: BoneId::Hat,
                pivot_px: [9.0, 29.0, 22.0],
                offset_px: [-1.0, 0.0, -2.0],
                size_px: [2.0, 14.0, 4.0],
                uv_origin: [74, 55],
                inflate_px: 0.0,
                is_overlay: false,
                mirror_uv: true,
                base_pitch_rad: 1.05,
            },
            // Hinged biting lower jaw (UV [0,36] 16x3x16, animated via ear_flap_rad)
            ModelPartBox {
                bone: BoneId::LeftEar,
                pivot_px: [0.0, 16.0, 18.0],
                offset_px: [-8.0, -3.0, -3.0],
                size_px: [16.0, 3.0, 16.0],
                uv_origin: [0, 36],
                inflate_px: 0.0,
                is_overlay: false,
                mirror_uv: false,
                base_pitch_rad: 0.0,
            },
            // 4 heavy pillar legs (front [64,0] & back [96,0])
            ModelPartBox {
                bone: BoneId::RightArm,
                pivot_px: [-8.0, 20.0, 8.0],
                offset_px: [-4.0, -20.0, -4.0],
                size_px: [8.0, 20.0, 8.0],
                uv_origin: [64, 0],
                inflate_px: 0.0,
                is_overlay: false,
                mirror_uv: false,
                base_pitch_rad: 0.0,
            },
            ModelPartBox {
                bone: BoneId::LeftArm,
                pivot_px: [8.0, 20.0, 8.0],
                offset_px: [-4.0, -20.0, -4.0],
                size_px: [8.0, 20.0, 8.0],
                uv_origin: [64, 0],
                inflate_px: 0.0,
                is_overlay: false,
                mirror_uv: true,
                base_pitch_rad: 0.0,
            },
            ModelPartBox {
                bone: BoneId::RightLeg,
                pivot_px: [-8.0, 20.0, -10.0],
                offset_px: [-4.0, -20.0, -4.0],
                size_px: [8.0, 20.0, 8.0],
                uv_origin: [96, 0],
                inflate_px: 0.0,
                is_overlay: false,
                mirror_uv: false,
                base_pitch_rad: 0.0,
            },
            ModelPartBox {
                bone: BoneId::LeftLeg,
                pivot_px: [8.0, 20.0, -10.0],
                offset_px: [-4.0, -20.0, -4.0],
                size_px: [8.0, 20.0, 8.0],
                uv_origin: [96, 0],
                inflate_px: 0.0,
                is_overlay: false,
                mirror_uv: true,
                base_pitch_rad: 0.0,
            },
        ],
    }
}

fn build_quadruped_cow_64x32() -> EntityRig {
    EntityRig {
        kind: EntityRigKind::QuadrupedCow,
        tex_width: 64,
        tex_height: 32,
        parts: vec![
            ModelPartBox {
                bone: BoneId::Head,
                pivot_px: [0.0, 20.0, 8.0],
                offset_px: [-4.0, -4.0, 0.0],
                size_px: [8.0, 8.0, 6.0],
                uv_origin: [0, 0],
                inflate_px: 0.0,
                is_overlay: false,
                mirror_uv: false,
                base_pitch_rad: 0.0,
            },
            ModelPartBox {
                bone: BoneId::Body,
                pivot_px: [0.0, 17.0, 0.0],
                offset_px: [-6.0, -9.0, -5.0],
                size_px: [12.0, 18.0, 10.0],
                uv_origin: [18, 4],
                inflate_px: 0.0,
                is_overlay: false,
                mirror_uv: false,
                base_pitch_rad: FRAC_PI_2,
            },
            ModelPartBox {
                bone: BoneId::RightArm,
                pivot_px: [-4.0, 12.0, 6.0],
                offset_px: [-2.0, -12.0, -2.0],
                size_px: [4.0, 12.0, 4.0],
                uv_origin: [0, 16],
                inflate_px: 0.0,
                is_overlay: false,
                mirror_uv: false,
                base_pitch_rad: 0.0,
            },
            ModelPartBox {
                bone: BoneId::LeftArm,
                pivot_px: [4.0, 12.0, 6.0],
                offset_px: [-2.0, -12.0, -2.0],
                size_px: [4.0, 12.0, 4.0],
                uv_origin: [0, 16],
                inflate_px: 0.0,
                is_overlay: false,
                mirror_uv: true,
                base_pitch_rad: 0.0,
            },
            ModelPartBox {
                bone: BoneId::RightLeg,
                pivot_px: [-4.0, 12.0, -7.0],
                offset_px: [-2.0, -12.0, -2.0],
                size_px: [4.0, 12.0, 4.0],
                uv_origin: [0, 16],
                inflate_px: 0.0,
                is_overlay: false,
                mirror_uv: false,
                base_pitch_rad: 0.0,
            },
            ModelPartBox {
                bone: BoneId::LeftLeg,
                pivot_px: [4.0, 12.0, -7.0],
                offset_px: [-2.0, -12.0, -2.0],
                size_px: [4.0, 12.0, 4.0],
                uv_origin: [0, 16],
                inflate_px: 0.0,
                is_overlay: false,
                mirror_uv: true,
                base_pitch_rad: 0.0,
            },
        ],
    }
}

fn build_quadruped_pig_64x32() -> EntityRig {
    EntityRig {
        kind: EntityRigKind::QuadrupedPig,
        tex_width: 64,
        tex_height: 32,
        parts: vec![
            ModelPartBox {
                bone: BoneId::Head,
                pivot_px: [0.0, 12.0, 6.0],
                offset_px: [-4.0, -4.0, 0.0],
                size_px: [8.0, 8.0, 8.0],
                uv_origin: [0, 0],
                inflate_px: 0.0,
                is_overlay: false,
                mirror_uv: false,
                base_pitch_rad: 0.0,
            },
            ModelPartBox {
                bone: BoneId::Accessory,
                pivot_px: [0.0, 12.0, 6.0],
                offset_px: [-2.0, -3.0, 8.0],
                size_px: [4.0, 3.0, 1.0],
                uv_origin: [16, 16],
                inflate_px: 0.0,
                is_overlay: false,
                mirror_uv: false,
                base_pitch_rad: 0.0,
            },
            ModelPartBox {
                bone: BoneId::Body,
                pivot_px: [0.0, 10.0, 0.0],
                offset_px: [-5.0, -8.0, -4.0],
                size_px: [10.0, 16.0, 8.0],
                uv_origin: [28, 8],
                inflate_px: 0.0,
                is_overlay: false,
                mirror_uv: false,
                base_pitch_rad: FRAC_PI_2,
            },
            ModelPartBox {
                bone: BoneId::RightArm,
                pivot_px: [-3.0, 6.0, 5.0],
                offset_px: [-2.0, -6.0, -2.0],
                size_px: [4.0, 6.0, 4.0],
                uv_origin: [0, 16],
                inflate_px: 0.0,
                is_overlay: false,
                mirror_uv: false,
                base_pitch_rad: 0.0,
            },
            ModelPartBox {
                bone: BoneId::LeftArm,
                pivot_px: [3.0, 6.0, 5.0],
                offset_px: [-2.0, -6.0, -2.0],
                size_px: [4.0, 6.0, 4.0],
                uv_origin: [0, 16],
                inflate_px: 0.0,
                is_overlay: false,
                mirror_uv: true,
                base_pitch_rad: 0.0,
            },
            ModelPartBox {
                bone: BoneId::RightLeg,
                pivot_px: [-3.0, 6.0, -7.0],
                offset_px: [-2.0, -6.0, -2.0],
                size_px: [4.0, 6.0, 4.0],
                uv_origin: [0, 16],
                inflate_px: 0.0,
                is_overlay: false,
                mirror_uv: false,
                base_pitch_rad: 0.0,
            },
            ModelPartBox {
                bone: BoneId::LeftLeg,
                pivot_px: [3.0, 6.0, -7.0],
                offset_px: [-2.0, -6.0, -2.0],
                size_px: [4.0, 6.0, 4.0],
                uv_origin: [0, 16],
                inflate_px: 0.0,
                is_overlay: false,
                mirror_uv: true,
                base_pitch_rad: 0.0,
            },
        ],
    }
}

fn build_quadruped_sheep_64x32() -> EntityRig {
    EntityRig {
        kind: EntityRigKind::QuadrupedSheep,
        tex_width: 64,
        tex_height: 32,
        parts: vec![
            ModelPartBox {
                bone: BoneId::Head,
                pivot_px: [0.0, 18.0, 8.0],
                offset_px: [-3.0, -4.0, 0.0],
                size_px: [6.0, 6.0, 8.0],
                uv_origin: [0, 0],
                inflate_px: 0.0,
                is_overlay: false,
                mirror_uv: false,
                base_pitch_rad: 0.0,
            },
            ModelPartBox {
                bone: BoneId::Body,
                pivot_px: [0.0, 15.0, 0.0],
                offset_px: [-4.0, -8.0, -3.0],
                size_px: [8.0, 16.0, 6.0],
                uv_origin: [28, 8],
                inflate_px: 0.0,
                is_overlay: false,
                mirror_uv: false,
                base_pitch_rad: FRAC_PI_2,
            },
            ModelPartBox {
                bone: BoneId::Jacket,
                pivot_px: [0.0, 15.0, 0.0],
                offset_px: [-4.0, -8.0, -3.0],
                size_px: [8.0, 16.0, 6.0],
                uv_origin: [28, 8],
                inflate_px: 1.75,
                is_overlay: true,
                mirror_uv: false,
                base_pitch_rad: FRAC_PI_2,
            },
            ModelPartBox {
                bone: BoneId::RightArm,
                pivot_px: [-3.0, 12.0, 5.0],
                offset_px: [-2.0, -12.0, -2.0],
                size_px: [4.0, 12.0, 4.0],
                uv_origin: [0, 16],
                inflate_px: 0.0,
                is_overlay: false,
                mirror_uv: false,
                base_pitch_rad: 0.0,
            },
            ModelPartBox {
                bone: BoneId::LeftArm,
                pivot_px: [3.0, 12.0, 5.0],
                offset_px: [-2.0, -12.0, -2.0],
                size_px: [4.0, 12.0, 4.0],
                uv_origin: [0, 16],
                inflate_px: 0.0,
                is_overlay: false,
                mirror_uv: true,
                base_pitch_rad: 0.0,
            },
            ModelPartBox {
                bone: BoneId::RightLeg,
                pivot_px: [-3.0, 12.0, -7.0],
                offset_px: [-2.0, -12.0, -2.0],
                size_px: [4.0, 12.0, 4.0],
                uv_origin: [0, 16],
                inflate_px: 0.0,
                is_overlay: false,
                mirror_uv: false,
                base_pitch_rad: 0.0,
            },
            ModelPartBox {
                bone: BoneId::LeftLeg,
                pivot_px: [3.0, 12.0, -7.0],
                offset_px: [-2.0, -12.0, -2.0],
                size_px: [4.0, 12.0, 4.0],
                uv_origin: [0, 16],
                inflate_px: 0.0,
                is_overlay: false,
                mirror_uv: true,
                base_pitch_rad: 0.0,
            },
        ],
    }
}

#[inline]
fn clean_f32(v: f32) -> f32 {
    if v.is_finite() { v } else { 0.0 }
}

/// Rotate a 3D vector by `(pitch_x, yaw_y)` in radians (X rotation then Y rotation).
#[inline]
fn rotate_xy(v: [f32; 3], pitch_x: f32, yaw_y: f32) -> [f32; 3] {
    let (sx, cx) = pitch_x.sin_cos();
    let y1 = v[1] * cx - v[2] * sx;
    let z1 = v[1] * sx + v[2] * cx;
    let x1 = v[0];

    let (sy, cy) = yaw_y.sin_cos();
    let x2 = x1 * cy + z1 * sy;
    let z2 = -x1 * sy + z1 * cy;
    [x2, y1, z2]
}

#[inline]
fn rotate_z(v: [f32; 3], roll_z: f32) -> [f32; 3] {
    let (sz, cz) = roll_z.sin_cos();
    [v[0] * cz - v[1] * sz, v[0] * sz + v[1] * cz, v[2]]
}

#[inline]
fn rotate_y(v: [f32; 3], yaw_y: f32) -> [f32; 3] {
    let (sy, cy) = yaw_y.sin_cos();
    [v[0] * cy + v[2] * sy, v[1], -v[0] * sy + v[2] * cy]
}

#[inline]
fn normalize3(v: [f32; 3]) -> [f32; 3] {
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if len > 1e-6 {
        [v[0] / len, v[1] / len, v[2] / len]
    } else {
        [0.0, 1.0, 0.0]
    }
}

#[inline]
fn bone_transform(kind: EntityRigKind, bone: BoneId, pose: &RigPose) -> ([f32; 3], f32, f32) {
    let head_yaw = clean_f32(pose.head_yaw_rad).clamp(-PI, PI);
    let head_pitch = clean_f32(pose.head_pitch_rad).clamp(-FRAC_PI_2, FRAC_PI_2);
    let left_leg = clean_f32(pose.left_leg_pitch);
    let right_leg = clean_f32(pose.right_leg_pitch);
    let left_arm = clean_f32(pose.left_arm_pitch);
    let right_arm = clean_f32(pose.right_arm_pitch);
    let crouch = clean_f32(pose.crouch_blend).clamp(0.0, 1.0);
    let swing = clean_f32(pose.swing_progress).clamp(0.0, 1.0);

    let is_humanoid = matches!(
        kind,
        EntityRigKind::PlayerClassic
            | EntityRigKind::PlayerSlim
            | EntityRigKind::Zombie
            | EntityRigKind::Skeleton
            | EntityRigKind::Piglin
            | EntityRigKind::Villager
            | EntityRigKind::Witch
            | EntityRigKind::Illager
    );
    let zombie_arm_bias = if matches!(kind, EntityRigKind::Zombie) {
        -FRAC_PI_2 * 0.92
    } else {
        0.0
    };
    let swing_arc = -(swing.sqrt() * PI).sin() * 1.25;

    let (crouch_dy, crouch_torso_pitch, crouch_hip_dz) = if is_humanoid {
        (-2.0 * crouch, 0.5 * crouch, -4.0 * crouch)
    } else {
        (0.0, 0.0, 0.0)
    };

    if kind == EntityRigKind::Ravager && bone == BoneId::LeftEar {
        // Ravager hinged lower jaw opens downward by `ear_flap_rad`
        return (
            [0.0, 0.0, 0.0],
            head_pitch + clean_f32(pose.ear_flap_rad).clamp(0.0, 0.65),
            head_yaw,
        );
    }
    if kind == EntityRigKind::Wolf && bone == BoneId::LeftEar {
        // Wolf tail angle reflects health (raised high when full HP, drooping when injured)
        return (
            [0.0, 0.0, 0.0],
            clean_f32(pose.ear_flap_rad).clamp(0.15, 1.55),
            0.0,
        );
    }
    if kind == EntityRigKind::Chicken && matches!(bone, BoneId::LeftEar | BoneId::RightEar) {
        return ([0.0, 0.0, 0.0], 0.0, 0.0);
    }
    if kind == EntityRigKind::Enderman {
        let angry = clean_f32(pose.ear_flap_rad).clamp(0.0, 1.0);
        if bone == BoneId::Head {
            // Provoked Enderman raises its skull +5px and jitters while jaw (`Hat`) stays down
            return ([0.0, 5.0 * angry, 0.0], head_pitch, head_yaw);
        }
        if bone == BoneId::Hat {
            return ([0.0, 0.0, 0.0], head_pitch, head_yaw);
        }
    }
    if kind == EntityRigKind::CopperGolem && bone == BoneId::LeftEar {
        // Copper Golem head-top lightning rod spins around Y with `ear_flap_rad`
        return (
            [0.0, 0.0, 0.0],
            head_pitch,
            head_yaw + clean_f32(pose.ear_flap_rad),
        );
    }
    if matches!(kind, EntityRigKind::Villager | EntityRigKind::Witch)
        && matches!(bone, BoneId::RightArm | BoneId::LeftArm)
    {
        // Crossed Villager/Witch arms stay folded across the chest
        return ([0.0, crouch_dy, 0.0], -0.4 * crouch, 0.0);
    }

    match bone.parent_bone() {
        BoneId::Head => ([0.0, crouch_dy, 0.0], head_pitch, head_yaw),
        BoneId::Body => ([0.0, crouch_dy, 0.0], crouch_torso_pitch, 0.0),
        BoneId::RightArm => (
            [0.0, crouch_dy, 0.0],
            right_arm + zombie_arm_bias + swing_arc - 0.4 * crouch,
            0.0,
        ),
        BoneId::LeftArm => (
            [0.0, crouch_dy, 0.0],
            left_arm + zombie_arm_bias - 0.4 * crouch,
            0.0,
        ),
        BoneId::RightLeg => ([0.0, 0.0, crouch_hip_dz], right_leg, 0.0),
        BoneId::LeftLeg => ([0.0, 0.0, crouch_hip_dz], left_leg, 0.0),
        _ => ([0.0, 0.0, 0.0], 0.0, 0.0),
    }
}

/// Evaluate an [`EntityRig`] under `pose` into entity-local [`RigQuad`] faces.
pub fn evaluate_rig_quads(rig: &EntityRig, pose: &RigPose) -> Vec<RigQuad> {
    let mut quads = Vec::with_capacity(rig.parts.len() * 6);
    let tw = (rig.tex_width.max(1)) as f32;
    let th = (rig.tex_height.max(1)) as f32;
    let body_yaw = clean_f32(pose.body_yaw_rad);

    for part in &rig.parts {
        let (dx, dy, dz) = (part.size_px[0], part.size_px[1], part.size_px[2]);
        let inf = part.inflate_px;
        let x0 = part.offset_px[0] - inf;
        let y0 = part.offset_px[1] - inf;
        let z0 = part.offset_px[2] - inf;
        let x1 = part.offset_px[0] + dx + inf;
        let y1 = part.offset_px[1] + dy + inf;
        let z1 = part.offset_px[2] + dz + inf;

        let (mut pivot_delta_px, mut pose_pitch_x, mut yaw_y) =
            bone_transform(rig.kind, part.bone, pose);
        let mut pitch_x = pose_pitch_x + clean_f32(part.base_pitch_rad);
        let mut ear_roll = if rig.kind == EntityRigKind::Piglin {
            match part.bone {
                BoneId::LeftEar => -0.52 - clean_f32(pose.ear_flap_rad),
                BoneId::RightEar => 0.52 + clean_f32(pose.ear_flap_rad),
                _ => 0.0,
            }
        } else if rig.kind == EntityRigKind::Chicken {
            match part.bone {
                BoneId::LeftEar => clean_f32(pose.ear_flap_rad).clamp(0.0, 1.45),
                BoneId::RightEar => -clean_f32(pose.ear_flap_rad).clamp(0.0, 1.45),
                _ => 0.0,
            }
        } else {
            0.0
        };

        // W28: Specialized per-part kinematics for Spider legs, MagmaCube 8-slice spring, Ghast tentacles, Blaze 12 rods
        if rig.kind == EntityRigKind::Spider
            && matches!(
                part.bone,
                BoneId::RightArm | BoneId::LeftArm | BoneId::RightLeg | BoneId::LeftLeg
            )
        {
            let is_right = part.pivot_px[0] < 0.0;
            let fan_yaw = match part.pivot_px[2] as i32 {
                2 => 0.785_f32,
                1 => 0.39_f32,
                0 => -0.39_f32,
                _ => -0.785_f32,
            };
            let stride = match part.bone {
                BoneId::RightArm | BoneId::LeftLeg => clean_f32(pose.left_leg_pitch),
                _ => clean_f32(pose.right_leg_pitch),
            };
            pitch_x = 0.0;
            yaw_y = if is_right {
                -fan_yaw + stride * 0.45
            } else {
                fan_yaw - stride * 0.45
            };
            let lift = stride.abs() * 0.26;
            ear_roll = if is_right {
                0.785 - lift
            } else {
                -0.785 + lift
            };
        } else if rig.kind == EntityRigKind::MagmaCube && part.bone == BoneId::Body {
            // 8 horizontal slices separate vertically like a spring during jump (`ear_flap_rad` in 0..1)
            let spring = clean_f32(pose.ear_flap_rad).clamp(0.0, 1.2);
            pivot_delta_px[1] += part.pivot_px[1] * spring * 1.15;
        } else if rig.kind == EntityRigKind::Ghast
            && matches!(part.bone, BoneId::RightLeg | BoneId::LeftLeg)
        {
            let phase =
                clean_f32(pose.ear_flap_rad) + part.pivot_px[0] * 0.35 + part.pivot_px[2] * 0.55;
            pitch_x = 0.20 + phase.sin() * 0.24;
            yaw_y = 0.0;
        } else if rig.kind == EntityRigKind::Blaze && part.bone == BoneId::Body {
            // 3 tiers x 4 orbiting rising/falling Blaze Rods
            let t = clean_f32(pose.ear_flap_rad);
            let rod_idx = part.pivot_px[0];
            let tier_y = part.pivot_px[1];
            let (radius, speed, y_amp) = if tier_y > 19.0 {
                (9.0_f32, 1.0_f32, 2.0_f32)
            } else if tier_y > 12.0 {
                (7.0_f32, -0.70_f32, 2.0_f32)
            } else {
                (5.0_f32, 0.47_f32, 1.6_f32)
            };
            let angle = t * speed + rod_idx * FRAC_PI_2;
            pivot_delta_px[0] = angle.cos() * radius - part.pivot_px[0];
            pivot_delta_px[1] = (t * 1.3 + rod_idx * 1.5 + tier_y * 0.2).cos() * y_amp;
            pivot_delta_px[2] = angle.sin() * radius;
            pitch_x = 0.0;
            yaw_y = -angle;
        }
        let _ = &mut pose_pitch_x;
        let is_head_group = part.bone.parent_bone() == BoneId::Head;
        let part_scale = if pose.baby {
            if is_head_group { 0.75 } else { 0.50 }
        } else {
            1.0
        };
        let uniform_scale = if pose.scale > 0.05 && pose.scale.is_finite() {
            pose.scale
        } else {
            1.0
        };
        let pivot = if pose.baby && is_head_group {
            [
                (part.pivot_px[0] + pivot_delta_px[0]) * 0.75,
                12.0 + (part.pivot_px[1] - 24.0 + pivot_delta_px[1]) * 0.75,
                (part.pivot_px[2] + pivot_delta_px[2]) * 0.75,
            ]
        } else if pose.baby {
            [
                (part.pivot_px[0] + pivot_delta_px[0]) * 0.50,
                (part.pivot_px[1] + pivot_delta_px[1]) * 0.50,
                (part.pivot_px[2] + pivot_delta_px[2]) * 0.50,
            ]
        } else {
            [
                part.pivot_px[0] + pivot_delta_px[0],
                part.pivot_px[1] + pivot_delta_px[1],
                part.pivot_px[2] + pivot_delta_px[2],
            ]
        };

        let u = part.uv_origin[0] as f32;
        let v = part.uv_origin[1] as f32;

        // Vanilla box-net UV rectangles (u0, v0, u1, v1) in pixel coordinates, clamped to texture bounds.
        let uv_rect = |pu0: f32, pv0: f32, pu1: f32, pv1: f32| -> [[f32; 2]; 4] {
            let (a, b) = if part.mirror_uv {
                (pu1, pu0)
            } else {
                (pu0, pu1)
            };
            let u0 = (a / tw).clamp(0.0, 1.0);
            let u1 = (b / tw).clamp(0.0, 1.0);
            let v0 = (pv0 / th).clamp(0.0, 1.0);
            let v1 = (pv1 / th).clamp(0.0, 1.0);
            [[u0, v1], [u1, v1], [u1, v0], [u0, v0]]
        };

        // 6 faces: local corners in CCW outward order + outward normal + Vanilla box-net UV
        let faces: [([[f32; 3]; 4], [f32; 3], [[f32; 2]; 4]); 6] = [
            // Front (+Z)
            (
                [[x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1]],
                [0.0, 0.0, 1.0],
                uv_rect(u + dz, v + dz, u + dz + dx, v + dz + dy),
            ),
            // Back (-Z)
            (
                [[x1, y0, z0], [x0, y0, z0], [x0, y1, z0], [x1, y1, z0]],
                [0.0, 0.0, -1.0],
                uv_rect(u + dz + dx + dz, v + dz, u + dz + dx + dz + dx, v + dz + dy),
            ),
            // Left (+X)
            (
                [[x1, y0, z1], [x1, y0, z0], [x1, y1, z0], [x1, y1, z1]],
                [1.0, 0.0, 0.0],
                uv_rect(u + dz + dx, v + dz, u + dz + dx + dz, v + dz + dy),
            ),
            // Right (-X)
            (
                [[x0, y0, z0], [x0, y0, z1], [x0, y1, z1], [x0, y1, z0]],
                [-1.0, 0.0, 0.0],
                uv_rect(u, v + dz, u + dz, v + dz + dy),
            ),
            // Top (+Y)
            (
                [[x0, y1, z1], [x1, y1, z1], [x1, y1, z0], [x0, y1, z0]],
                [0.0, 1.0, 0.0],
                uv_rect(u + dz, v, u + dz + dx, v + dz),
            ),
            // Bottom (-Y)
            (
                [[x0, y0, z0], [x1, y0, z0], [x1, y0, z1], [x0, y0, z1]],
                [0.0, -1.0, 0.0],
                uv_rect(u + dz + dx, v, u + dz + dx + dx, v + dz),
            ),
        ];

        for (corners, raw_normal, uvs) in faces {
            let mut positions = [[0.0f32; 3]; 4];
            let eff_scale = PX_TO_BLOCK * uniform_scale;
            for (i, c) in corners.iter().enumerate() {
                let c_scaled = [c[0] * part_scale, c[1] * part_scale, c[2] * part_scale];
                let c_ear = if ear_roll != 0.0 {
                    rotate_z(c_scaled, ear_roll)
                } else {
                    c_scaled
                };
                let r = rotate_xy(c_ear, pitch_x, yaw_y);
                let entity_px = [r[0] + pivot[0], r[1] + pivot[1], r[2] + pivot[2]];
                let final_px = rotate_y(entity_px, body_yaw);
                positions[i] = [
                    final_px[0] * eff_scale,
                    final_px[1] * eff_scale,
                    final_px[2] * eff_scale,
                ];
            }
            let n_ear = if ear_roll != 0.0 {
                rotate_z(raw_normal, ear_roll)
            } else {
                raw_normal
            };
            let n_bone = rotate_xy(n_ear, pitch_x, yaw_y);
            let normal = normalize3(rotate_y(n_bone, body_yaw));
            quads.push(RigQuad {
                positions,
                normal,
                uvs,
                bone: part.bone,
                is_overlay: part.is_overlay,
            });
        }
    }

    quads
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn player_classic_and_slim_have_12_dual_layer_parts_and_valid_uvs() {
        for kind in [EntityRigKind::PlayerClassic, EntityRigKind::PlayerSlim] {
            let rig = EntityRig::preset(kind);
            assert_eq!(rig.tex_width, 64);
            assert_eq!(rig.tex_height, 64);
            assert_eq!(rig.parts.len(), 12);
            assert_eq!(rig.parts.iter().filter(|p| p.is_overlay).count(), 6);

            let right_arm = rig
                .parts
                .iter()
                .find(|p| p.bone == BoneId::RightArm)
                .unwrap();
            let expected_w = if kind == EntityRigKind::PlayerSlim {
                3.0
            } else {
                4.0
            };
            assert_eq!(right_arm.size_px[0], expected_w);

            let quads = rig.evaluate_quads(&RigPose::default());
            assert_eq!(quads.len(), 72);
            for q in &quads {
                for uv in &q.uvs {
                    assert!(
                        (0.0..=1.0).contains(&uv[0]) && (0.0..=1.0).contains(&uv[1]),
                        "UV out of range: {uv:?}"
                    );
                }
                let nlen = (q.normal[0].powi(2) + q.normal[1].powi(2) + q.normal[2].powi(2)).sqrt();
                assert!((nlen - 1.0).abs() < 1e-4);
            }
        }
    }

    #[test]
    fn limb_rotation_pivots_and_crouch_offset_behave_accurately() {
        let rig = EntityRig::preset(EntityRigKind::PlayerClassic);
        let stand = rig.evaluate_quads(&RigPose::default());
        let crouch = rig.evaluate_quads(&RigPose {
            crouch_blend: 1.0,
            ..RigPose::default()
        });

        let max_y = |qs: &[RigQuad], bone: BoneId| -> f32 {
            qs.iter()
                .filter(|q| q.bone == bone)
                .flat_map(|q| q.positions.iter().map(|p| p[1]))
                .fold(f32::NEG_INFINITY, f32::max)
        };

        // Standing head top is 32 px = 2.0 blocks; full crouch lowers head by 2 px = 0.125 blocks
        assert!((max_y(&stand, BoneId::Head) - 2.0).abs() < 1e-4);
        assert!((max_y(&crouch, BoneId::Head) - 1.875).abs() < 1e-4);

        // Right-handed +X rotation: -PI/2 pitches the hanging foot forward (+Z) around hip y = 0.75 blocks
        let kicked_fwd = rig.evaluate_quads(&RigPose {
            right_leg_pitch: -FRAC_PI_2,
            ..RigPose::default()
        });
        let leg_max_z = kicked_fwd
            .iter()
            .filter(|q| q.bone == BoneId::RightLeg)
            .flat_map(|q| q.positions.iter().map(|p| p[2]))
            .fold(f32::NEG_INFINITY, f32::max);
        assert!(
            leg_max_z > 0.6,
            "expected leg to swing into +Z, got {leg_max_z}"
        );

        // And +PI/2 pitches the hanging foot backward (-Z)
        let kicked_back = rig.evaluate_quads(&RigPose {
            right_leg_pitch: FRAC_PI_2,
            ..RigPose::default()
        });
        let leg_min_z = kicked_back
            .iter()
            .filter(|q| q.bone == BoneId::RightLeg)
            .flat_map(|q| q.positions.iter().map(|p| p[2]))
            .fold(f32::INFINITY, f32::min);
        assert!(
            leg_min_z < -0.6,
            "expected leg to swing into -Z, got {leg_min_z}"
        );
    }

    #[test]
    fn all_mob_presets_generate_finite_geometry_even_with_nan_pose() {
        let all_kinds = [
            EntityRigKind::PlayerClassic,
            EntityRigKind::PlayerSlim,
            EntityRigKind::Zombie,
            EntityRigKind::Skeleton,
            EntityRigKind::Creeper,
            EntityRigKind::Piglin,
            EntityRigKind::Villager,
            EntityRigKind::Witch,
            EntityRigKind::Illager,
            EntityRigKind::Ravager,
            EntityRigKind::QuadrupedCow,
            EntityRigKind::QuadrupedPig,
            EntityRigKind::QuadrupedSheep,
            EntityRigKind::Chicken,
            EntityRigKind::Wolf,
            EntityRigKind::Cat,
            EntityRigKind::Fox,
            EntityRigKind::Panda,
            EntityRigKind::Rabbit,
            EntityRigKind::Horse,
            EntityRigKind::Spider,
            EntityRigKind::Enderman,
            EntityRigKind::Slime,
            EntityRigKind::MagmaCube,
            EntityRigKind::IronGolem,
            EntityRigKind::CopperGolem,
            EntityRigKind::Ghast,
            EntityRigKind::Blaze,
        ];
        let bad_pose = RigPose {
            head_yaw_rad: f32::NAN,
            head_pitch_rad: f32::INFINITY,
            left_leg_pitch: f32::NEG_INFINITY,
            right_leg_pitch: 0.4,
            left_arm_pitch: -0.3,
            right_arm_pitch: f32::NAN,
            crouch_blend: 1.5,
            swing_progress: 0.5,
            body_yaw_rad: f32::NAN,
            ear_flap_rad: f32::NAN,
            baby: false,
            scale: f32::NAN,
        };
        for kind in all_kinds {
            let rig = EntityRig::preset(kind);
            for p in &rig.parts {
                let u_max = p.uv_origin[0] as f32 + 2.0 * p.size_px[2] + 2.0 * p.size_px[0];
                let v_max = p.uv_origin[1] as f32 + p.size_px[2] + p.size_px[1];
                assert!(
                    u_max <= rig.tex_width as f32 && v_max <= rig.tex_height as f32,
                    "raw UV box net out of bounds in {kind:?} {:?}: ({u_max}, {v_max}) > ({}, {})",
                    p.bone,
                    rig.tex_width,
                    rig.tex_height
                );
            }
            let quads = rig.evaluate_quads(&bad_pose);
            assert!(!quads.is_empty());
            for q in &quads {
                for p in &q.positions {
                    assert!(
                        p.iter().all(|c| c.is_finite()),
                        "non-finite pos in {kind:?}"
                    );
                }
                assert!(
                    q.normal.iter().all(|c| c.is_finite()),
                    "non-finite normal in {kind:?}"
                );
                for uv in &q.uvs {
                    assert!(
                        uv[0].is_finite()
                            && uv[1].is_finite()
                            && (0.0..=1.0).contains(&uv[0])
                            && (0.0..=1.0).contains(&uv[1]),
                        "invalid uv in {kind:?}: {uv:?}"
                    );
                }
            }
        }
    }
}
