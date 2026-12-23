//! Java Edition `26.4.1` (Protocol 779) Configuration Registries, Block Tags,
//! Cross-Server Cookies, Server Links (`0x7D`) & Sound Event -> Subtitle Mapping.

use std::collections::{HashMap, HashSet};

/// Biome atmosphere entry synced via `RegistryData (0x07)`.
#[derive(Clone, Debug)]
pub struct BiomeAtmosphere {
    pub id: String,
    pub sky_color: [f32; 3],
    pub fog_color: [f32; 3],
    pub water_color: [f32; 3],
    pub grass_color: Option<[f32; 3]>,
    pub foliage_color: Option<[f32; 3]>,
    pub temperature: f32,
}

/// Convert packed 24-bit sRGB integer (`0xRRGGBB`) to linear RGB `[f32; 3]`.
#[inline]
pub fn srgb_u32_to_linear(rgb: u32) -> [f32; 3] {
    let r = (((rgb >> 16) & 0xFF) as f32 / 255.0).powf(2.2);
    let g = (((rgb >> 8) & 0xFF) as f32 / 255.0).powf(2.2);
    let b = ((rgb & 0xFF) as f32 / 255.0).powf(2.2);
    [r, g, b]
}

/// Parse a `#RRGGBB` or `RRGGBB` hex color string from Java `26.4.1` biome NBT.
#[inline]
pub fn parse_biome_color_str(s: &str) -> Option<u32> {
    let trimmed = s.trim().strip_prefix('#').unwrap_or(s.trim());
    if trimmed.len() == 6 {
        u32::from_str_radix(trimmed, 16).ok()
    } else {
        None
    }
}

/// Server link shown in Pause Menu (`ServerLinks 0x7D`).
#[derive(Clone, Debug)]
pub struct ServerLinkEntry {
    pub label: String,
    pub url: String,
}

/// Stores Configuration-phase registries (`RegistryData`), block/fluid tags (`UpdateTags`),
/// cross-server Velocity/Bungee cookies (`CookieStore`), and `ServerLinks`.
#[derive(Clone, Debug, Default)]
pub struct VanillaRegistryStore {
    pub biomes: HashMap<String, BiomeAtmosphere>,
    pub registry_entries: HashMap<String, Vec<String>>,
    pub block_tags: HashMap<String, HashSet<i32>>,
    pub cookies: HashMap<String, Vec<u8>>,
    pub server_links: Vec<ServerLinkEntry>,
}

impl VanillaRegistryStore {
    pub fn register_registry_entries(&mut self, registry_id: String, entries: Vec<String>) {
        self.registry_entries.insert(registry_id, entries);
    }

    pub fn register_biome(&mut self, id: String, atmo: BiomeAtmosphere) {
        self.biomes.insert(id, atmo);
    }

    pub fn registry_entry_count(&self, registry_id: &str) -> usize {
        self.registry_entries.get(registry_id).map(|v| v.len()).unwrap_or(0)
    }

    pub fn register_tag(&mut self, tag_name: String, ids: Vec<i32>) {
        self.block_tags
            .entry(tag_name)
            .or_default()
            .extend(ids);
    }

    pub fn block_has_tag(&self, tag_name: &str, block_id: i32) -> bool {
        self.block_tags
            .get(tag_name)
            .map(|set| set.contains(&block_id))
            .unwrap_or(false)
    }

    pub fn store_cookie(&mut self, key: String, payload: Vec<u8>) {
        self.cookies.insert(key, payload);
    }

    pub fn get_cookie(&self, key: &str) -> Option<&[u8]> {
        self.cookies.get(key).map(|v| v.as_slice())
    }
}

/// Java Edition `PlayerChat (0x3B)` cryptographic trust status bar (Green / Yellow / Gray).
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum ChatTrustLevel {
    Verified,
    Modified,
    UnverifiedSystem,
}

impl ChatTrustLevel {
    pub fn bar_color(self) -> [f32; 4] {
        match self {
            Self::Verified => [0.22, 0.85, 0.36, 1.0],
            Self::Modified => [0.95, 0.78, 0.22, 1.0],
            Self::UnverifiedSystem => [0.55, 0.58, 0.62, 1.0],
        }
    }
}

/// Map canonical Vanilla sound event identifiers to authentic Java Edition accessibility subtitles.
pub fn map_vanilla_sound_subtitle(event_name: &str) -> &'static str {
    let key = event_name.strip_prefix("minecraft:").unwrap_or(event_name);
    match key {
        "entity.creeper.primed" => "Creeper hisses",
        "entity.generic.explode" => "Explosion",
        "entity.ender_dragon.growl" => "Ender Dragon growls",
        "entity.ender_dragon.flap" => "Dragon flaps",
        "entity.wither.spawn" => "Wither released",
        "entity.warden.heartbeat" => "Warden heart beats",
        "entity.warden.sonic_boom" => "Warden booms",
        "entity.skeleton.ambient" => "Skeleton rattles",
        "entity.zombie.ambient" => "Zombie groans",
        "entity.enderman.stare" => "Enderman cries out",
        "entity.ghast.warn" => "Ghast shrieks",
        "entity.blaze.ambient" => "Blaze breathes",
        "entity.villager.ambient" => "Villager mumbles",
        "entity.player.hurt" => "Player hurts",
        "entity.player.levelup" => "Player dings",
        "entity.arrow.shoot" => "Arrow fired",
        "entity.arrow.hit_player" => "Arrow hits",
        "entity.item.pickup" => "Item plops",
        "block.chest.open" => "Chest opens",
        "block.chest.close" => "Chest closes",
        "block.portal.ambient" | "block.portal.travel" => "Portal whooshes",
        "block.anvil.use" => "Anvil used",
        "block.enchantment_table.use" => "Enchanting Table used",
        "block.beacon.activate" => "Beacon activates",
        "block.bell.use" => "Bell rings",
        "block.piston.extend" => "Piston extends",
        "block.piston.contract" => "Piston retracts",
        "block.wooden_door.open" | "block.iron_door.open" => "Door opens",
        "block.wooden_door.close" | "block.iron_door.close" => "Door closes",
        "block.lava.pop" => "Lava pops",
        "block.water.ambient" => "Water flows",
        "item.totem.use" => "Totem activates",
        "item.shield.block" => "Shield blocks",
        "item.elytra.flying" => "Elytra swooshes",
        "item.flintandsteel.use" => "Flint and Steel clicks",
        "weather.rain" => "Rain falls",
        "entity.lightning_bolt.thunder" => "Thunder roars",
        _ => "Sound",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sound_subtitle_and_cookie_registry_work() {
        assert_eq!(map_vanilla_sound_subtitle("minecraft:entity.creeper.primed"), "Creeper hisses");
        assert_eq!(map_vanilla_sound_subtitle("item.totem.use"), "Totem activates");

        let mut reg = VanillaRegistryStore::default();
        reg.register_tag("minecraft:climbable".to_owned(), vec![65, 106]);
        assert!(reg.block_has_tag("minecraft:climbable", 65));
        reg.register_registry_entries(
            "minecraft:worldgen/biome".to_owned(),
            vec!["minecraft:plains".to_owned(), "minecraft:desert".to_owned()],
        );
        assert_eq!(reg.registry_entry_count("minecraft:worldgen/biome"), 2);
        reg.store_cookie("proxy:route".to_owned(), b"lobby-1".to_vec());
        assert_eq!(reg.get_cookie("proxy:route"), Some(b"lobby-1".as_slice()));
    }
}
