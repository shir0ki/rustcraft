//! Pure-CPU 3D entity vertex and render-descriptor types shared by entity meshing and the GPU renderer.

use bytemuck::{Pod, Zeroable};

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
pub struct EntityVertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub color: [f32; 3],
    pub uv: [f32; 2],
    pub tex_mode: u32,
    pub tex_id: u32,
}

impl EntityVertex {
    /// Pack `(sky_light 0..15, block_light 0..15, hurt_flash 0..1)` into `tex_mode` high bits:
    /// - bits 0..3: `base_mode`
    /// - bit 4 (`0x10`): `enchanted`
    /// - bit 5 (`0x20`): `emissive_overlay`
    /// - bit 6 (`0x40`): `has_custom_light`
    /// - bits 8..11: `sky_light` (0..=15)
    /// - bits 12..15: `block_light` (0..=15)
    /// - bits 16..23: `hurt_flash_u8` (0..=255)
    #[inline]
    pub fn apply_light_and_hurt(&mut self, sky_light: u8, block_light: u8, hurt_flash: f32) {
        let sky = (sky_light.min(15) as u32) << 8;
        let blk = (block_light.min(15) as u32) << 12;
        let hurt = ((hurt_flash.clamp(0.0, 1.0) * 255.0).round() as u32) << 16;
        self.tex_mode = (self.tex_mode & 0xBF) | 0x40 | sky | blk | hurt;
    }
}

#[derive(Copy, Clone, Debug)]
pub struct EntityRenderInfo {
    pub pos: [f32; 3],
    pub yaw: f32,
    pub head_yaw: f32,
    pub head_pitch: f32,
    pub walk_phase: f32,
    pub limb_swing_amount: f32,
    pub entity_type: i32,
    pub hurt_flash: f32,
    pub death_progress: f32,
    pub swell: f32,
    pub metadata_flags: u8,
    pub equipment: [i32; 6],
    pub sky_light: u8,
    pub block_light: u8,
    pub ground_y: Option<f32>,
    pub shadow_radius: f32,
    /// Deterministic UUID/entity hash for selecting default player skins & mob weapon variants.
    pub skin_seed: u64,
    /// True for baby humanoid mobs (0.75x head + 0.5x body/limbs).
    pub is_baby: bool,
    /// Player / entity 16-byte Mojang UUID (all-zero when unavailable).
    pub uuid: [u8; 16],
    /// Custom Mojang skin slim model flag (`Some(true)` = 3px Alex arms, `Some(false)` = 4px Steve arms).
    pub custom_skin_slim: Option<bool>,
    /// True when the player has a loaded or equipped Mojang cape.
    pub has_cape: bool,
    /// Horizontal movement speed (blocks/s) driving cape billow.
    pub speed_xz: f32,
    /// Vertical velocity (blocks/s) driving cape upward lift during falls.
    pub vel_y: f32,
    /// Item frame 8-way rotation (`0..=7`, angle = `rotation * 45°`).
    pub frame_rotation: u8,
    /// Resolved atlas tile index for mounted item inside an item frame (`0` = empty).
    pub frame_item_tile: u32,
    /// True when the mounted item inside an item frame is a filled map (renders full 16×16 borderless wall tile).
    pub frame_item_is_map: bool,
    /// True when the mounted item inside an item frame is a 3D block.
    pub frame_item_is_block: bool,
    /// True when the mounted item inside an item frame carries an enchantment glint.
    pub frame_item_enchanted: bool,
    /// RGB tint for mounted item inside an item frame.
    pub frame_item_tint: [f32; 3],
    /// Optional painting variant registry ID for `minecraft:painting` (96).
    pub painting_variant: Option<i32>,
    /// Remote/local entity arm attack swing progress (`0.0..=1.0`).
    pub swing_progress: f32,
    /// Vanilla `displayed_skin_parts` 7-bit mask (bit 0=cape, 1=jacket, 2=left_sleeve, 3=right_sleeve, 4=left_pants, 5=right_pants, 6=hat).
    pub skin_layers_mask: u8,
    /// Mob-specific byte bitfield at metadata index 17 (Sheep wool+sheared `0x10`, TamableAnimal `0x04`, Bee nectar `0x08`).
    pub mob_data_byte: u8,
    /// Mob-specific boolean state at metadata index 17 (Creeper powered, Ghast shooting, Enderman screaming, Pig saddled).
    pub mob_bool_flag: bool,
    /// Mob variant / oxidation / invuln VarInt decoded from `SetEntityData`.
    pub variant_id: i32,
    /// Latest synced entity health (if reported by `SetEntityData` index 9).
    pub health: Option<f32>,
    /// Optional per-slot leather armor `dyed_color` (`0xRRGGBB`) for `[helmet, chestplate, leggings, boots]`.
    pub armor_dye_colors: [Option<u32>; 4],
}

pub use rc_hud::OffhandRenderInfo;

/// W52: Loaded projectile displayed inside a charged crossbow.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Default)]
pub enum CrossbowProjectile {
    #[default]
    None,
    Arrow,
    Firework,
}

/// W52: Active ranged weapon charge/load animation state for first- & third-person hands.
#[derive(Copy, Clone, Debug, Default)]
pub enum RangedWeaponState {
    #[default]
    None,
    Bow {
        charge: f32,
        pull_time: f32,
    },
    Crossbow {
        pulling: f32,
        charged: CrossbowProjectile,
    },
    Trident {
        charge: f32,
        riptide_spin: f32,
    },
}

/// W53: First-person interactive use pose for eating/drinking, archaeology brush, and goat horn.
#[derive(Copy, Clone, Debug, Default)]
pub enum HandUsePose {
    #[default]
    None,
    EatDrink {
        time: f32,
        is_drink: bool,
    },
    Brush {
        time: f32,
    },
    GoatHorn {
        time: f32,
    },
}

/// W54: Lightweight marker copied onto the first-person held map surface.
#[derive(Copy, Clone, Debug, Default)]
pub struct MapMarkerInfo {
    pub icon_type: i32,
    pub x: f32,
    pub z: f32,
    pub rot_rad: f32,
}

/// W54: Live map state rendered on single-hand or two-handed parchment map board.
#[derive(Copy, Clone, Debug, Default)]
pub struct ActiveMapRenderInfo {
    pub map_id: i32,
    pub player_yaw: f32,
    pub markers: [MapMarkerInfo; 8],
    pub marker_count: usize,
}

#[derive(Copy, Clone, Debug)]
pub struct HeldItemRenderInfo {
    #[allow(dead_code)]
    pub color: [f32; 3],
    pub tile_idx: u32,
    pub tint: [f32; 3],
    pub is_tool: bool,
    pub display_kind: rc_mesh::item_model::ItemDisplayKind,
    pub block_state: Option<rc_world::BlockStateId>,
    pub enchanted: bool,
    pub occupied: bool,
    pub swing_progress: f32,
    pub bob_phase: f32,
    pub equip_progress: f32,
    pub main_hand_left: bool,
    pub player_skin_uuid: [u8; 16],
    pub player_skin_seed: u64,
    pub player_skin_slim: Option<bool>,
    /// Vanilla `displayed_skin_parts` 7-bit mask controlling first-person sleeve overlay visibility.
    pub player_skin_layers: u8,
    pub ranged_state: RangedWeaponState,
    pub weapon_time: f32,
    pub is_shield: bool,
    pub shield_pattern_sig: Option<u64>,
    pub shield_block_blend: f32,
    pub hand_use_pose: HandUsePose,
    pub active_map: Option<ActiveMapRenderInfo>,
    pub fishing_bobber_pos: Option<[f32; 3]>,
    pub offhand: OffhandRenderInfo,
    /// F19: Multi-layer composite `(tile_idx, tint_rgb)` slots for first-person held item rendering.
    pub composite_layers: [Option<(u32, [f32; 3])>; 3],
}
