//! Pure-Vanilla Sound Material, Cave/Nether Ambience, Underwater Low-Pass & Note Block / Jukebox Engine.

#![allow(dead_code)]

use rc_world::dimension::Dimension;
use rc_world::{BlockStateId, blocks};

/// Vanilla block sound material groups (distinct pitch, grain, and volume envelopes).
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum BlockSoundMaterial {
    Grass,
    Stone,
    Wood,
    Sand,
    Snow,
    Glass,
    Metal,
    Water,
}

impl BlockSoundMaterial {
    pub fn from_block(id: BlockStateId) -> Self {
        use blocks::*;
        match id {
            GRASS | DIRT | OAK_LEAVES | TALL_GRASS | POPPY => Self::Grass,
            OAK_LOG | OAK_PLANKS | OAK_SLAB | CRAFTING_TABLE | CHEST | OAK_DOOR_CLOSED
            | OAK_DOOR_OPEN | RED_BED | TORCH | REDSTONE_TORCH | LEVER_OFF | LEVER_ON => Self::Wood,
            SAND | SOUL_SAND => Self::Sand,
            GLASS | GLOWSTONE | REDSTONE_LAMP_OFF | REDSTONE_LAMP_ON | NETHER_PORTAL => Self::Glass,
            WATER => Self::Water,
            PISTON_OFF | PISTON_EXTENDED => Self::Metal,
            _ => Self::Stone,
        }
    }

    /// Base synthesis profile `(base_freq_hz, decay_ms, noise_mix)`.
    pub fn acoustic_profile(self) -> (f32, f32, f32) {
        match self {
            Self::Grass => (140.0, 55.0, 0.72),
            Self::Stone => (210.0, 48.0, 0.45),
            Self::Wood => (290.0, 62.0, 0.28),
            Self::Sand => (165.0, 75.0, 0.85),
            Self::Snow => (190.0, 68.0, 0.80),
            Self::Glass => (1180.0, 95.0, 0.35),
            Self::Metal => (620.0, 120.0, 0.18),
            Self::Water => (340.0, 110.0, 0.65),
        }
    }
}

/// N33 (v202): Action kind for a block sound group (`break`/`step`/`place`/`hit`/`fall`).
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
pub enum BlockSoundKind {
    Break,
    Step,
    Place,
    Hit,
    Fall,
}

/// N33 (v202): Complete 19-material Vanilla BlockSoundGroup mapping canonical 26.4.1 block names
/// to exact `sounds.json` events (`break`/`step`/`place`/`hit`/`fall`) + fallback SFX.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
pub enum BlockSoundGroup {
    Stone,
    Deepslate,
    Wood,
    CherryWood,
    BambooWood,
    Grass,
    Sand,
    Gravel,
    Snow,
    Wool,
    Glass,
    Metal,
    Copper,
    Amethyst,
    Netherrack,
    SoulSand,
    Slime,
    Honey,
    Coral,
}

impl BlockSoundGroup {
    /// Resolve the Vanilla sound group from a canonical block name (with or without `minecraft:`).
    pub fn from_block_name(raw: &str) -> Self {
        let name = raw.strip_prefix("minecraft:").unwrap_or(raw);
        if name.contains("deepslate") || name.contains("tuff") {
            Self::Deepslate
        } else if name.contains("cherry_") {
            Self::CherryWood
        } else if name.contains("bamboo") {
            Self::BambooWood
        } else if name.contains("copper") {
            Self::Copper
        } else if name.contains("amethyst") {
            Self::Amethyst
        } else if name.contains("soul_sand") || name.contains("soul_soil") {
            Self::SoulSand
        } else if name.contains("netherrack")
            || name.contains("nether_bricks")
            || name.contains("nylium")
            || name.contains("crimson_nylium")
            || name.contains("warped_nylium")
        {
            Self::Netherrack
        } else if name.contains("slime") {
            Self::Slime
        } else if name.contains("honey") {
            Self::Honey
        } else if name.contains("coral") {
            Self::Coral
        } else if name.contains("wool") || name.contains("carpet") || name.contains("bed") {
            Self::Wool
        } else if name.contains("snow") || name.contains("powder_snow") {
            Self::Snow
        } else if name.contains("gravel")
            || name.contains("dirt")
            || name.contains("mud")
            || name.contains("clay")
        {
            if name.contains("gravel") {
                Self::Gravel
            } else {
                Self::Grass
            }
        } else if name.contains("sand") {
            Self::Sand
        } else if name.contains("glass")
            || name.contains("ice")
            || name.contains("glowstone")
            || name.contains("lantern")
            || name.contains("beacon")
            || name.contains("lamp")
        {
            Self::Glass
        } else if name.contains("iron_")
            || name.contains("gold_")
            || name.contains("diamond_block")
            || name.contains("emerald_block")
            || name.contains("netherite")
            || name.contains("anvil")
            || name.contains("chain")
            || name.contains("hopper")
            || name.contains("cauldron")
            || name.contains("rail")
            || name.contains("piston")
        {
            Self::Metal
        } else if name.contains("grass")
            || name.contains("leaves")
            || name.contains("moss")
            || name.contains("azalea")
            || name.contains("flower")
            || name.contains("poppy")
            || name.contains("dandelion")
            || name.contains("sapling")
            || name.contains("vine")
            || name.contains("crop")
            || name.contains("wheat")
            || name.contains("fern")
            || name.contains("bush")
        {
            Self::Grass
        } else if name.contains("wood")
            || name.contains("log")
            || name.contains("planks")
            || name.contains("oak")
            || name.contains("spruce")
            || name.contains("birch")
            || name.contains("jungle")
            || name.contains("acacia")
            || name.contains("mangrove")
            || name.contains("crimson")
            || name.contains("warped")
            || name.contains("chest")
            || name.contains("barrel")
            || name.contains("crafting_table")
            || name.contains("bookshelf")
            || name.contains("sign")
            || name.contains("door")
            || name.contains("trapdoor")
            || name.contains("fence")
            || name.contains("ladder")
            || name.contains("torch")
            || name.contains("lectern")
            || name.contains("composter")
        {
            Self::Wood
        } else {
            Self::Stone
        }
    }

    /// Return the exact Vanilla `sounds.json` event key for `(self, kind)`.
    pub fn event_id(self, kind: BlockSoundKind) -> &'static str {
        match (self, kind) {
            (Self::Stone, BlockSoundKind::Break) => "minecraft:block.stone.break",
            (Self::Stone, BlockSoundKind::Step) => "minecraft:block.stone.step",
            (Self::Stone, BlockSoundKind::Place) => "minecraft:block.stone.place",
            (Self::Stone, BlockSoundKind::Hit) => "minecraft:block.stone.hit",
            (Self::Stone, BlockSoundKind::Fall) => "minecraft:block.stone.fall",

            (Self::Deepslate, BlockSoundKind::Break) => "minecraft:block.deepslate.break",
            (Self::Deepslate, BlockSoundKind::Step) => "minecraft:block.deepslate.step",
            (Self::Deepslate, BlockSoundKind::Place) => "minecraft:block.deepslate.place",
            (Self::Deepslate, BlockSoundKind::Hit) => "minecraft:block.deepslate.hit",
            (Self::Deepslate, BlockSoundKind::Fall) => "minecraft:block.deepslate.fall",

            (Self::Wood, BlockSoundKind::Break) => "minecraft:block.wood.break",
            (Self::Wood, BlockSoundKind::Step) => "minecraft:block.wood.step",
            (Self::Wood, BlockSoundKind::Place) => "minecraft:block.wood.place",
            (Self::Wood, BlockSoundKind::Hit) => "minecraft:block.wood.hit",
            (Self::Wood, BlockSoundKind::Fall) => "minecraft:block.wood.fall",

            (Self::CherryWood, BlockSoundKind::Break) => "minecraft:block.cherry_wood.break",
            (Self::CherryWood, BlockSoundKind::Step) => "minecraft:block.cherry_wood.step",
            (Self::CherryWood, BlockSoundKind::Place) => "minecraft:block.cherry_wood.place",
            (Self::CherryWood, BlockSoundKind::Hit) => "minecraft:block.cherry_wood.hit",
            (Self::CherryWood, BlockSoundKind::Fall) => "minecraft:block.cherry_wood.fall",

            (Self::BambooWood, BlockSoundKind::Break) => "minecraft:block.bamboo_wood.break",
            (Self::BambooWood, BlockSoundKind::Step) => "minecraft:block.bamboo_wood.step",
            (Self::BambooWood, BlockSoundKind::Place) => "minecraft:block.bamboo_wood.place",
            (Self::BambooWood, BlockSoundKind::Hit) => "minecraft:block.bamboo_wood.hit",
            (Self::BambooWood, BlockSoundKind::Fall) => "minecraft:block.bamboo_wood.fall",

            (Self::Grass, BlockSoundKind::Break) => "minecraft:block.grass.break",
            (Self::Grass, BlockSoundKind::Step) => "minecraft:block.grass.step",
            (Self::Grass, BlockSoundKind::Place) => "minecraft:block.grass.place",
            (Self::Grass, BlockSoundKind::Hit) => "minecraft:block.grass.hit",
            (Self::Grass, BlockSoundKind::Fall) => "minecraft:block.grass.fall",

            (Self::Sand, BlockSoundKind::Break) => "minecraft:block.sand.break",
            (Self::Sand, BlockSoundKind::Step) => "minecraft:block.sand.step",
            (Self::Sand, BlockSoundKind::Place) => "minecraft:block.sand.place",
            (Self::Sand, BlockSoundKind::Hit) => "minecraft:block.sand.hit",
            (Self::Sand, BlockSoundKind::Fall) => "minecraft:block.sand.fall",

            (Self::Gravel, BlockSoundKind::Break) => "minecraft:block.gravel.break",
            (Self::Gravel, BlockSoundKind::Step) => "minecraft:block.gravel.step",
            (Self::Gravel, BlockSoundKind::Place) => "minecraft:block.gravel.place",
            (Self::Gravel, BlockSoundKind::Hit) => "minecraft:block.gravel.hit",
            (Self::Gravel, BlockSoundKind::Fall) => "minecraft:block.gravel.fall",

            (Self::Snow, BlockSoundKind::Break) => "minecraft:block.snow.break",
            (Self::Snow, BlockSoundKind::Step) => "minecraft:block.snow.step",
            (Self::Snow, BlockSoundKind::Place) => "minecraft:block.snow.place",
            (Self::Snow, BlockSoundKind::Hit) => "minecraft:block.snow.hit",
            (Self::Snow, BlockSoundKind::Fall) => "minecraft:block.snow.fall",

            (Self::Wool, BlockSoundKind::Break) => "minecraft:block.wool.break",
            (Self::Wool, BlockSoundKind::Step) => "minecraft:block.wool.step",
            (Self::Wool, BlockSoundKind::Place) => "minecraft:block.wool.place",
            (Self::Wool, BlockSoundKind::Hit) => "minecraft:block.wool.hit",
            (Self::Wool, BlockSoundKind::Fall) => "minecraft:block.wool.fall",

            (Self::Glass, BlockSoundKind::Break) => "minecraft:block.glass.break",
            (Self::Glass, BlockSoundKind::Step) => "minecraft:block.glass.step",
            (Self::Glass, BlockSoundKind::Place) => "minecraft:block.glass.place",
            (Self::Glass, BlockSoundKind::Hit) => "minecraft:block.glass.hit",
            (Self::Glass, BlockSoundKind::Fall) => "minecraft:block.glass.fall",

            (Self::Metal, BlockSoundKind::Break) => "minecraft:block.metal.break",
            (Self::Metal, BlockSoundKind::Step) => "minecraft:block.metal.step",
            (Self::Metal, BlockSoundKind::Place) => "minecraft:block.metal.place",
            (Self::Metal, BlockSoundKind::Hit) => "minecraft:block.metal.hit",
            (Self::Metal, BlockSoundKind::Fall) => "minecraft:block.metal.fall",

            (Self::Copper, BlockSoundKind::Break) => "minecraft:block.copper.break",
            (Self::Copper, BlockSoundKind::Step) => "minecraft:block.copper.step",
            (Self::Copper, BlockSoundKind::Place) => "minecraft:block.copper.place",
            (Self::Copper, BlockSoundKind::Hit) => "minecraft:block.copper.hit",
            (Self::Copper, BlockSoundKind::Fall) => "minecraft:block.copper.fall",

            (Self::Amethyst, BlockSoundKind::Break) => "minecraft:block.amethyst_block.break",
            (Self::Amethyst, BlockSoundKind::Step) => "minecraft:block.amethyst_block.step",
            (Self::Amethyst, BlockSoundKind::Place) => "minecraft:block.amethyst_block.place",
            (Self::Amethyst, BlockSoundKind::Hit) => "minecraft:block.amethyst_block.hit",
            (Self::Amethyst, BlockSoundKind::Fall) => "minecraft:block.amethyst_block.fall",

            (Self::Netherrack, BlockSoundKind::Break) => "minecraft:block.netherrack.break",
            (Self::Netherrack, BlockSoundKind::Step) => "minecraft:block.netherrack.step",
            (Self::Netherrack, BlockSoundKind::Place) => "minecraft:block.netherrack.place",
            (Self::Netherrack, BlockSoundKind::Hit) => "minecraft:block.netherrack.hit",
            (Self::Netherrack, BlockSoundKind::Fall) => "minecraft:block.netherrack.fall",

            (Self::SoulSand, BlockSoundKind::Break) => "minecraft:block.soul_sand.break",
            (Self::SoulSand, BlockSoundKind::Step) => "minecraft:block.soul_sand.step",
            (Self::SoulSand, BlockSoundKind::Place) => "minecraft:block.soul_sand.place",
            (Self::SoulSand, BlockSoundKind::Hit) => "minecraft:block.soul_sand.hit",
            (Self::SoulSand, BlockSoundKind::Fall) => "minecraft:block.soul_sand.fall",

            (Self::Slime, BlockSoundKind::Break) => "minecraft:block.slime_block.break",
            (Self::Slime, BlockSoundKind::Step) => "minecraft:block.slime_block.step",
            (Self::Slime, BlockSoundKind::Place) => "minecraft:block.slime_block.place",
            (Self::Slime, BlockSoundKind::Hit) => "minecraft:block.slime_block.hit",
            (Self::Slime, BlockSoundKind::Fall) => "minecraft:block.slime_block.fall",

            (Self::Honey, BlockSoundKind::Break) => "minecraft:block.honey_block.break",
            (Self::Honey, BlockSoundKind::Step) => "minecraft:block.honey_block.step",
            (Self::Honey, BlockSoundKind::Place) => "minecraft:block.honey_block.place",
            (Self::Honey, BlockSoundKind::Hit) => "minecraft:block.honey_block.hit",
            (Self::Honey, BlockSoundKind::Fall) => "minecraft:block.honey_block.fall",

            (Self::Coral, BlockSoundKind::Break) => "minecraft:block.coral_block.break",
            (Self::Coral, BlockSoundKind::Step) => "minecraft:block.coral_block.step",
            (Self::Coral, BlockSoundKind::Place) => "minecraft:block.coral_block.place",
            (Self::Coral, BlockSoundKind::Hit) => "minecraft:block.coral_block.hit",
            (Self::Coral, BlockSoundKind::Fall) => "minecraft:block.coral_block.fall",
        }
    }

    /// Fallback basic SFX when full `sounds.json` object assets have not been extracted yet.
    pub fn fallback_sfx(self, kind: BlockSoundKind) -> crate::audio::SoundEvent {
        use crate::audio::SoundEvent;
        match kind {
            BlockSoundKind::Place => SoundEvent::PlaceBlock,
            BlockSoundKind::Step | BlockSoundKind::Fall => match self {
                Self::Wood | Self::CherryWood | Self::BambooWood => SoundEvent::StepWood,
                Self::Grass | Self::Wool | Self::Snow | Self::Slime | Self::Honey => {
                    SoundEvent::StepGrass
                }
                Self::Sand | Self::Gravel | Self::SoulSand => SoundEvent::StepSand,
                _ => SoundEvent::StepStone,
            },
            BlockSoundKind::Break | BlockSoundKind::Hit => match self {
                Self::Wood | Self::CherryWood | Self::BambooWood => SoundEvent::BreakWood,
                Self::Grass | Self::Wool | Self::Snow | Self::Slime | Self::Honey => {
                    SoundEvent::BreakGrass
                }
                Self::Sand | Self::Gravel | Self::SoulSand => SoundEvent::BreakSand,
                Self::Glass | Self::Amethyst => SoundEvent::BreakGlass,
                _ => SoundEvent::BreakStone,
            },
        }
    }

    /// True if a block inside the player's feet cell (e.g. carpet, snow layer, moss carpet)
    /// overrides the step sound of the solid block beneath it.
    pub fn is_surface_step_override(raw: &str) -> bool {
        let name = raw.strip_prefix("minecraft:").unwrap_or(raw);
        name.contains("carpet") || name == "snow" || name.contains("pressure_plate")
    }
}

/// Vanilla Note Block 16 instruments determined by the block directly underneath.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum NoteBlockInstrument {
    Harp,
    Bass,
    Snare,
    Hat,
    BaseDrum,
    Bell,
    Flute,
    Chime,
    Guitar,
    Xylophone,
    IronXylophone,
    CowBell,
    Didgeridoo,
    Bit,
    Banjo,
    Pling,
    /// 26.1 Copper Block Trumpet instruments (timbre varies by oxidation level).
    Trumpet,
    TrumpetExposed,
    TrumpetWeathered,
    TrumpetOxidized,
}

impl NoteBlockInstrument {
    /// Resolve Note Block instrument from the canonical block name directly underneath (including 26.1 Copper Trumpet).
    pub fn from_block_name(short: &str) -> Self {
        match short {
            "copper_block" | "cut_copper" | "chiseled_copper" | "waxed_copper_block" => {
                Self::Trumpet
            }
            "exposed_copper" | "exposed_cut_copper" | "waxed_exposed_copper" => {
                Self::TrumpetExposed
            }
            "weathered_copper" | "weathered_cut_copper" | "waxed_weathered_copper" => {
                Self::TrumpetWeathered
            }
            "oxidized_copper" | "oxidized_cut_copper" | "waxed_oxidized_copper" => {
                Self::TrumpetOxidized
            }
            "gold_block" => Self::Bell,
            "clay" => Self::Flute,
            "packed_ice" => Self::Chime,
            "bone_block" => Self::Xylophone,
            "iron_block" => Self::IronXylophone,
            "soul_sand" => Self::CowBell,
            "pumpkin" => Self::Didgeridoo,
            "emerald_block" => Self::Bit,
            "hay_block" => Self::Banjo,
            "glowstone" => Self::Pling,
            s if s.ends_with("_wool") => Self::Guitar,
            s if s.contains("sand") || s.contains("gravel") => Self::Snare,
            s if s.contains("glass") => Self::Hat,
            s if s.contains("planks") || s.contains("log") || s.contains("wood") => Self::Bass,
            s if s.contains("stone") || s.contains("deepslate") || s.contains("bricks") => {
                Self::BaseDrum
            }
            _ => Self::Harp,
        }
    }
}

/// Exact Vanilla Note Block 25-semitone frequency (`note = 0..=24`, F#3 = 185 Hz to F#5 = 740 Hz).
#[inline]
pub fn note_block_frequency_hz(note: u8) -> f32 {
    let clamped = note.min(24) as f32;
    369.9944 * 2.0f32.powf((clamped - 12.0) / 12.0)
}

/// Vanilla Cave / Nether ambience & Jukebox playback tracker + underwater low-pass state.
#[derive(Clone, Debug)]
pub struct VanillaAmbienceState {
    pub cave_mood: f32,
    pub nether_timer_secs: f32,
    pub underwater_lowpass: f32,
    pub active_jukebox_disc: Option<&'static str>,
    pub jukebox_pos: Option<[i32; 3]>,
}

impl Default for VanillaAmbienceState {
    fn default() -> Self {
        Self {
            cave_mood: 0.0,
            nether_timer_secs: 18.0,
            underwater_lowpass: 0.0,
            active_jukebox_disc: None,
            jukebox_pos: None,
        }
    }
}

impl VanillaAmbienceState {
    /// Advance ambience timers at frame dt; returns an ambient cue label if a cave/nether sound should trigger.
    pub fn step(
        &mut self,
        dt: f32,
        dimension: Dimension,
        sky_light: u8,
        underwater: bool,
    ) -> Option<&'static str> {
        let target_lp = if underwater { 1.0 } else { 0.0 };
        self.underwater_lowpass +=
            (target_lp - self.underwater_lowpass) * (dt * 6.0).clamp(0.0, 1.0);

        if dimension == Dimension::Nether {
            self.nether_timer_secs -= dt;
            if self.nether_timer_secs <= 0.0 {
                self.nether_timer_secs = 28.0;
                return Some("Nether wastes ambience");
            }
        } else if dimension == Dimension::Overworld && sky_light <= 2 {
            // Vanilla Cave Mood accumulates in dark enclosed spaces and triggers eerie ambience at 1.0
            self.cave_mood = (self.cave_mood + dt * 0.025).min(1.0);
            if self.cave_mood >= 1.0 {
                self.cave_mood = 0.0;
                return Some("Eerie cave noise");
            }
        } else {
            self.cave_mood = (self.cave_mood - dt * 0.05).max(0.0);
        }
        None
    }

    pub fn play_jukebox(&mut self, pos: [i32; 3], disc_name: &'static str) {
        self.jukebox_pos = Some(pos);
        self.active_jukebox_disc = Some(disc_name);
    }

    pub fn stop_jukebox(&mut self) {
        self.jukebox_pos = None;
        self.active_jukebox_disc = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn note_block_octave_is_exact_2x() {
        let low = note_block_frequency_hz(0);
        let mid = note_block_frequency_hz(12);
        let high = note_block_frequency_hz(24);
        assert!((mid / low - 2.0).abs() < 0.001);
        assert!((high / mid - 2.0).abs() < 0.001);
    }

    #[test]
    fn sound_materials_match_canonical_blocks() {
        assert_eq!(
            BlockSoundMaterial::from_block(blocks::GRASS),
            BlockSoundMaterial::Grass
        );
        assert_eq!(
            BlockSoundMaterial::from_block(blocks::STONE),
            BlockSoundMaterial::Stone
        );
        assert_eq!(
            BlockSoundMaterial::from_block(blocks::OAK_PLANKS),
            BlockSoundMaterial::Wood
        );
        assert_eq!(
            BlockSoundMaterial::from_block(blocks::SAND),
            BlockSoundMaterial::Sand
        );
        assert_eq!(
            BlockSoundMaterial::from_block(blocks::GLASS),
            BlockSoundMaterial::Glass
        );
        assert_eq!(
            BlockSoundMaterial::from_block(blocks::WATER),
            BlockSoundMaterial::Water
        );
    }
}
