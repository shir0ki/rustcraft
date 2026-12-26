//! Pure-CPU 3D entity, mob, block-entity, first-person arm, projectile, particle & rain geometry builders.
//! Organized by domain: `humanoid`, `quadruped`, `monsters`, `bosses`, `vehicles`, `projectiles`, `block_entities`, `first_person`.

mod block_entities;
mod bosses;
pub mod display_entities;
pub mod first_person;
mod humanoid;
mod monsters;
mod projectiles;
mod quadruped;
mod vehicles;

use glam::Vec3;
use rc_mesh::entity_rig::RigQuad;
use std::collections::HashMap;

use crate::types::{EntityKind, EntityRenderInfo, EntityVertex};
use rc_assets::EntityAtlasRect;

pub use block_entities::{
    append_block_entity, append_dropped_item, append_item_frame, append_painting,
    painting_catalog_index_by_name,
};
pub use display_entities::{
    BlockDisplaySpec, DisplayTransform, ItemDisplaySpec, ItemDisplayTransform,
    append_block_display_mesh, append_item_display_mesh,
};
pub use first_person::{append_first_person_hand, append_totem_pop_3d};
pub use humanoid::append_third_person_player_hands;
pub use projectiles::{append_arrow, append_end_crystal, append_experience_orb};
pub use vehicles::{append_boat, append_minecart};

/// Lightweight borrowed lookup table into the live GPU `EntityTextureAtlas`.
pub struct EntityAtlasLookup<'a> {
    pub rects: &'a HashMap<String, EntityAtlasRect>,
    pub width: u32,
    pub height: u32,
}

impl<'a> EntityAtlasLookup<'a> {
    #[inline]
    pub fn uv_rect(&self, key: &str) -> Option<[f32; 4]> {
        let r = self.rects.get(key)?;
        let aw = (self.width.max(1)) as f32;
        let ah = (self.height.max(1)) as f32;
        Some([
            r.px_x as f32 / aw,
            r.px_y as f32 / ah,
            (r.px_x + r.px_w) as f32 / aw,
            (r.px_y + r.px_h) as f32 / ah,
        ])
    }

    #[inline]
    pub fn resolve_any(&self, keys: &[&str]) -> Option<EntityAtlasRect> {
        for key in keys {
            if let Some(rect) = self.rects.get(*key) {
                return Some(*rect);
            }
        }
        None
    }
}

/// All 9 official Minecraft Java 26.4.1 default player skins (wide 4px & slim 3px arm variants).
pub const DEFAULT_PLAYER_SKINS: &[(&str, bool)] = &[
    ("entity/player/wide/steve", false),
    ("entity/player/slim/alex", true),
    ("entity/player/wide/ari", false),
    ("entity/player/slim/efe", true),
    ("entity/player/wide/kai", false),
    ("entity/player/slim/makena", true),
    ("entity/player/slim/noor", true),
    ("entity/player/wide/sunny", false),
    ("entity/player/wide/zuri", false),
];

/// Deterministically resolve one of the 9 official 26.4.1 default skins from a player UUID/entity hash.
/// Returns `(atlas_key, is_slim)`.
#[inline]
pub fn resolve_default_player_skin(uuid_hash: u64) -> (&'static str, bool) {
    let idx = (uuid_hash as usize) % DEFAULT_PLAYER_SKINS.len();
    DEFAULT_PLAYER_SKINS[idx]
}

/// Canonical entity archetype derived strictly from `EntityKind` (parsed from registry resource names).
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum EntityArchetype {
    Player,
    Villager,
    Witch,
    IronGolem,
    CopperGolem,
    HappyGhast,
    Creaking,
    Breeze,
    Warden,
    SulfurCube,
    Slime,
    Chicken,
    Spider,
    Creeper,
    Pig,
    Cow,
    Sheep,
    Zombie,
    Skeleton,
    Piglin,
    // 1.9 - 1.15 Iconic Mobs
    Bee,
    Shulker,
    Dolphin,
    Phantom,
    Pillager,
    Ravager,
    Fox,
    Panda,
    // 1.0 - 1.8 Classic Mobs, Bosses & Armor Stand
    ArmorStand,
    Enderman,
    Blaze,
    Ghast,
    EnderDragon,
    Wither,
    Horse,
    Wolf,
    Ocelot,
    Guardian,
    Rabbit,
    /// Hanging pixel painting (`minecraft:painting`, 96).
    Painting,
    /// Item frame (`minecraft:item_frame`, 76).
    ItemFrame,
    /// Glow item frame (`minecraft:glow_item_frame`, 62).
    GlowItemFrame,
    /// Water boats, chest boats, and bamboo rafts.
    Boat,
    /// Rail minecart family (empty, chest, furnace, hopper, TNT).
    Minecart,
    /// End crystal (`minecraft:end_crystal`).
    EndCrystal,
    /// Experience orb (`minecraft:experience_orb`).
    ExperienceOrb,
    /// Combat projectiles (arrows, spectral arrow, trident, pearls, fireballs, wind charge, bobber).
    Projectile,
    /// 3D forked lightning bolt (`minecraft:lightning_bolt`, type ID 80).
    LightningBolt,
    /// 1.19.4+ Display entities (`block_display`, `item_display`, `text_display`).
    BlockDisplay,
    ItemDisplay,
    TextDisplay,
    /// Non-mob server entities (dropped items, arrows, experience orbs, etc.)
    NonMobItem,
    /// Unrecognized or non-rendered utility entities (emits no geometry).
    Unknown,
}

impl EntityArchetype {
    /// Map a canonical `EntityKind` directly to its 3D mesh archetype (zero numeric IDs).
    pub fn from_kind(kind: EntityKind) -> Self {
        match kind {
            EntityKind::ArmorStand => Self::ArmorStand,
            EntityKind::Bee => Self::Bee,
            EntityKind::Blaze => Self::Blaze,
            EntityKind::Breeze => Self::Breeze,
            EntityKind::Chicken | EntityKind::Parrot | EntityKind::Bat => Self::Chicken,
            EntityKind::CopperGolem => Self::CopperGolem,
            EntityKind::Cow | EntityKind::Mooshroom => Self::Cow,
            EntityKind::Creaking => Self::Creaking,
            EntityKind::Creeper => Self::Creeper,
            EntityKind::Dolphin
            | EntityKind::Cod
            | EntityKind::Salmon
            | EntityKind::Squid
            | EntityKind::GlowSquid
            | EntityKind::Turtle => Self::Dolphin,
            EntityKind::Enderman => Self::Enderman,
            EntityKind::EnderDragon => Self::EnderDragon,
            EntityKind::Fox => Self::Fox,
            EntityKind::Ghast => Self::Ghast,
            EntityKind::HappyGhast => Self::HappyGhast,
            EntityKind::Guardian | EntityKind::ElderGuardian => Self::Guardian,
            EntityKind::Horse
            | EntityKind::Donkey
            | EntityKind::Mule
            | EntityKind::Camel
            | EntityKind::Llama => Self::Horse,
            EntityKind::IronGolem | EntityKind::SnowGolem => Self::IronGolem,
            EntityKind::Ocelot | EntityKind::Cat => Self::Ocelot,
            EntityKind::Panda | EntityKind::PolarBear => Self::Panda,
            EntityKind::Phantom | EntityKind::Allay | EntityKind::Vex => Self::Phantom,
            EntityKind::Pig | EntityKind::Hoglin | EntityKind::Strider | EntityKind::Zoglin => {
                Self::Pig
            }
            EntityKind::Pillager | EntityKind::Vindicator | EntityKind::Evoker => Self::Pillager,
            EntityKind::Rabbit | EntityKind::Armadillo | EntityKind::Frog | EntityKind::Axolotl => {
                Self::Rabbit
            }
            EntityKind::Ravager | EntityKind::Sniffer => Self::Ravager,
            EntityKind::Sheep | EntityKind::Goat => Self::Sheep,
            EntityKind::Shulker => Self::Shulker,
            EntityKind::Skeleton
            | EntityKind::Bogged
            | EntityKind::Stray
            | EntityKind::WitherSkeleton => Self::Skeleton,
            EntityKind::Slime | EntityKind::MagmaCube => Self::Slime,
            EntityKind::Spider
            | EntityKind::CaveSpider
            | EntityKind::Silverfish
            | EntityKind::Endermite => Self::Spider,
            EntityKind::SulfurCube => Self::SulfurCube,
            EntityKind::Villager | EntityKind::WanderingTrader => Self::Villager,
            EntityKind::Warden => Self::Warden,
            EntityKind::Witch => Self::Witch,
            EntityKind::Wither => Self::Wither,
            EntityKind::Wolf => Self::Wolf,
            EntityKind::Piglin | EntityKind::PiglinBrute => Self::Piglin,
            EntityKind::Zombie
            | EntityKind::Husk
            | EntityKind::Drowned
            | EntityKind::ZombifiedPiglin => Self::Zombie,
            EntityKind::Player => Self::Player,
            EntityKind::GlowItemFrame => Self::GlowItemFrame,
            EntityKind::ItemFrame => Self::ItemFrame,
            EntityKind::Painting => Self::Painting,
            EntityKind::AcaciaBoat
            | EntityKind::AcaciaChestBoat
            | EntityKind::BambooRaft
            | EntityKind::BambooChestRaft
            | EntityKind::BirchBoat
            | EntityKind::BirchChestBoat
            | EntityKind::CherryBoat
            | EntityKind::CherryChestBoat
            | EntityKind::DarkOakBoat
            | EntityKind::DarkOakChestBoat
            | EntityKind::JungleBoat
            | EntityKind::JungleChestBoat
            | EntityKind::MangroveBoat
            | EntityKind::MangroveChestBoat
            | EntityKind::OakBoat
            | EntityKind::OakChestBoat
            | EntityKind::PaleOakBoat
            | EntityKind::PaleOakChestBoat
            | EntityKind::SpruceBoat
            | EntityKind::SpruceChestBoat => Self::Boat,
            EntityKind::Minecart
            | EntityKind::ChestMinecart
            | EntityKind::FurnaceMinecart
            | EntityKind::HopperMinecart
            | EntityKind::TntMinecart => Self::Minecart,
            EntityKind::EndCrystal => Self::EndCrystal,
            EntityKind::ExperienceOrb => Self::ExperienceOrb,
            EntityKind::LightningBolt => Self::LightningBolt,
            EntityKind::Arrow
            | EntityKind::SpectralArrow
            | EntityKind::Trident
            | EntityKind::EnderPearl
            | EntityKind::EyeOfEnder
            | EntityKind::Snowball
            | EntityKind::Egg
            | EntityKind::Potion
            | EntityKind::Fireball
            | EntityKind::SmallFireball
            | EntityKind::WindCharge
            | EntityKind::FishingBobber => Self::Projectile,
            EntityKind::BlockDisplay => Self::BlockDisplay,
            EntityKind::ItemDisplay => Self::ItemDisplay,
            EntityKind::TextDisplay => Self::TextDisplay,
            EntityKind::Item => Self::NonMobItem,
            EntityKind::Unknown => Self::Unknown,
        }
    }

    /// Resolve an `EntityArchetype` directly from a canonical `minecraft:entity_type` resource name.
    pub fn from_type_name(name: &str) -> Self {
        Self::from_kind(EntityKind::from_name(name))
    }
}

pub(super) fn tint_hurt(c: [f32; 3], hurt: f32) -> [f32; 3] {
    let h = hurt.clamp(0.0, 1.0) * 0.65;
    [
        c[0] * (1.0 - h) + 0.95 * h,
        c[1] * (1.0 - h) + 0.12 * h,
        c[2] * (1.0 - h) + 0.12 * h,
    ]
}

/// W30: Conservative bounding sphere `(center, radius)` for entity frustum culling,
/// with generous headroom for giant winged/floating mobs (Ender Dragon, Ghast, Warden, Wither).
#[inline]
pub fn entity_cull_bounding_sphere(entity_kind: EntityKind, pos: [f32; 3]) -> ([f32; 3], f32) {
    match entity_kind {
        EntityKind::LightningBolt => ([pos[0], pos[1] + 64.0, pos[2]], 72.0),
        EntityKind::EnderDragon => ([pos[0], pos[1] + 2.5, pos[2]], 11.5),
        EntityKind::Ghast | EntityKind::HappyGhast => ([pos[0], pos[1] + 3.0, pos[2]], 5.8),
        EntityKind::ElderGuardian
        | EntityKind::Ravager
        | EntityKind::Warden
        | EntityKind::Wither => ([pos[0], pos[1] + 1.8, pos[2]], 4.2),
        EntityKind::IronGolem
        | EntityKind::Enderman
        | EntityKind::Horse
        | EntityKind::Donkey
        | EntityKind::Mule
        | EntityKind::Camel => ([pos[0], pos[1] + 1.6, pos[2]], 3.2),
        EntityKind::BlockDisplay | EntityKind::ItemDisplay | EntityKind::TextDisplay => {
            ([pos[0], pos[1] + 0.5, pos[2]], 4.0)
        }
        _ => ([pos[0], pos[1] + 1.0, pos[2]], 2.2),
    }
}

/// W30: Returns `true` when an entity vertex belongs to the depth-write-OFF translucent pass
/// (Slime translucent gel, Breeze wind rings, Charged Creeper electric arcs, Bee wings,
/// Warden pulsing translucent spots/heart, or Vanilla radial contact shadow decals).
#[inline]
pub fn is_translucent_entity_vertex(v: &EntityVertex) -> bool {
    let base_mode = v.tex_mode & 0x0Fu32;
    let aux_flag = (v.tex_mode & 0x80u32) != 0;
    base_mode == 6
        || base_mode == 7
        || ((base_mode == 0 || base_mode == 3 || base_mode == 5) && aux_flag)
}

/// W30: Partition entity triangle vertices into `opaque_cutout_out` (depth write ON) and
/// `translucent_out` (alpha-blended, depth write OFF, drawn after water).
/// F21 (v101): `EntityVertex::tex_mode` base mode for inverted-hull glowing silhouette outlines (`0x40`).
pub const ENTITY_TEX_MODE_GLOW_OUTLINE: u32 = 11;

pub fn partition_entity_vertices(
    src: &[EntityVertex],
    opaque_cutout_out: &mut Vec<EntityVertex>,
    translucent_out: &mut Vec<EntityVertex>,
) {
    for tri in src.chunks_exact(3) {
        if is_translucent_entity_vertex(&tri[0])
            || is_translucent_entity_vertex(&tri[1])
            || is_translucent_entity_vertex(&tri[2])
        {
            translucent_out.extend_from_slice(tri);
        } else {
            opaque_cutout_out.extend_from_slice(tri);
        }
    }
}

/// F21 (v101): Generate a lightweight inverted-hull silhouette outline mesh from an entity's
/// opaque/cutout triangles when metadata flag `0x40` (Glowing) is active.
///
/// Coincident box-corner vertices have their face normals averaged so GPU vertex extrusion in
/// `entity_vs` (`base_mode == 11`) expands smoothly without corner cracks, and triangle winding
/// is flipped (`[v0, v2, v1]`) so back-face culling reveals only the crisp outer silhouette rim
/// tinted with the entity's scoreboard team color (or Vanilla white by default).
pub fn append_glowing_outline_hull(
    src: &[EntityVertex],
    out: &mut Vec<EntityVertex>,
    outline_color: [f32; 3],
) {
    if src.len() < 3 {
        return;
    }
    let quant = |p: [f32; 3]| -> [i32; 3] {
        [
            (p[0] * 2000.0).round() as i32,
            (p[1] * 2000.0).round() as i32,
            (p[2] * 2000.0).round() as i32,
        ]
    };
    let mut smooth_normals: HashMap<[i32; 3], Vec3> = HashMap::with_capacity(src.len() / 2);
    for tri in src.chunks_exact(3) {
        let m0 = tri[0].tex_mode & 0x0Fu32;
        if m0 == ENTITY_TEX_MODE_GLOW_OUTLINE
            || m0 == 5
            || is_translucent_entity_vertex(&tri[0])
            || is_translucent_entity_vertex(&tri[1])
            || is_translucent_entity_vertex(&tri[2])
        {
            continue;
        }
        for v in tri {
            let n = Vec3::from_array(v.normal);
            if n.length_squared() > 1e-8 {
                *smooth_normals.entry(quant(v.pos)).or_insert(Vec3::ZERO) += n.normalize();
            }
        }
    }
    if smooth_normals.is_empty() {
        return;
    }
    let outline_mode = ENTITY_TEX_MODE_GLOW_OUTLINE | 0x20u32;
    let make_vert = |v: &EntityVertex| -> EntityVertex {
        let acc = smooth_normals
            .get(&quant(v.pos))
            .copied()
            .unwrap_or_else(|| Vec3::from_array(v.normal));
        let n = if acc.length_squared() > 1e-8 {
            acc.normalize()
        } else {
            Vec3::Y
        };
        EntityVertex {
            pos: v.pos,
            normal: n.to_array(),
            color: outline_color,
            uv: [0.0, 0.0],
            tex_mode: outline_mode,
            tex_id: 0,
        }
    };
    for tri in src.chunks_exact(3) {
        let m0 = tri[0].tex_mode & 0x0Fu32;
        if m0 == ENTITY_TEX_MODE_GLOW_OUTLINE
            || m0 == 5
            || is_translucent_entity_vertex(&tri[0])
            || is_translucent_entity_vertex(&tri[1])
            || is_translucent_entity_vertex(&tri[2])
        {
            continue;
        }
        let o0 = make_vert(&tri[0]);
        let o1 = make_vert(&tri[1]);
        let o2 = make_vert(&tri[2]);
        // Flip winding so back-face culling renders only the silhouette shell around the entity.
        out.push(o0);
        out.push(o2);
        out.push(o1);
    }
}

pub(super) struct MobBuildCtx {
    pub origin: Vec3,
    pub amp: f32,
    pub swing: f32,
    pub hurt: f32,
    pub is_sneaking: bool,
    pub is_gliding: bool,
    pub is_swimming_pose: bool,
    pub rot_y: glam::Mat3,
    pub head_rot: glam::Mat3,
    pub archetype: EntityArchetype,
}

/// Master entity mesh dispatcher: routes vehicles, projectiles, block-like entities,
/// bosses, monsters, quadrupeds, and humanoids to their dedicated submodules.
pub fn append_voxel_humanoid(
    out: &mut Vec<EntityVertex>,
    ent: &EntityRenderInfo,
    entity_atlas: Option<&EntityAtlasLookup<'_>>,
) {
    let origin = Vec3::from_array(ent.pos);
    let amp = ent.limb_swing_amount.clamp(0.0, 1.0);
    // Exact Vanilla Minecraft sinusoidal gait: `sin(walk_dist * 0.6662) * 1.4 * limb_swing_amount`
    let swing = (ent.walk_phase * 0.6662).sin() * 0.62 * amp;
    let hurt = ent.hurt_flash;
    let is_sneaking = (ent.metadata_flags & 0x02) != 0; // Vanilla Sneaking / crouching bit
    let is_gliding = (ent.metadata_flags & 0x80) != 0; // 1.9 Elytra Fall-Flying bit
    let is_swimming_pose = (ent.metadata_flags & 0x10) != 0; // 1.13 Swimming horizontal pose bit
    let death_tilt = glam::Mat3::from_rotation_z(ent.death_progress * std::f32::consts::FRAC_PI_2);
    let pose_pitch = if is_gliding || is_swimming_pose {
        glam::Mat3::from_rotation_x(1.32)
    } else {
        glam::Mat3::IDENTITY
    };
    let rot_y = glam::Mat3::from_rotation_y(ent.yaw) * pose_pitch * death_tilt;
    let head_rot =
        glam::Mat3::from_rotation_y(ent.head_yaw) * glam::Mat3::from_rotation_x(-ent.head_pitch);

    let archetype = EntityArchetype::from_kind(ent.entity_kind);
    match archetype {
        EntityArchetype::Painting => {
            append_painting(
                out,
                origin,
                ent.yaw,
                ent.painting_variant,
                ent.skin_seed,
                entity_atlas,
            );
            return;
        }
        EntityArchetype::ItemFrame | EntityArchetype::GlowItemFrame => {
            let is_glow = archetype == EntityArchetype::GlowItemFrame;
            append_item_frame(out, ent, is_glow, entity_atlas);
            return;
        }
        EntityArchetype::Boat => {
            append_boat(
                out,
                origin,
                ent.yaw,
                ent.entity_kind,
                ent.walk_phase,
                ent.speed_xz,
                entity_atlas,
            );
            return;
        }
        EntityArchetype::Minecart => {
            append_minecart(
                out,
                origin,
                ent.yaw,
                ent.head_pitch,
                ent.entity_kind,
                entity_atlas,
            );
            return;
        }
        EntityArchetype::LightningBolt => {
            let seed = ((ent.pos[0].to_bits() as u64) << 32)
                ^ (ent.pos[2].to_bits() as u64)
                ^ 0x517C_C1B7_2722_0A95;
            append_lightning_bolt(out, Vec3::from_array(ent.pos), seed, 1.0);
            return;
        }
        EntityArchetype::EndCrystal => {
            append_end_crystal(out, origin, ent.walk_phase, entity_atlas);
            return;
        }
        EntityArchetype::ExperienceOrb => {
            let xp_val = ((ent.skin_seed % 50) as u32).max(1);
            append_experience_orb(out, origin, ent.walk_phase, xp_val);
            return;
        }
        EntityArchetype::Projectile => {
            projectiles::append_projectile_entity(out, ent, origin, entity_atlas);
            return;
        }
        EntityArchetype::BlockDisplay => {
            let tex_id = (ent.frame_item_tile > 0).then_some(ent.frame_item_tile);
            let spec = BlockDisplaySpec {
                world_pos: origin,
                yaw_deg: ent.yaw.to_degrees(),
                pitch_deg: ent.head_pitch.to_degrees(),
                prev_transform: DisplayTransform::default(),
                target_transform: DisplayTransform::default(),
                interp_alpha: 1.0,
                world_sky_light: ent.sky_light,
                world_block_light: ent.block_light,
                tex_id,
                ..Default::default()
            };
            append_block_display_mesh(out, &spec, origin + Vec3::Z);
            return;
        }
        EntityArchetype::ItemDisplay => {
            let tex_id = (ent.frame_item_tile > 0).then_some(ent.frame_item_tile);
            let spec = ItemDisplaySpec {
                world_pos: origin,
                yaw_deg: ent.yaw.to_degrees(),
                pitch_deg: ent.head_pitch.to_degrees(),
                prev_transform: DisplayTransform::default(),
                target_transform: DisplayTransform::default(),
                interp_alpha: 1.0,
                display_context: ItemDisplayTransform::Fixed,
                world_sky_light: ent.sky_light,
                world_block_light: ent.block_light,
                tex_id,
                ..Default::default()
            };
            append_item_display_mesh(out, &spec, origin + Vec3::Z);
            return;
        }
        EntityArchetype::TextDisplay | EntityArchetype::Unknown => {
            return;
        }
        EntityArchetype::NonMobItem => {
            let bob = (ent.walk_phase * 2.5).sin() * 0.08;
            push_entity_box(
                out,
                origin,
                glam::Mat3::from_rotation_y(ent.walk_phase),
                Vec3::new(0.0, 0.25 + bob, 0.0),
                Vec3::splat(0.14),
                0.0,
                [0.92, 0.86, 0.42],
            );
            return;
        }
        _ => {}
    }

    let ctx = MobBuildCtx {
        origin,
        amp,
        swing,
        hurt,
        is_sneaking,
        is_gliding,
        is_swimming_pose,
        rot_y,
        head_rot,
        archetype,
    };

    if bosses::append_boss(out, ent, entity_atlas, &ctx) {
        return;
    }
    if quadruped::append_quadruped(out, ent, entity_atlas, &ctx) {
        return;
    }
    if monsters::append_monster(out, ent, entity_atlas, &ctx) {
        return;
    }
    humanoid::append_humanoid(out, ent, entity_atlas, &ctx);
}

/// Vanilla 3D burning fire overlay (`EntityRenderDispatcher::renderFlame`) for entities with
/// metadata flag bit `0x01` (On Fire). Uses official `block/fire_0` & `block/fire_1` atlas tiles
/// with emissive fullbright flag (`base_mode = 1 | 0x20`) or glowing flame fallback when unloaded.
pub fn append_burning_entity_fire_overlay(
    out: &mut Vec<EntityVertex>,
    ent: &EntityRenderInfo,
    cam_pos: Vec3,
    fire_tiles: [u32; 2],
    elapsed_secs: f32,
) {
    if (ent.metadata_flags & 0x01) == 0 {
        return;
    }
    let origin = Vec3::from_array(ent.pos);
    let to_cam = Vec3::new(cam_pos.x - origin.x, 0.0, cam_pos.z - origin.z);
    let fwd = if to_cam.length_squared() > 1e-6 {
        to_cam.normalize()
    } else {
        Vec3::Z
    };
    let right = Vec3::Y.cross(fwd).normalize_or_zero();
    let base_w = (ent.shadow_radius.max(0.30) * 1.4).clamp(0.45, 2.2);
    let total_h = (ent.shadow_radius * 2.8).clamp(0.90, 2.4);
    let layers = 3usize;
    let layer_h = total_h / 1.85;
    let tick_flip = ((elapsed_secs * 10.0) as usize) & 1;

    for i in 0..layers {
        let frac = i as f32 / layers as f32;
        let w = base_w * (1.0 - frac * 0.22);
        let y0 = frac * (total_h - layer_h * 0.65);
        let y1 = y0 + layer_h;
        let z_off = (i as f32 - 1.0) * 0.14;
        let tile = fire_tiles[(i + tick_flip) & 1];
        let (tex_mode, tex_id, color) = if tile > 0 {
            (1u32 | 0x20u32, tile, [1.0, 0.96, 0.90])
        } else {
            (0x20u32, 0u32, [1.0, 0.56 - frac * 0.14, 0.08])
        };
        let u0 = if (i & 1) == 0 { 0.0 } else { 1.0 };
        let u1 = 1.0 - u0;
        let c0 = origin + fwd * z_off - right * (w * 0.5) + Vec3::Y * y0;
        let c1 = origin + fwd * z_off + right * (w * 0.5) + Vec3::Y * y0;
        let c2 = origin + fwd * z_off + right * (w * 0.5) + Vec3::Y * y1;
        let c3 = origin + fwd * z_off - right * (w * 0.5) + Vec3::Y * y1;
        let n = fwd.to_array();
        let verts = [
            (c0, [u0, 1.0]),
            (c1, [u1, 1.0]),
            (c2, [u1, 0.0]),
            (c3, [u0, 0.0]),
        ];
        for &idx in &[0usize, 1, 2, 0, 2, 3, 0, 2, 1, 0, 3, 2] {
            let (p, uv) = verts[idx];
            out.push(EntityVertex {
                pos: p.to_array(),
                normal: n,
                color,
                uv,
                tex_mode,
                tex_id,
            });
        }
    }
}

pub(super) fn push_uv_atlas_box(
    out: &mut Vec<EntityVertex>,
    origin: Vec3,
    rot_y: glam::Mat3,
    local_center: Vec3,
    local_rot: glam::Mat3,
    half: Vec3,
    color: [f32; 3],
    fallback_color: [f32; 3],
    entity_atlas: Option<&EntityAtlasLookup<'_>>,
    texture_keys: &[&str],
    atlas_tex_mode: u32,
    tex_dims: (u16, u16),
    uv_box: (u16, u16, u16, u16, u16),
) {
    let atlas_rect =
        entity_atlas.and_then(|a| a.resolve_any(texture_keys).map(|r| (r, a.width, a.height)));
    let (u, v, dx, dy, dz) = (
        uv_box.0 as f32,
        uv_box.1 as f32,
        uv_box.2 as f32,
        uv_box.3 as f32,
        uv_box.4 as f32,
    );
    let tw = (tex_dims.0.max(1)) as f32;
    let th = (tex_dims.1.max(1)) as f32;
    let hx = half.x;
    let hy = half.y;
    let hz = half.z;

    let uv_rect = |pu0: f32, pv0: f32, pu1: f32, pv1: f32| -> [[f32; 2]; 4] {
        let u0 = (pu0 / tw).clamp(0.0, 1.0);
        let u1 = (pu1 / tw).clamp(0.0, 1.0);
        let v0 = (pv0 / th).clamp(0.0, 1.0);
        let v1 = (pv1 / th).clamp(0.0, 1.0);
        if let Some((rect, aw, ah)) = atlas_rect {
            [
                rect.normalized_uv(aw, ah, u0, v1),
                rect.normalized_uv(aw, ah, u1, v1),
                rect.normalized_uv(aw, ah, u1, v0),
                rect.normalized_uv(aw, ah, u0, v0),
            ]
        } else {
            [[0.0, 0.0]; 4]
        }
    };

    let faces: [([Vec3; 4], Vec3, [[f32; 2]; 4]); 6] = [
        // Front (+Z)
        (
            [
                Vec3::new(-hx, -hy, hz),
                Vec3::new(hx, -hy, hz),
                Vec3::new(hx, hy, hz),
                Vec3::new(-hx, hy, hz),
            ],
            Vec3::Z,
            uv_rect(u + dz, v + dz, u + dz + dx, v + dz + dy),
        ),
        // Back (-Z)
        (
            [
                Vec3::new(hx, -hy, -hz),
                Vec3::new(-hx, -hy, -hz),
                Vec3::new(-hx, hy, -hz),
                Vec3::new(hx, hy, -hz),
            ],
            -Vec3::Z,
            uv_rect(u + dz + dx + dz, v + dz, u + dz + dx + dz + dx, v + dz + dy),
        ),
        // Left (+X)
        (
            [
                Vec3::new(hx, -hy, hz),
                Vec3::new(hx, -hy, -hz),
                Vec3::new(hx, hy, -hz),
                Vec3::new(hx, hy, hz),
            ],
            Vec3::X,
            uv_rect(u + dz + dx, v + dz, u + dz + dx + dz, v + dz + dy),
        ),
        // Right (-X)
        (
            [
                Vec3::new(-hx, -hy, -hz),
                Vec3::new(-hx, -hy, hz),
                Vec3::new(-hx, hy, hz),
                Vec3::new(-hx, hy, -hz),
            ],
            -Vec3::X,
            uv_rect(u, v + dz, u + dz, v + dz + dy),
        ),
        // Top (+Y)
        (
            [
                Vec3::new(-hx, hy, hz),
                Vec3::new(hx, hy, hz),
                Vec3::new(hx, hy, -hz),
                Vec3::new(-hx, hy, -hz),
            ],
            Vec3::Y,
            uv_rect(u + dz, v, u + dz + dx, v + dz),
        ),
        // Bottom (-Y)
        (
            [
                Vec3::new(-hx, -hy, -hz),
                Vec3::new(hx, -hy, -hz),
                Vec3::new(hx, -hy, hz),
                Vec3::new(-hx, -hy, hz),
            ],
            -Vec3::Y,
            uv_rect(u + dz + dx, v, u + dz + dx + dx, v + dz),
        ),
    ];

    let (tex_mode, use_col) = if atlas_rect.is_some() {
        (atlas_tex_mode, color)
    } else {
        (0u32, fallback_color)
    };
    let comb_rot = rot_y * local_rot;
    for (corners, n, uvs) in faces {
        let wn = (comb_rot * n).normalize_or_zero().to_array();
        let wp = [
            (origin + rot_y * (local_center + local_rot * corners[0])).to_array(),
            (origin + rot_y * (local_center + local_rot * corners[1])).to_array(),
            (origin + rot_y * (local_center + local_rot * corners[2])).to_array(),
            (origin + rot_y * (local_center + local_rot * corners[3])).to_array(),
        ];
        for &idx in &[0usize, 1, 2, 0, 2, 3] {
            out.push(EntityVertex {
                pos: wp[idx],
                normal: wn,
                color: use_col,
                uv: uvs[idx],
                tex_mode,
                tex_id: 0,
            });
        }
    }
}

#[inline]
pub(super) fn scale_rig_quads_aniso(quads: &mut [RigQuad], sx: f32, sy: f32, sz: f32) {
    for q in quads {
        for p in &mut q.positions {
            p[0] *= sx;
            p[1] *= sy;
            p[2] *= sz;
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn append_rig_quads(
    out: &mut Vec<EntityVertex>,
    origin: Vec3,
    rot_y: glam::Mat3,
    quads: &[RigQuad],
    color: [f32; 3],
    entity_atlas: Option<&EntityAtlasLookup<'_>>,
    texture_keys: &[&str],
) {
    append_rig_quads_mode(
        out,
        origin,
        rot_y,
        quads,
        color,
        entity_atlas,
        texture_keys,
        3,
    );
}

#[allow(clippy::too_many_arguments)]
pub(super) fn append_rig_quads_mode(
    out: &mut Vec<EntityVertex>,
    origin: Vec3,
    rot_y: glam::Mat3,
    quads: &[RigQuad],
    color: [f32; 3],
    entity_atlas: Option<&EntityAtlasLookup<'_>>,
    texture_keys: &[&str],
    atlas_tex_mode: u32,
) {
    let atlas_rect =
        entity_atlas.and_then(|a| a.resolve_any(texture_keys).map(|r| (r, a.width, a.height)));
    for q in quads {
        let wn = (rot_y * Vec3::from_array(q.normal))
            .normalize_or_zero()
            .to_array();
        let wp = [
            (origin + rot_y * Vec3::from_array(q.positions[0])).to_array(),
            (origin + rot_y * Vec3::from_array(q.positions[1])).to_array(),
            (origin + rot_y * Vec3::from_array(q.positions[2])).to_array(),
            (origin + rot_y * Vec3::from_array(q.positions[3])).to_array(),
        ];
        let (tex_mode, tex_id, uvs) = if let Some((rect, aw, ah)) = atlas_rect {
            // Adapt 64x32 rig UV space (e.g. Cow/Pig) to Minecraft 26.4.1 64x64 variant sheets
            // (cow_temperate / pig_temperate) without 2x vertical UV stretching.
            let rig_aspect = (q.tex_size[1].max(1) as f32) / (q.tex_size[0].max(1) as f32);
            let rect_aspect = (rect.px_h.max(1) as f32) / (rect.px_w.max(1) as f32);
            let v_scale = if rect_aspect > rig_aspect * 1.25 {
                rig_aspect / rect_aspect
            } else {
                1.0
            };
            (
                atlas_tex_mode,
                0u32,
                [
                    rect.normalized_uv(aw, ah, q.uvs[0][0], q.uvs[0][1] * v_scale),
                    rect.normalized_uv(aw, ah, q.uvs[1][0], q.uvs[1][1] * v_scale),
                    rect.normalized_uv(aw, ah, q.uvs[2][0], q.uvs[2][1] * v_scale),
                    rect.normalized_uv(aw, ah, q.uvs[3][0], q.uvs[3][1] * v_scale),
                ],
            )
        } else {
            (0u32, 0u32, q.uvs)
        };
        for &idx in &[0usize, 1, 2, 0, 2, 3] {
            out.push(EntityVertex {
                pos: wp[idx],
                normal: wn,
                color,
                uv: uvs[idx],
                tex_mode,
                tex_id,
            });
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn atlas_box_face_uvs(
    rect: EntityAtlasRect,
    aw: u32,
    ah: u32,
    tex_w: f32,
    tex_h: f32,
    u: f32,
    v: f32,
    w: f32,
    h: f32,
    d: f32,
) -> [[f32; 4]; 6] {
    let f = |px: f32, py: f32, pw: f32, ph: f32| -> [f32; 4] {
        let p0 = rect.normalized_uv(aw, ah, px / tex_w, py / tex_h);
        let p1 = rect.normalized_uv(aw, ah, (px + pw) / tex_w, (py + ph) / tex_h);
        [p0[0], p0[1], p1[0], p1[1]]
    };
    [
        f(u + d + w, v + d, d, h),     // +X
        f(u, v + d, d, h),             // -X
        f(u + d, v, w, d),             // +Y
        f(u + d + w, v, w, d),         // -Y
        f(u + d, v + d, w, h),         // +Z (Front)
        f(u + d + w + d, v + d, w, h), // -Z (Back)
    ]
}

#[allow(clippy::too_many_arguments)]
pub(super) fn moj_box_uvs_64(u: u32, v: u32, w: u32, h: u32, d: u32) -> [[f32; 4]; 6] {
    let f = |px: u32, py: u32, pw: u32, ph: u32| -> [f32; 4] {
        [
            px as f32 / 64.0,
            py as f32 / 64.0,
            (px + pw) as f32 / 64.0,
            (py + ph) as f32 / 64.0,
        ]
    };
    [
        f(u + d + w, v + d, d, h),     // +X
        f(u, v + d, d, h),             // -X
        f(u + d, v, w, d),             // +Y
        f(u + d + w, v, w, d),         // -Y
        f(u + d, v + d, w, h),         // +Z (Front face)
        f(u + d + w + d, v + d, w, h), // -Z (Back face)
    ]
}

#[allow(clippy::too_many_arguments)]
pub fn push_entity_box_ex(
    out: &mut Vec<EntityVertex>,
    origin: Vec3,
    rot_y: glam::Mat3,
    center: Vec3,
    local_rot: glam::Mat3,
    half: Vec3,
    color: [f32; 3],
    face_uvs: [[f32; 4]; 6],
    tex_mode: u32,
    tex_id: u32,
) {
    let xform = |p: Vec3| origin + rot_y * (center + local_rot * p);
    let nform = |n: Vec3| (rot_y * (local_rot * n)).normalize().to_array();
    let (hx, hy, hz) = (half.x, half.y, half.z);
    let faces: [([Vec3; 4], Vec3); 6] = [
        (
            [
                Vec3::new(hx, -hy, hz),
                Vec3::new(hx, -hy, -hz),
                Vec3::new(hx, hy, -hz),
                Vec3::new(hx, hy, hz),
            ],
            Vec3::X,
        ),
        (
            [
                Vec3::new(-hx, -hy, -hz),
                Vec3::new(-hx, -hy, hz),
                Vec3::new(-hx, hy, hz),
                Vec3::new(-hx, hy, -hz),
            ],
            Vec3::NEG_X,
        ),
        (
            [
                Vec3::new(-hx, hy, hz),
                Vec3::new(hx, hy, hz),
                Vec3::new(hx, hy, -hz),
                Vec3::new(-hx, hy, -hz),
            ],
            Vec3::Y,
        ),
        (
            [
                Vec3::new(-hx, -hy, -hz),
                Vec3::new(hx, -hy, -hz),
                Vec3::new(hx, -hy, hz),
                Vec3::new(-hx, -hy, hz),
            ],
            Vec3::NEG_Y,
        ),
        (
            [
                Vec3::new(-hx, -hy, hz),
                Vec3::new(hx, -hy, hz),
                Vec3::new(hx, hy, hz),
                Vec3::new(-hx, hy, hz),
            ],
            Vec3::Z,
        ),
        (
            [
                Vec3::new(hx, -hy, -hz),
                Vec3::new(-hx, -hy, -hz),
                Vec3::new(-hx, hy, -hz),
                Vec3::new(hx, hy, -hz),
            ],
            Vec3::NEG_Z,
        ),
    ];
    for (fi, (pts, n)) in faces.iter().enumerate() {
        let wn = nform(*n);
        let wp = [
            xform(pts[0]).to_array(),
            xform(pts[1]).to_array(),
            xform(pts[2]).to_array(),
            xform(pts[3]).to_array(),
        ];
        let [u0, v0, u1, v1] = face_uvs[fi];
        // pts[0]=bottom-left, pts[1]=bottom-right, pts[2]=top-right, pts[3]=top-left
        let uvs = [[u0, v1], [u1, v1], [u1, v0], [u0, v0]];
        for idx in [0, 1, 2, 0, 2, 3] {
            out.push(EntityVertex {
                pos: wp[idx],
                normal: wn,
                color,
                uv: uvs[idx],
                tex_mode,
                tex_id,
            });
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn push_entity_sprite_slice(
    out: &mut Vec<EntityVertex>,
    origin: Vec3,
    rot_y: glam::Mat3,
    center: Vec3,
    local_rot: glam::Mat3,
    hx: f32,
    hy: f32,
    color: [f32; 3],
    tex_mode: u32,
    tex_id: u32,
) {
    let xform = |p: Vec3| origin + rot_y * (center + local_rot * p);
    let nform = |n: Vec3| (rot_y * (local_rot * n)).normalize().to_array();
    // Emit only +Z and -Z faces so alpha-cutout 2D tools/torches never draw stray +-X/+-Y bounding-box slivers.
    let faces: [([Vec3; 4], Vec3); 2] = [
        (
            [
                Vec3::new(-hx, -hy, 0.0),
                Vec3::new(hx, -hy, 0.0),
                Vec3::new(hx, hy, 0.0),
                Vec3::new(-hx, hy, 0.0),
            ],
            Vec3::Z,
        ),
        (
            [
                Vec3::new(hx, -hy, 0.0),
                Vec3::new(-hx, -hy, 0.0),
                Vec3::new(-hx, hy, 0.0),
                Vec3::new(hx, hy, 0.0),
            ],
            Vec3::NEG_Z,
        ),
    ];
    let uvs = [[0.0_f32, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]];
    for (pts, n) in &faces {
        let wn = nform(*n);
        let wp = [
            xform(pts[0]).to_array(),
            xform(pts[1]).to_array(),
            xform(pts[2]).to_array(),
            xform(pts[3]).to_array(),
        ];
        for idx in [0, 1, 2, 0, 2, 3] {
            out.push(EntityVertex {
                pos: wp[idx],
                normal: wn,
                color,
                uv: uvs[idx],
                tex_mode,
                tex_id,
            });
        }
    }
}


pub(super) fn push_entity_box_rot(
    out: &mut Vec<EntityVertex>,
    origin: Vec3,
    rot_y: glam::Mat3,
    center: Vec3,
    local_rot: glam::Mat3,
    half: Vec3,
    color: [f32; 3],
) {
    push_entity_box_ex(
        out,
        origin,
        rot_y,
        center,
        local_rot,
        half,
        color,
        [[0.0, 0.0, 1.0, 1.0]; 6],
        0,
        0,
    );
}

pub fn push_entity_box(
    out: &mut Vec<EntityVertex>,
    origin: Vec3,
    rot_y: glam::Mat3,
    center: Vec3,
    half: Vec3,
    pitch_x: f32,
    color: [f32; 3],
) {
    let local_rot = glam::Mat3::from_rotation_x(pitch_x);
    push_entity_box_ex(
        out,
        origin,
        rot_y,
        center,
        local_rot,
        half,
        color,
        [[0.0, 0.0, 1.0, 1.0]; 6],
        0,
        0,
    );
}

pub fn append_precip_curtain(
    out: &mut Vec<EntityVertex>,
    col: &rc_gameplay::weather::PrecipColumn,
    cam_pos: Vec3,
) {
    let cx = col.x as f32 + 0.5;
    let cz = col.z as f32 + 0.5;
    let dx = cx - cam_pos.x;
    let dz = cz - cam_pos.z;
    let len = (dx * dx + dz * dz).sqrt();
    // Perpendicular tangent in XZ plane so the curtain always faces the camera (Vanilla billboard)
    let (tx, tz) = if len > 0.001 {
        (-dz / len * 0.5, dx / len * 0.5)
    } else {
        (0.5, 0.0)
    };
    let (nx, nz) = if len > 0.001 {
        (-dx / len, -dz / len)
    } else {
        (0.0, 1.0)
    };
    let p0 = [cx - tx, col.y_min, cz - tz];
    let p1 = [cx + tx, col.y_min, cz + tz];
    let p2 = [cx + tx, col.y_max, cz + tz];
    let p3 = [cx - tx, col.y_max, cz - tz];
    let v_min = col.y_min * 0.25;
    let v_max = col.y_max * 0.25;
    let tex_mode = if col.is_snow { 9u32 } else { 8u32 };
    let color = [col.light, col.light, col.light];
    let normal = [nx, 0.0, nz];
    let mk = |pos: [f32; 3], uv: [f32; 2]| EntityVertex {
        pos,
        normal,
        color,
        uv,
        tex_mode,
        tex_id: 0,
    };
    out.push(mk(p0, [0.0, v_min]));
    out.push(mk(p1, [1.0, v_min]));
    out.push(mk(p2, [1.0, v_max]));
    out.push(mk(p0, [0.0, v_min]));
    out.push(mk(p2, [1.0, v_max]));
    out.push(mk(p3, [0.0, v_max]));
}

fn push_lightning_prism(
    out: &mut Vec<EntityVertex>,
    a: Vec3,
    b: Vec3,
    half_w: f32,
    color: [f32; 3],
) {
    let seg = b - a;
    if seg.length_squared() < 1e-5 {
        return;
    }
    let hw = half_w;
    let corners_a = [
        Vec3::new(a.x - hw, a.y, a.z - hw),
        Vec3::new(a.x + hw, a.y, a.z - hw),
        Vec3::new(a.x + hw, a.y, a.z + hw),
        Vec3::new(a.x - hw, a.y, a.z + hw),
    ];
    let corners_b = [
        Vec3::new(b.x - hw, b.y, b.z - hw),
        Vec3::new(b.x + hw, b.y, b.z - hw),
        Vec3::new(b.x + hw, b.y, b.z + hw),
        Vec3::new(b.x - hw, b.y, b.z + hw),
    ];
    let normals = [
        [0.0, 0.0, -1.0],
        [1.0, 0.0, 0.0],
        [0.0, 0.0, 1.0],
        [-1.0, 0.0, 0.0],
    ];
    for side in 0..4 {
        let next = (side + 1) % 4;
        let p0 = corners_a[side].to_array();
        let p1 = corners_a[next].to_array();
        let p2 = corners_b[next].to_array();
        let p3 = corners_b[side].to_array();
        let n = normals[side];
        let mk = |pos: [f32; 3]| EntityVertex {
            pos,
            normal: n,
            color,
            uv: [0.0, 0.0],
            tex_mode: 0x20u32, // fullbright emissive flat-color prism
            tex_id: 0,
        };
        out.push(mk(p0));
        out.push(mk(p1));
        out.push(mk(p2));
        out.push(mk(p0));
        out.push(mk(p2));
        out.push(mk(p3));
    }
}

/// W44: Multi-layer glowing blue-white 3D forked lightning bolt descending from `base_pos.y + 128` to `base_pos.y`
/// with 2-3 lateral forked branches.
pub fn append_lightning_bolt(
    out: &mut Vec<EntityVertex>,
    base_pos: Vec3,
    mut seed: u64,
    intensity: f32,
) {
    if intensity <= 0.01 {
        return;
    }
    let mut next_f = || -> f32 {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (((seed >> 40) as u32) as f32 / ((1u32 << 24) as f32)) * 2.0 - 1.0
    };

    const SEGMENTS: usize = 16;
    let step_h = 128.0 / SEGMENTS as f32;
    let mut pts = [Vec3::ZERO; SEGMENTS + 1];
    pts[0] = base_pos;
    let mut ox = 0.0f32;
    let mut oz = 0.0f32;
    #[allow(clippy::needless_range_loop)]
    for i in 1..=SEGMENTS {
        ox += next_f() * 2.4;
        oz += next_f() * 2.4;
        pts[i] = Vec3::new(
            base_pos.x + ox,
            base_pos.y + i as f32 * step_h,
            base_pos.z + oz,
        );
    }

    let core_col = [0.94 * intensity, 0.97 * intensity, 1.0 * intensity];
    let outer_col = [0.48 * intensity, 0.68 * intensity, 1.0 * intensity];

    // Two concentric layers: soft blue-white outer sheath + bright white core
    for i in 0..SEGMENTS {
        push_lightning_prism(out, pts[i], pts[i + 1], 0.56, outer_col);
        push_lightning_prism(out, pts[i], pts[i + 1], 0.24, core_col);
    }

    // 2 to 3 lateral forked branches splitting downward from mid-altitude nodes
    let branch_count = if next_f() >= 0.0 { 3 } else { 2 };
    for b in 0..branch_count {
        let start_idx = (4 + b * 4).min(SEGMENTS - 2);
        let mut bp = pts[start_idx];
        let dir_x = next_f() * 3.8;
        let dir_z = next_f() * 3.8;
        for step in 0..4 {
            let next_bp = Vec3::new(
                bp.x + dir_x + next_f() * 1.4,
                (bp.y - 7.5).max(base_pos.y),
                bp.z + dir_z + next_f() * 1.4,
            );
            let taper = 1.0 - step as f32 * 0.2;
            push_lightning_prism(out, bp, next_bp, 0.28 * taper, outer_col);
            push_lightning_prism(out, bp, next_bp, 0.12 * taper, core_col);
            bp = next_bp;
        }
    }
}

/// W45: Emit clipped dynamic diagonal-striped world border forcefield walls (`tex_mode = 10`)
/// for any of the 4 border sides within 48 blocks of `cam_pos`.
/// Wall color encodes state (`#FF3030` shrinking, `#40FF80` expanding, `#20A0FF` stable),
/// and `normal.x` carries the distance fade factor (`0.0..=1.0`).
pub fn append_world_border_walls(
    out: &mut Vec<EntityVertex>,
    border: &rc_hud::vanilla_systems::WorldBorderState,
    cam_pos: Vec3,
) {
    if !border.active {
        return;
    }
    const VIEW_DIST: f32 = 48.0;
    const SPAN_HALF: f32 = 56.0;
    let half = (border.diameter * 0.5) as f32;
    let cx = border.center_x as f32;
    let cz = border.center_z as f32;
    let min_x = cx - half;
    let max_x = cx + half;
    let min_z = cz - half;
    let max_z = cz + half;
    let y0 = (cam_pos.y - 48.0).max(-64.0);
    let y1 = (cam_pos.y + 48.0).min(320.0);
    let color = border.wall_color_rgb();

    let push_quad = |out: &mut Vec<EntityVertex>,
                     p0: [f32; 3],
                     p1: [f32; 3],
                     p2: [f32; 3],
                     p3: [f32; 3],
                     u0: f32,
                     u1: f32,
                     fade: f32| {
        let v0 = y0 * 0.25;
        let v1 = y1 * 0.25;
        let normal = [fade, 0.0, 0.0];
        let mk = |pos: [f32; 3], uv: [f32; 2]| EntityVertex {
            pos,
            normal,
            color,
            uv,
            tex_mode: 10u32,
            tex_id: 0,
        };
        out.push(mk(p0, [u0, v0]));
        out.push(mk(p1, [u1, v0]));
        out.push(mk(p2, [u1, v1]));
        out.push(mk(p0, [u0, v0]));
        out.push(mk(p2, [u1, v1]));
        out.push(mk(p3, [u0, v1]));
    };

    // East wall (+X) & West wall (-X)
    for wall_x in [min_x, max_x] {
        let dist = (cam_pos.x - wall_x).abs();
        if dist < VIEW_DIST {
            let z0 = (cam_pos.z - SPAN_HALF).max(min_z);
            let z1 = (cam_pos.z + SPAN_HALF).min(max_z);
            if z1 > z0 {
                let fade = ((VIEW_DIST - dist) / VIEW_DIST).clamp(0.0, 1.0);
                push_quad(
                    out,
                    [wall_x, y0, z0],
                    [wall_x, y0, z1],
                    [wall_x, y1, z1],
                    [wall_x, y1, z0],
                    z0 * 0.25,
                    z1 * 0.25,
                    fade,
                );
            }
        }
    }

    // South wall (+Z) & North wall (-Z)
    for wall_z in [min_z, max_z] {
        let dist = (cam_pos.z - wall_z).abs();
        if dist < VIEW_DIST {
            let x0 = (cam_pos.x - SPAN_HALF).max(min_x);
            let x1 = (cam_pos.x + SPAN_HALF).min(max_x);
            if x1 > x0 {
                let fade = ((VIEW_DIST - dist) / VIEW_DIST).clamp(0.0, 1.0);
                push_quad(
                    out,
                    [x0, y0, wall_z],
                    [x1, y0, wall_z],
                    [x1, y1, wall_z],
                    [x0, y1, wall_z],
                    x0 * 0.25,
                    x1 * 0.25,
                    fade,
                );
            }
        }
    }
}

/// N44 (v213): Resolve Vanilla entity AABB `(width, height)` adjusted for posture flags
/// (`0x02` sneaking, `0x80` elytra gliding) for `F3+B` hitbox + eye-height + look-ray overlays.
pub fn entity_hitbox_aabb(
    entity_kind: EntityKind,
    metadata_flags: u8,
    fallback_w: f32,
    fallback_h: f32,
) -> (f32, f32) {
    let (w, base_h) = match entity_kind {
        EntityKind::EnderDragon => (16.0, 8.0),
        EntityKind::Ghast | EntityKind::HappyGhast => (4.0, 4.0),
        EntityKind::Player => (0.6, 1.8),
        EntityKind::Zombie | EntityKind::Husk | EntityKind::Drowned => (0.6, 1.95),
        _ => (fallback_w, fallback_h),
    };
    let h = if (metadata_flags & 0x80) != 0 {
        0.6 // Elytra gliding posture
    } else if (metadata_flags & 0x02) != 0 {
        base_h * 0.83 // Sneaking posture
    } else {
        base_h
    };
    (w.max(0.25), h.max(0.25))
}

#[cfg(test)]
mod tests;
