//! Pure-Vanilla Sound Material, Cave/Nether Ambience, Underwater Low-Pass & Note Block / Jukebox Engine.

use rc_world::dimension::Dimension;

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
    pub fn fallback_sfx(self, kind: BlockSoundKind) -> crate::SoundEvent {
        use crate::SoundEvent;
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

/// Vanilla Cave / Nether ambience & Jukebox playback tracker + underwater low-pass state.
#[derive(Clone, Debug)]
pub struct VanillaAmbienceState {
    pub cave_mood: f32,
    pub nether_timer_secs: f32,
    pub underwater_lowpass: f32,
}

impl Default for VanillaAmbienceState {
    fn default() -> Self {
        Self {
            cave_mood: 0.0,
            nether_timer_secs: 18.0,
            underwater_lowpass: 0.0,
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

}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn block_sound_group_maps_canonical_blocks_and_events() {
        assert_eq!(BlockSoundGroup::from_block_name("minecraft:oak_planks"), BlockSoundGroup::Wood);
        assert_eq!(BlockSoundGroup::from_block_name("minecraft:stone"), BlockSoundGroup::Stone);
        assert_eq!(BlockSoundGroup::from_block_name("minecraft:grass_block"), BlockSoundGroup::Grass);
        assert_eq!(
            BlockSoundGroup::Wood.event_id(BlockSoundKind::Break),
            "minecraft:block.wood.break"
        );
    }
}
