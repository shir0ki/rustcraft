//! Java Edition `26.4.1` (Protocol 779) Configuration Registries, Block Tags,
//! Cross-Server Cookies, Server Links (`0x7D`) & Sound Event -> Subtitle Mapping.

use std::collections::{HashMap, HashSet};

use crate::nbt::{read_nbt_color_field, skip_nbt_payload};
use crate::{ProtoError, read_string, read_varint};

/// Normalize a Minecraft resource location to canonical `minecraft:<path>` form
/// when no namespace colon is present.
#[inline]
pub fn normalize_resource_id(id: &str) -> String {
    let trimmed = id.trim();
    if trimmed.contains(':') {
        trimmed.to_owned()
    } else {
        format!("minecraft:{trimmed}")
    }
}

/// Biome atmosphere entry synced via `RegistryData (0x07)`.
/// Kept backwards-compatible with existing `rc-proto::nbt` and `rc-app` callers.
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

/// Full dynamic `minecraft:worldgen/biome` entry parsed from Java `26.4.1` `RegistryData`.
#[derive(Clone, Debug, PartialEq)]
pub struct BiomeRegistryEntry {
    pub network_id: i32,
    pub id: String,
    pub sky_color: [f32; 3],
    pub fog_color: [f32; 3],
    pub water_color: [f32; 3],
    pub water_fog_color: [f32; 3],
    pub foliage_color: Option<[f32; 3]>,
    pub dry_foliage_color: Option<[f32; 3]>,
    pub grass_color: Option<[f32; 3]>,
    pub has_precipitation: bool,
    pub temperature: f32,
    pub downfall: f32,
}

impl BiomeRegistryEntry {
    /// Default vanilla Overworld Plains-like biome entry used when optional NBT fields are absent.
    pub fn vanilla_default(id: String, network_id: i32) -> Self {
        Self {
            network_id,
            id,
            sky_color: srgb_u32_to_linear(0x78A7FF),
            fog_color: srgb_u32_to_linear(0xC0D8FF),
            water_color: srgb_u32_to_linear(0x3F76E4),
            water_fog_color: srgb_u32_to_linear(0x050533),
            foliage_color: None,
            dry_foliage_color: None,
            grass_color: None,
            has_precipitation: true,
            temperature: 0.8,
            downfall: 0.4,
        }
    }

    /// Project to the legacy `BiomeAtmosphere` view for backwards-compatible callers.
    pub fn to_atmosphere(&self) -> BiomeAtmosphere {
        BiomeAtmosphere {
            id: self.id.clone(),
            sky_color: self.sky_color,
            fog_color: self.fog_color,
            water_color: self.water_color,
            grass_color: self.grass_color,
            foliage_color: self.foliage_color,
            temperature: self.temperature,
        }
    }
}

/// Dynamic `minecraft:dimension_type` entry parsed from Java `26.4.1` `RegistryData`.
#[derive(Clone, Debug, PartialEq)]
pub struct DimensionTypeEntry {
    pub network_id: i32,
    pub id: String,
    pub min_y: i32,
    pub height: i32,
    pub has_skylight: bool,
    pub has_ceiling: bool,
    pub coordinate_scale: f64,
    pub ambient_light: f32,
}

impl DimensionTypeEntry {
    /// Default vanilla Overworld dimension type parameters.
    pub fn vanilla_default(id: String, network_id: i32) -> Self {
        Self {
            network_id,
            id,
            min_y: -64,
            height: 384,
            has_skylight: true,
            has_ceiling: false,
            coordinate_scale: 1.0,
            ambient_light: 0.0,
        }
    }

    /// Exclusive upper world Y bound (`min_y + height`).
    #[inline]
    pub fn max_y(&self) -> i32 {
        self.min_y.saturating_add(self.height)
    }

    /// Number of 16-block vertical chunk sections in this dimension.
    #[inline]
    pub fn section_count(&self) -> usize {
        (self.height.max(16) as usize).div_ceil(16)
    }
}

/// Dynamic `minecraft:enchantment` entry indexed by Configuration network ID.
#[derive(Clone, Debug, PartialEq)]
pub struct EnchantmentEntry {
    pub network_id: i32,
    pub id: String,
    pub description: String,
    pub max_level: i32,
    pub weight: i32,
    pub anvil_cost: i32,
}

impl EnchantmentEntry {
    pub fn vanilla_default(id: String, network_id: i32) -> Self {
        let description = humanize_resource_id(&id);
        Self {
            network_id,
            id,
            description,
            max_level: 1,
            weight: 1,
            anvil_cost: 1,
        }
    }
}

/// Dynamic `minecraft:damage_type` entry indexed by Configuration network ID.
#[derive(Clone, Debug, PartialEq)]
pub struct DamageTypeEntry {
    pub network_id: i32,
    pub id: String,
    pub message_id: String,
    pub exhaustion: f32,
    pub scaling: String,
    pub effects: Option<String>,
    pub death_message_type: Option<String>,
}

impl DamageTypeEntry {
    pub fn vanilla_default(id: String, network_id: i32) -> Self {
        let message_id = id.split(':').next_back().unwrap_or(&id).to_owned();
        Self {
            network_id,
            id,
            message_id,
            exhaustion: 0.1,
            scaling: "when_caused_by_living_non_player".to_owned(),
            effects: None,
            death_message_type: None,
        }
    }
}

/// R46: Dynamic `minecraft:painting_variant` entry indexed by Configuration network ID.
#[derive(Clone, Debug, PartialEq)]
pub struct PaintingVariantEntry {
    pub network_id: i32,
    pub id: String,
    pub asset_id: String,
    pub width: i32,
    pub height: i32,
    pub title: Option<String>,
    pub author: Option<String>,
}

impl PaintingVariantEntry {
    pub fn vanilla_default(id: String, network_id: i32) -> Self {
        Self {
            network_id,
            asset_id: id.clone(),
            id,
            width: 1,
            height: 1,
            title: None,
            author: None,
        }
    }
}

/// Summary returned after applying one `RegistryData (0x07)` packet.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RegistryApplyReport {
    pub registry_id: String,
    pub entry_count: usize,
    pub parsed_nbt_count: usize,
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
    if trimmed.len() == 6 && trimmed.bytes().all(|b| b.is_ascii_hexdigit()) {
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
    /// Per-registry tag sets keyed by `(registry_id -> tag_name -> set of protocol IDs)`.
    pub tags_by_registry: HashMap<String, HashMap<String, HashSet<i32>>>,
    pub cookies: HashMap<String, Vec<u8>>,
    pub server_links: Vec<ServerLinkEntry>,
    pub biome_entries: HashMap<String, BiomeRegistryEntry>,
    pub biome_by_id: Vec<String>,
    pub dimension_types: HashMap<String, DimensionTypeEntry>,
    pub dimension_type_by_id: Vec<String>,
    pub enchantments: Vec<EnchantmentEntry>,
    pub enchantment_id_by_name: HashMap<String, i32>,
    pub damage_types: Vec<DamageTypeEntry>,
    pub damage_type_id_by_name: HashMap<String, i32>,
    pub painting_variants: Vec<PaintingVariantEntry>,
    pub painting_variant_id_by_name: HashMap<String, i32>,
}

impl VanillaRegistryStore {
    pub fn register_registry_entries(&mut self, registry_id: String, entries: Vec<String>) {
        self.registry_entries.insert(registry_id, entries);
    }

    pub fn register_biome(&mut self, id: String, atmo: BiomeAtmosphere) {
        self.biomes.insert(id, atmo);
    }

    /// Maximum accepted network ID for dense registry lookup tables (guards against OOM).
    const MAX_NETWORK_ID: usize = 65_536;

    /// Register a full `26.4.1` biome entry, keeping `self.biomes` synchronized.
    pub fn register_biome_entry(&mut self, entry: BiomeRegistryEntry) {
        let key = normalize_resource_id(&entry.id);
        let net_id = entry.network_id;
        if net_id >= 0 && (net_id as usize) < Self::MAX_NETWORK_ID {
            let idx = net_id as usize;
            if self.biome_by_id.len() <= idx {
                self.biome_by_id.resize(idx + 1, String::new());
            } else if !self.biome_by_id[idx].is_empty() && self.biome_by_id[idx] != key {
                let prev = std::mem::take(&mut self.biome_by_id[idx]);
                self.biome_entries.remove(&prev);
                self.biomes.remove(&prev);
            }
            self.biome_by_id[idx] = key.clone();
        }
        self.biomes.insert(key.clone(), entry.to_atmosphere());
        self.biome_entries.insert(key, entry);
    }

    /// Register a `minecraft:dimension_type` entry by name and network ID.
    pub fn register_dimension_type(&mut self, entry: DimensionTypeEntry) {
        let key = normalize_resource_id(&entry.id);
        let net_id = entry.network_id;
        if net_id >= 0 && (net_id as usize) < Self::MAX_NETWORK_ID {
            let idx = net_id as usize;
            if self.dimension_type_by_id.len() <= idx {
                self.dimension_type_by_id.resize(idx + 1, String::new());
            } else if !self.dimension_type_by_id[idx].is_empty()
                && self.dimension_type_by_id[idx] != key
            {
                let prev = std::mem::take(&mut self.dimension_type_by_id[idx]);
                self.dimension_types.remove(&prev);
            }
            self.dimension_type_by_id[idx] = key.clone();
        }
        self.dimension_types.insert(key, entry);
    }

    /// Register a `minecraft:enchantment` entry by network ID and canonical name.
    pub fn register_enchantment(&mut self, entry: EnchantmentEntry) {
        if entry.network_id < 0 || (entry.network_id as usize) >= Self::MAX_NETWORK_ID {
            return;
        }
        let key = normalize_resource_id(&entry.id);
        let idx = entry.network_id as usize;
        if self.enchantments.len() <= idx {
            let start = self.enchantments.len();
            for i in start..=idx {
                self.enchantments
                    .push(EnchantmentEntry::vanilla_default(String::new(), i as i32));
            }
        } else if !self.enchantments[idx].id.is_empty() {
            let prev = normalize_resource_id(&self.enchantments[idx].id);
            if prev != key {
                self.enchantment_id_by_name.remove(&prev);
            }
        }
        self.enchantment_id_by_name.insert(key, entry.network_id);
        self.enchantments[idx] = entry;
    }

    /// Register a `minecraft:damage_type` entry by network ID and canonical name.
    pub fn register_damage_type(&mut self, entry: DamageTypeEntry) {
        if entry.network_id < 0 || (entry.network_id as usize) >= Self::MAX_NETWORK_ID {
            return;
        }
        let key = normalize_resource_id(&entry.id);
        let idx = entry.network_id as usize;
        if self.damage_types.len() <= idx {
            let start = self.damage_types.len();
            for i in start..=idx {
                self.damage_types
                    .push(DamageTypeEntry::vanilla_default(String::new(), i as i32));
            }
        } else if !self.damage_types[idx].id.is_empty() {
            let prev = normalize_resource_id(&self.damage_types[idx].id);
            if prev != key {
                self.damage_type_id_by_name.remove(&prev);
            }
        }
        self.damage_type_id_by_name.insert(key, entry.network_id);
        self.damage_types[idx] = entry;
    }

    /// Register a `minecraft:painting_variant` entry by network ID and canonical name.
    pub fn register_painting_variant(&mut self, entry: PaintingVariantEntry) {
        if entry.network_id < 0 || (entry.network_id as usize) >= Self::MAX_NETWORK_ID {
            return;
        }
        let key = normalize_resource_id(&entry.id);
        let idx = entry.network_id as usize;
        if self.painting_variants.len() <= idx {
            let start = self.painting_variants.len();
            for i in start..=idx {
                self.painting_variants
                    .push(PaintingVariantEntry::vanilla_default(
                        String::new(),
                        i as i32,
                    ));
            }
        } else if !self.painting_variants[idx].id.is_empty() {
            let prev = normalize_resource_id(&self.painting_variants[idx].id);
            if prev != key {
                self.painting_variant_id_by_name.remove(&prev);
            }
        }
        self.painting_variant_id_by_name
            .insert(key, entry.network_id);
        self.painting_variants[idx] = entry;
    }

    /// Look up a painting variant by its Configuration-phase network integer ID.
    pub fn painting_variant_by_network_id(&self, network_id: i32) -> Option<&PaintingVariantEntry> {
        let idx = usize::try_from(network_id).ok()?;
        let entry = self.painting_variants.get(idx)?;
        if entry.id.is_empty() {
            None
        } else {
            Some(entry)
        }
    }

    /// Look up a painting variant by identifier (with or without `minecraft:` prefix).
    pub fn painting_variant_by_name(&self, id: &str) -> Option<&PaintingVariantEntry> {
        let net_id = self.painting_variant_id_by_name.get(id).or_else(|| {
            self.painting_variant_id_by_name
                .get(&normalize_resource_id(id))
        })?;
        self.painting_variant_by_network_id(*net_id)
    }

    pub fn registry_entry_count(&self, registry_id: &str) -> usize {
        self.registry_entries
            .get(registry_id)
            .map(|v| v.len())
            .unwrap_or(0)
    }

    /// Resolve a network numeric ID from any Configuration-synced registry (`RegistryData`)
    /// by checking both exact `registry_id` and `"minecraft:{registry_id}"`.
    pub fn registry_entry_by_id(&self, registry_id: &str, id: i32) -> Option<&str> {
        let idx = usize::try_from(id).ok()?;
        let entries = self.registry_entries.get(registry_id).or_else(|| {
            let norm = normalize_resource_id(registry_id);
            self.registry_entries.get(&norm)
        })?;
        entries.get(idx).map(String::as_str).filter(|s| !s.is_empty())
    }

    /// Reverse lookup: resolve a canonical resource location (with or without `minecraft:`)
    /// to its numeric network ID in a synced registry table.
    pub fn registry_id_by_name(&self, registry_id: &str, entry_name: &str) -> Option<i32> {
        let entries = self.registry_entries.get(registry_id).or_else(|| {
            let norm = normalize_resource_id(registry_id);
            self.registry_entries.get(&norm)
        })?;
        let target_norm = normalize_resource_id(entry_name);
        let target_short = target_norm.strip_prefix("minecraft:").unwrap_or(&target_norm);
        entries
            .iter()
            .position(|e| {
                let s = e.strip_prefix("minecraft:").unwrap_or(e.as_str());
                s == target_short
            })
            .and_then(|idx| i32::try_from(idx).ok())
    }

    /// Dynamic `minecraft:item` network ID -> canonical resource location.
    pub fn resolve_item_name(&self, id: i32) -> Option<&str> {
        self.registry_entry_by_id("minecraft:item", id)
    }

    /// Dynamic `minecraft:sound_event` network ID -> canonical resource location.
    pub fn resolve_sound_event_name(&self, id: i32) -> Option<&str> {
        self.registry_entry_by_id("minecraft:sound_event", id)
    }

    /// Dynamic `minecraft:mob_effect` network ID -> canonical resource location.
    pub fn resolve_mob_effect_name(&self, id: i32) -> Option<&str> {
        self.registry_entry_by_id("minecraft:mob_effect", id)
    }

    /// Dynamic `minecraft:particle_type` network ID -> canonical resource location.
    pub fn resolve_particle_type_name(&self, id: i32) -> Option<&str> {
        self.registry_entry_by_id("minecraft:particle_type", id)
    }

    /// Dynamic `minecraft:attribute` network ID -> canonical resource location.
    pub fn resolve_attribute_name(&self, id: i32) -> Option<&str> {
        self.registry_entry_by_id("minecraft:attribute", id)
    }

    /// Dynamic `minecraft:menu` network ID -> canonical resource location.
    pub fn resolve_menu_type_name(&self, id: i32) -> Option<&str> {
        self.registry_entry_by_id("minecraft:menu", id)
    }

    /// Dynamic `minecraft:entity_type` network ID -> canonical resource location.
    pub fn resolve_entity_type_name(&self, id: i32) -> Option<&str> {
        self.registry_entry_by_id("minecraft:entity_type", id)
    }

    /// Dynamic `minecraft:jukebox_song` network ID -> canonical resource location.
    pub fn resolve_jukebox_song_name(&self, id: i32) -> Option<&str> {
        self.registry_entry_by_id("minecraft:jukebox_song", id)
    }

    /// Dynamic `minecraft:block_entity_type` network ID -> canonical resource location.
    pub fn resolve_block_entity_type_name(&self, id: i32) -> Option<&str> {
        self.registry_entry_by_id("minecraft:block_entity_type", id)
    }

    /// Look up a dynamic biome by identifier (with or without `minecraft:` prefix).
    pub fn biome_by_name(&self, id: &str) -> Option<&BiomeRegistryEntry> {
        self.biome_entries
            .get(id)
            .or_else(|| self.biome_entries.get(&normalize_resource_id(id)))
    }

    /// Look up a dynamic biome by its Configuration-phase network integer ID.
    pub fn biome_by_network_id(&self, network_id: i32) -> Option<&BiomeRegistryEntry> {
        let idx = usize::try_from(network_id).ok()?;
        let key = self.biome_by_id.get(idx)?;
        if key.is_empty() {
            return None;
        }
        self.biome_entries.get(key)
    }

    /// Look up a dynamic dimension type by identifier (with or without `minecraft:` prefix).
    pub fn dimension_type_by_name(&self, id: &str) -> Option<&DimensionTypeEntry> {
        self.dimension_types
            .get(id)
            .or_else(|| self.dimension_types.get(&normalize_resource_id(id)))
    }

    /// Look up a dynamic dimension type by its Configuration-phase network integer ID.
    pub fn dimension_type_by_network_id(&self, network_id: i32) -> Option<&DimensionTypeEntry> {
        let idx = usize::try_from(network_id).ok()?;
        let key = self.dimension_type_by_id.get(idx)?;
        if key.is_empty() {
            return None;
        }
        self.dimension_types.get(key)
    }

    /// Look up an enchantment by its Configuration-phase network integer ID.
    pub fn enchantment_by_network_id(&self, network_id: i32) -> Option<&EnchantmentEntry> {
        let idx = usize::try_from(network_id).ok()?;
        let entry = self.enchantments.get(idx)?;
        if entry.id.is_empty() {
            None
        } else {
            Some(entry)
        }
    }

    /// Look up an enchantment by identifier (with or without `minecraft:` prefix).
    pub fn enchantment_by_name(&self, id: &str) -> Option<&EnchantmentEntry> {
        let net_id = self
            .enchantment_id_by_name
            .get(id)
            .or_else(|| self.enchantment_id_by_name.get(&normalize_resource_id(id)))?;
        self.enchantment_by_network_id(*net_id)
    }

    /// Look up a damage type by its Configuration-phase network integer ID.
    pub fn damage_type_by_network_id(&self, network_id: i32) -> Option<&DamageTypeEntry> {
        let idx = usize::try_from(network_id).ok()?;
        let entry = self.damage_types.get(idx)?;
        if entry.id.is_empty() {
            None
        } else {
            Some(entry)
        }
    }

    /// Look up a damage type by identifier (with or without `minecraft:` prefix).
    pub fn damage_type_by_name(&self, id: &str) -> Option<&DamageTypeEntry> {
        let net_id = self
            .damage_type_id_by_name
            .get(id)
            .or_else(|| self.damage_type_id_by_name.get(&normalize_resource_id(id)))?;
        self.damage_type_by_network_id(*net_id)
    }

    /// Format an enchantment tooltip line (e.g. `"Sharpness V"`) from its dynamic network ID.
    pub fn format_enchantment_tooltip(&self, network_id: i32, level: i32) -> String {
        let Some(ench) = self.enchantment_by_network_id(network_id) else {
            return if level <= 0 {
                format!("Enchantment #{network_id}")
            } else {
                format!("Enchantment #{network_id} {}", roman_numeral(level))
            };
        };
        let label = if ench.description.starts_with("enchantment.") {
            humanize_resource_id(&ench.id)
        } else {
            ench.description.clone()
        };
        if level <= 0 || (ench.max_level <= 1 && level <= 1) {
            label
        } else {
            format!("{label} {}", roman_numeral(level))
        }
    }

    /// Format a frontend death screen message using the dynamic `damage_type` registry.
    pub fn format_death_message(
        &self,
        network_id: i32,
        victim: &str,
        attacker: Option<&str>,
    ) -> String {
        let dmg = self.damage_type_by_network_id(network_id);
        if dmg.and_then(|d| d.death_message_type.as_deref()) == Some("intentional_game_design") {
            return format!("{victim} was killed by [Intentional Game Design]");
        }
        let msg_id = dmg.map(|d| d.message_id.as_str()).unwrap_or("generic");
        match (msg_id, attacker) {
            ("player", Some(who)) | ("mob", Some(who)) => format!("{victim} was slain by {who}"),
            ("arrow", Some(who)) => format!("{victim} was shot by {who}"),
            ("trident", Some(who)) => format!("{victim} was impaled by {who}"),
            ("explosion.player", Some(who)) => format!("{victim} was blown up by {who}"),
            ("explosion", _) => format!("{victim} blew up"),
            ("fall", _) => format!("{victim} hit the ground too hard"),
            ("outOfWorld", _) => format!("{victim} fell out of the world"),
            ("drown", _) => format!("{victim} drowned"),
            ("lava", _) => format!("{victim} tried to swim in lava"),
            ("inFire", _) => format!("{victim} went up in flames"),
            ("onFire", _) => format!("{victim} burned to death"),
            ("starve", _) => format!("{victim} starved to death"),
            ("magic" | "indirectMagic", Some(who)) => {
                format!("{victim} was killed by {who} using magic")
            }
            ("magic" | "indirectMagic", None) => format!("{victim} was killed by magic"),
            ("wither", _) => format!("{victim} withered away"),
            ("sonic_boom", Some(who)) => {
                format!("{victim} was obliterated by a sonically-charged shriek from {who}")
            }
            ("sonic_boom", None) => {
                format!("{victim} was obliterated by a sonically-charged shriek")
            }
            (other, Some(who)) => format!("{victim} died ({other}) whilst fighting {who}"),
            (other, None) => format!("{victim} died ({other})"),
        }
    }

    /// Parse a full Java `26.4.1` Configuration-phase `RegistryData (0x07)` packet payload
    /// into typed dynamic registries (`worldgen/biome`, `dimension_type`, `enchantment`,
    /// `damage_type`) while preserving raw entry lists for every registry.
    pub fn apply_registry_data_packet(
        &mut self,
        body: &[u8],
    ) -> Result<RegistryApplyReport, ProtoError> {
        let mut c = 0usize;
        let raw_registry_id = read_string(body, &mut c, 256)?;
        let registry_id = normalize_resource_id(&raw_registry_id);
        let entry_count = read_varint(body, &mut c)?;
        if !(0..=65_536).contains(&entry_count) {
            return Err(ProtoError::Io(format!(
                "invalid RegistryData entry_count: {entry_count}"
            )));
        }
        let count = entry_count as usize;
        let kind = RegistryKind::from_registry_id(&registry_id);

        let mut entries = Vec::with_capacity(count.min(4096));
        let mut parsed_nbt_count = 0usize;
        let mut staged_biomes: Vec<BiomeRegistryEntry> = Vec::new();
        let mut staged_dims: Vec<DimensionTypeEntry> = Vec::new();
        let mut staged_enchs: Vec<EnchantmentEntry> = Vec::new();
        let mut staged_dmgs: Vec<DamageTypeEntry> = Vec::new();
        let mut staged_paintings: Vec<PaintingVariantEntry> = Vec::new();

        for idx in 0..count {
            let raw_entry_id = read_string(body, &mut c, 256)?;
            let entry_id = normalize_resource_id(&raw_entry_id);
            if c >= body.len() {
                return Err(ProtoError::UnexpectedEof);
            }
            let has_data = body[c] != 0;
            c += 1;
            let net_id = idx as i32;

            if has_data {
                if c >= body.len() {
                    return Err(ProtoError::UnexpectedEof);
                }
                let root_tag = body[c];
                c += 1;
                if root_tag == 10 {
                    match kind {
                        RegistryKind::Biome => {
                            staged_biomes
                                .push(parse_biome_entry_nbt(body, &mut c, &entry_id, net_id)?);
                            parsed_nbt_count += 1;
                        }
                        RegistryKind::DimensionType => {
                            staged_dims
                                .push(parse_dimension_type_nbt(body, &mut c, &entry_id, net_id)?);
                            parsed_nbt_count += 1;
                        }
                        RegistryKind::Enchantment => {
                            staged_enchs
                                .push(parse_enchantment_nbt(body, &mut c, &entry_id, net_id)?);
                            parsed_nbt_count += 1;
                        }
                        RegistryKind::DamageType => {
                            staged_dmgs
                                .push(parse_damage_type_nbt(body, &mut c, &entry_id, net_id)?);
                            parsed_nbt_count += 1;
                        }
                        RegistryKind::PaintingVariant => {
                            staged_paintings
                                .push(parse_painting_variant_nbt(body, &mut c, &entry_id, net_id)?);
                            parsed_nbt_count += 1;
                        }
                        RegistryKind::Other => {
                            skip_nbt_payload(body, &mut c, root_tag, 0)?;
                        }
                    }
                } else {
                    skip_nbt_payload(body, &mut c, root_tag, 0)?;
                    match kind {
                        RegistryKind::Biome => staged_biomes.push(
                            BiomeRegistryEntry::vanilla_default(entry_id.clone(), net_id),
                        ),
                        RegistryKind::DimensionType => staged_dims.push(
                            DimensionTypeEntry::vanilla_default(entry_id.clone(), net_id),
                        ),
                        RegistryKind::Enchantment => staged_enchs
                            .push(EnchantmentEntry::vanilla_default(entry_id.clone(), net_id)),
                        RegistryKind::DamageType => staged_dmgs
                            .push(DamageTypeEntry::vanilla_default(entry_id.clone(), net_id)),
                        RegistryKind::PaintingVariant => staged_paintings.push(
                            PaintingVariantEntry::vanilla_default(entry_id.clone(), net_id),
                        ),
                        RegistryKind::Other => {}
                    }
                }
            } else {
                // KnownPacks negotiated: server omitted NBT payload, keep network ID mapping intact.
                match kind {
                    RegistryKind::Biome => staged_biomes.push(BiomeRegistryEntry::vanilla_default(
                        entry_id.clone(),
                        net_id,
                    )),
                    RegistryKind::DimensionType => staged_dims.push(
                        DimensionTypeEntry::vanilla_default(entry_id.clone(), net_id),
                    ),
                    RegistryKind::Enchantment => staged_enchs
                        .push(EnchantmentEntry::vanilla_default(entry_id.clone(), net_id)),
                    RegistryKind::DamageType => {
                        staged_dmgs.push(DamageTypeEntry::vanilla_default(entry_id.clone(), net_id))
                    }
                    RegistryKind::PaintingVariant => staged_paintings.push(
                        PaintingVariantEntry::vanilla_default(entry_id.clone(), net_id),
                    ),
                    RegistryKind::Other => {}
                }
            }

            entries.push(entry_id);
        }

        // Atomic commit after full packet parse succeeds (prevents partial-failure corruption).
        match kind {
            RegistryKind::Biome => {
                self.biomes.clear();
                self.biome_entries.clear();
                self.biome_by_id.clear();
                for biome in staged_biomes {
                    self.register_biome_entry(biome);
                }
            }
            RegistryKind::DimensionType => {
                self.dimension_types.clear();
                self.dimension_type_by_id.clear();
                for dim in staged_dims {
                    self.register_dimension_type(dim);
                }
            }
            RegistryKind::Enchantment => {
                self.enchantments.clear();
                self.enchantment_id_by_name.clear();
                for ench in staged_enchs {
                    self.register_enchantment(ench);
                }
            }
            RegistryKind::DamageType => {
                self.damage_types.clear();
                self.damage_type_id_by_name.clear();
                for dmg in staged_dmgs {
                    self.register_damage_type(dmg);
                }
            }
            RegistryKind::PaintingVariant => {
                self.painting_variants.clear();
                self.painting_variant_id_by_name.clear();
                for pv in staged_paintings {
                    self.register_painting_variant(pv);
                }
            }
            RegistryKind::Other => {}
        }

        self.register_registry_entries(registry_id.clone(), entries);
        Ok(RegistryApplyReport {
            registry_id,
            entry_count: count,
            parsed_nbt_count,
        })
    }

    pub fn register_tag(&mut self, tag_name: String, ids: Vec<i32>) {
        self.block_tags.entry(tag_name).or_default().extend(ids);
    }

    /// Registers a tag under its specific `registry_id` (e.g. `minecraft:block`, `minecraft:fluid`),
    /// avoiding cross-registry ID collisions while keeping `block_tags` synced for block tags.
    pub fn register_tag_in_registry(&mut self, registry_id: String, tag_name: String, ids: Vec<i32>) {
        let norm_reg = registry_id
            .strip_prefix("minecraft:")
            .unwrap_or(&registry_id);
        if matches!(norm_reg, "block" | "fluid") {
            self.block_tags
                .entry(tag_name.clone())
                .or_default()
                .extend(ids.iter().copied());
        }
        self.tags_by_registry
            .entry(registry_id)
            .or_default()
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

    pub fn registry_has_tag(&self, registry_id: &str, tag_name: &str, id: i32) -> bool {
        self.tags_by_registry
            .get(registry_id)
            .and_then(|m| m.get(tag_name))
            .map(|set| set.contains(&id))
            .unwrap_or(false)
    }

    /// Maximum cookies held in the session `cookie_jar` (N27).
    pub const MAX_COOKIES: usize = 64;
    /// Maximum single cookie payload size in bytes (Vanilla 5 KiB limit).
    pub const MAX_COOKIE_BYTES: usize = 5120;

    pub fn store_cookie(&mut self, key: String, payload: Vec<u8>) {
        if payload.len() > Self::MAX_COOKIE_BYTES {
            return;
        }
        if !self.cookies.contains_key(&key) && self.cookies.len() >= Self::MAX_COOKIES {
            if let Some(evict_key) = self.cookies.keys().next().cloned() {
                self.cookies.remove(&evict_key);
            }
        }
        self.cookies.insert(key, payload);
    }

    pub fn get_cookie(&self, key: &str) -> Option<&[u8]> {
        self.cookies.get(key).map(|v| v.as_slice())
    }
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
enum RegistryKind {
    Biome,
    DimensionType,
    Enchantment,
    DamageType,
    PaintingVariant,
    Other,
}

impl RegistryKind {
    fn from_registry_id(id: &str) -> Self {
        let path = id.strip_prefix("minecraft:").unwrap_or(id);
        match path {
            "worldgen/biome" => Self::Biome,
            "dimension_type" => Self::DimensionType,
            "enchantment" => Self::Enchantment,
            "damage_type" => Self::DamageType,
            "painting_variant" => Self::PaintingVariant,
            _ => Self::Other,
        }
    }
}

// ---------------------------------------------------------------------------
// Defensive 26.4.1 Network NBT Parsers for Dynamic Registries
// ---------------------------------------------------------------------------

fn read_nbt_key<'a>(buf: &'a [u8], cursor: &mut usize) -> Result<&'a str, ProtoError> {
    if cursor.checked_add(2).is_none_or(|end| end > buf.len()) {
        return Err(ProtoError::UnexpectedEof);
    }
    let len = u16::from_be_bytes([buf[*cursor], buf[*cursor + 1]]) as usize;
    *cursor += 2;
    if cursor.checked_add(len).is_none_or(|end| end > buf.len()) {
        return Err(ProtoError::UnexpectedEof);
    }
    let s = std::str::from_utf8(&buf[*cursor..*cursor + len]).unwrap_or("");
    *cursor += len;
    Ok(s)
}

fn read_nbt_string_value(
    buf: &[u8],
    cursor: &mut usize,
    tag: u8,
) -> Result<Option<String>, ProtoError> {
    if tag == 8 {
        let s = read_nbt_key(buf, cursor)?;
        Ok(Some(s.to_owned()))
    } else {
        skip_nbt_payload(buf, cursor, tag, 1)?;
        Ok(None)
    }
}

fn read_nbt_bool_value(
    buf: &[u8],
    cursor: &mut usize,
    tag: u8,
) -> Result<Option<bool>, ProtoError> {
    match tag {
        1 => {
            if *cursor >= buf.len() {
                return Err(ProtoError::UnexpectedEof);
            }
            let b = buf[*cursor] != 0;
            *cursor += 1;
            Ok(Some(b))
        }
        3 => {
            if cursor.checked_add(4).is_none_or(|end| end > buf.len()) {
                return Err(ProtoError::UnexpectedEof);
            }
            let v = i32::from_be_bytes([
                buf[*cursor],
                buf[*cursor + 1],
                buf[*cursor + 2],
                buf[*cursor + 3],
            ]);
            *cursor += 4;
            Ok(Some(v != 0))
        }
        8 => {
            let s = read_nbt_key(buf, cursor)?;
            match s.trim() {
                "true" | "1" => Ok(Some(true)),
                "false" | "0" => Ok(Some(false)),
                _ => Ok(None),
            }
        }
        other => {
            skip_nbt_payload(buf, cursor, other, 1)?;
            Ok(None)
        }
    }
}

fn read_nbt_int_value(buf: &[u8], cursor: &mut usize, tag: u8) -> Result<Option<i32>, ProtoError> {
    match tag {
        1 => {
            if *cursor >= buf.len() {
                return Err(ProtoError::UnexpectedEof);
            }
            let v = (buf[*cursor] as i8) as i32;
            *cursor += 1;
            Ok(Some(v))
        }
        2 => {
            if cursor.checked_add(2).is_none_or(|end| end > buf.len()) {
                return Err(ProtoError::UnexpectedEof);
            }
            let v = i16::from_be_bytes([buf[*cursor], buf[*cursor + 1]]) as i32;
            *cursor += 2;
            Ok(Some(v))
        }
        3 => {
            if cursor.checked_add(4).is_none_or(|end| end > buf.len()) {
                return Err(ProtoError::UnexpectedEof);
            }
            let v = i32::from_be_bytes([
                buf[*cursor],
                buf[*cursor + 1],
                buf[*cursor + 2],
                buf[*cursor + 3],
            ]);
            *cursor += 4;
            Ok(Some(v))
        }
        4 => {
            if cursor.checked_add(8).is_none_or(|end| end > buf.len()) {
                return Err(ProtoError::UnexpectedEof);
            }
            let v = i64::from_be_bytes([
                buf[*cursor],
                buf[*cursor + 1],
                buf[*cursor + 2],
                buf[*cursor + 3],
                buf[*cursor + 4],
                buf[*cursor + 5],
                buf[*cursor + 6],
                buf[*cursor + 7],
            ]);
            *cursor += 8;
            Ok(Some(v.clamp(i32::MIN as i64, i32::MAX as i64) as i32))
        }
        other => {
            skip_nbt_payload(buf, cursor, other, 1)?;
            Ok(None)
        }
    }
}

fn read_nbt_f64_value(buf: &[u8], cursor: &mut usize, tag: u8) -> Result<Option<f64>, ProtoError> {
    match tag {
        5 => {
            if cursor.checked_add(4).is_none_or(|end| end > buf.len()) {
                return Err(ProtoError::UnexpectedEof);
            }
            let v = f32::from_be_bytes([
                buf[*cursor],
                buf[*cursor + 1],
                buf[*cursor + 2],
                buf[*cursor + 3],
            ]);
            *cursor += 4;
            Ok(Some(v as f64))
        }
        6 => {
            if cursor.checked_add(8).is_none_or(|end| end > buf.len()) {
                return Err(ProtoError::UnexpectedEof);
            }
            let v = f64::from_be_bytes([
                buf[*cursor],
                buf[*cursor + 1],
                buf[*cursor + 2],
                buf[*cursor + 3],
                buf[*cursor + 4],
                buf[*cursor + 5],
                buf[*cursor + 6],
                buf[*cursor + 7],
            ]);
            *cursor += 8;
            Ok(Some(v))
        }
        3 => read_nbt_int_value(buf, cursor, tag).map(|o| o.map(|v| v as f64)),
        other => {
            skip_nbt_payload(buf, cursor, other, 1)?;
            Ok(None)
        }
    }
}

/// Parse a `minecraft:worldgen/biome` nameless root compound body (after tag `10`).
pub fn parse_biome_entry_nbt(
    buf: &[u8],
    cursor: &mut usize,
    entry_id: &str,
    network_id: i32,
) -> Result<BiomeRegistryEntry, ProtoError> {
    let mut entry = BiomeRegistryEntry::vanilla_default(entry_id.to_owned(), network_id);
    loop {
        if *cursor >= buf.len() {
            return Err(ProtoError::UnexpectedEof);
        }
        let child_tag = buf[*cursor];
        *cursor += 1;
        if child_tag == 0 {
            break;
        }
        let key = read_nbt_key(buf, cursor)?;
        match key {
            "has_precipitation" => {
                if let Some(v) = read_nbt_bool_value(buf, cursor, child_tag)? {
                    entry.has_precipitation = v;
                }
            }
            "temperature" => {
                if let Some(v) = read_nbt_f64_value(buf, cursor, child_tag)? {
                    if v.is_finite() {
                        entry.temperature = (v as f32).clamp(-4.0, 4.0);
                    }
                }
            }
            "downfall" => {
                if let Some(v) = read_nbt_f64_value(buf, cursor, child_tag)? {
                    if v.is_finite() {
                        entry.downfall = (v as f32).clamp(0.0, 1.0);
                    }
                }
            }
            "effects" | "attributes" if child_tag == 10 => loop {
                if *cursor >= buf.len() {
                    return Err(ProtoError::UnexpectedEof);
                }
                let etag = buf[*cursor];
                *cursor += 1;
                if etag == 0 {
                    break;
                }
                let ekey = read_nbt_key(buf, cursor)?;
                match ekey {
                    "sky_color" | "minecraft:visual/sky_color" => {
                        if let Some(rgb) = read_nbt_color_field(buf, cursor, etag)? {
                            entry.sky_color = srgb_u32_to_linear(rgb);
                        }
                    }
                    "fog_color" | "minecraft:visual/fog_color" => {
                        if let Some(rgb) = read_nbt_color_field(buf, cursor, etag)? {
                            entry.fog_color = srgb_u32_to_linear(rgb);
                        }
                    }
                    "water_color" | "minecraft:visual/water_color" => {
                        if let Some(rgb) = read_nbt_color_field(buf, cursor, etag)? {
                            entry.water_color = srgb_u32_to_linear(rgb);
                        }
                    }
                    "water_fog_color" | "minecraft:visual/water_fog_color" => {
                        if let Some(rgb) = read_nbt_color_field(buf, cursor, etag)? {
                            entry.water_fog_color = srgb_u32_to_linear(rgb);
                        }
                    }
                    "foliage_color" | "minecraft:visual/foliage_color" => {
                        if let Some(rgb) = read_nbt_color_field(buf, cursor, etag)? {
                            entry.foliage_color = Some(srgb_u32_to_linear(rgb));
                        }
                    }
                    "dry_foliage_color" | "minecraft:visual/dry_foliage_color" => {
                        if let Some(rgb) = read_nbt_color_field(buf, cursor, etag)? {
                            entry.dry_foliage_color = Some(srgb_u32_to_linear(rgb));
                        }
                    }
                    "grass_color" | "minecraft:visual/grass_color" => {
                        if let Some(rgb) = read_nbt_color_field(buf, cursor, etag)? {
                            entry.grass_color = Some(srgb_u32_to_linear(rgb));
                        }
                    }
                    _ => skip_nbt_payload(buf, cursor, etag, 2)?,
                }
            },
            _ => skip_nbt_payload(buf, cursor, child_tag, 1)?,
        }
    }
    Ok(entry)
}

/// Parse a `minecraft:dimension_type` nameless root compound body (after tag `10`).
pub fn parse_dimension_type_nbt(
    buf: &[u8],
    cursor: &mut usize,
    entry_id: &str,
    network_id: i32,
) -> Result<DimensionTypeEntry, ProtoError> {
    let mut entry = DimensionTypeEntry::vanilla_default(entry_id.to_owned(), network_id);
    loop {
        if *cursor >= buf.len() {
            return Err(ProtoError::UnexpectedEof);
        }
        let child_tag = buf[*cursor];
        *cursor += 1;
        if child_tag == 0 {
            break;
        }
        let key = read_nbt_key(buf, cursor)?;
        match key {
            "min_y" => {
                if let Some(v) = read_nbt_int_value(buf, cursor, child_tag)? {
                    entry.min_y = v.clamp(-2032, 2032);
                }
            }
            "height" => {
                if let Some(v) = read_nbt_int_value(buf, cursor, child_tag)? {
                    if v > 0 {
                        entry.height = v.clamp(16, 4064);
                    }
                }
            }
            "has_skylight" => {
                if let Some(v) = read_nbt_bool_value(buf, cursor, child_tag)? {
                    entry.has_skylight = v;
                }
            }
            "has_ceiling" => {
                if let Some(v) = read_nbt_bool_value(buf, cursor, child_tag)? {
                    entry.has_ceiling = v;
                }
            }
            "coordinate_scale" => {
                if let Some(v) = read_nbt_f64_value(buf, cursor, child_tag)? {
                    if v.is_finite() && v > 0.0 {
                        entry.coordinate_scale = v.clamp(1e-5, 30_000_000.0);
                    }
                }
            }
            "ambient_light" => {
                if let Some(v) = read_nbt_f64_value(buf, cursor, child_tag)? {
                    if v.is_finite() {
                        entry.ambient_light = (v as f32).clamp(0.0, 1.0);
                    }
                }
            }
            _ => skip_nbt_payload(buf, cursor, child_tag, 1)?,
        }
    }
    Ok(entry)
}

/// R46: Parse a `minecraft:painting_variant` nameless root compound body (after tag `10`).
pub fn parse_painting_variant_nbt(
    buf: &[u8],
    cursor: &mut usize,
    entry_id: &str,
    network_id: i32,
) -> Result<PaintingVariantEntry, ProtoError> {
    let mut entry = PaintingVariantEntry::vanilla_default(entry_id.to_owned(), network_id);
    loop {
        if *cursor >= buf.len() {
            return Err(ProtoError::UnexpectedEof);
        }
        let child_tag = buf[*cursor];
        *cursor += 1;
        if child_tag == 0 {
            break;
        }
        let key = read_nbt_key(buf, cursor)?;
        match key {
            "asset_id" => {
                if let Some(v) = read_nbt_string_value(buf, cursor, child_tag)? {
                    if !v.is_empty() {
                        entry.asset_id = normalize_resource_id(&v);
                    }
                }
            }
            "width" => {
                if let Some(v) = read_nbt_int_value(buf, cursor, child_tag)? {
                    entry.width = v.clamp(1, 16);
                }
            }
            "height" => {
                if let Some(v) = read_nbt_int_value(buf, cursor, child_tag)? {
                    entry.height = v.clamp(1, 16);
                }
            }
            "title" => {
                entry.title = read_text_component_summary(buf, cursor, child_tag)?;
            }
            "author" => {
                entry.author = read_text_component_summary(buf, cursor, child_tag)?;
            }
            _ => skip_nbt_payload(buf, cursor, child_tag, 1)?,
        }
    }
    Ok(entry)
}

/// Extract display text from an NBT text component (`String` or `Compound { translate / text }`).
fn read_text_component_summary(
    buf: &[u8],
    cursor: &mut usize,
    tag: u8,
) -> Result<Option<String>, ProtoError> {
    match tag {
        8 => read_nbt_string_value(buf, cursor, tag),
        10 => {
            let mut text_val: Option<String> = None;
            let mut translate_val: Option<String> = None;
            loop {
                if *cursor >= buf.len() {
                    return Err(ProtoError::UnexpectedEof);
                }
                let ctag = buf[*cursor];
                *cursor += 1;
                if ctag == 0 {
                    break;
                }
                let ckey = read_nbt_key(buf, cursor)?;
                match ckey {
                    "text" => {
                        if let Some(s) = read_nbt_string_value(buf, cursor, ctag)? {
                            if !s.is_empty() {
                                text_val = Some(s);
                            }
                        }
                    }
                    "translate" => {
                        if let Some(s) = read_nbt_string_value(buf, cursor, ctag)? {
                            if !s.is_empty() {
                                translate_val = Some(s);
                            }
                        }
                    }
                    _ => skip_nbt_payload(buf, cursor, ctag, 2)?,
                }
            }
            Ok(text_val.or(translate_val))
        }
        other => {
            skip_nbt_payload(buf, cursor, other, 1)?;
            Ok(None)
        }
    }
}

/// Parse a `minecraft:enchantment` nameless root compound body (after tag `10`).
pub fn parse_enchantment_nbt(
    buf: &[u8],
    cursor: &mut usize,
    entry_id: &str,
    network_id: i32,
) -> Result<EnchantmentEntry, ProtoError> {
    let mut entry = EnchantmentEntry::vanilla_default(entry_id.to_owned(), network_id);
    loop {
        if *cursor >= buf.len() {
            return Err(ProtoError::UnexpectedEof);
        }
        let child_tag = buf[*cursor];
        *cursor += 1;
        if child_tag == 0 {
            break;
        }
        let key = read_nbt_key(buf, cursor)?;
        match key {
            "description" => {
                if let Some(desc) = read_text_component_summary(buf, cursor, child_tag)? {
                    entry.description = desc;
                }
            }
            "max_level" => {
                if let Some(v) = read_nbt_int_value(buf, cursor, child_tag)? {
                    if v > 0 {
                        entry.max_level = v.clamp(1, 255);
                    }
                }
            }
            "weight" => {
                if let Some(v) = read_nbt_int_value(buf, cursor, child_tag)? {
                    if v > 0 {
                        entry.weight = v.clamp(1, 1024);
                    }
                }
            }
            "anvil_cost" => {
                if let Some(v) = read_nbt_int_value(buf, cursor, child_tag)? {
                    if v >= 0 {
                        entry.anvil_cost = v.clamp(0, 64);
                    }
                }
            }
            _ => skip_nbt_payload(buf, cursor, child_tag, 1)?,
        }
    }
    Ok(entry)
}

/// Parse a `minecraft:damage_type` nameless root compound body (after tag `10`).
pub fn parse_damage_type_nbt(
    buf: &[u8],
    cursor: &mut usize,
    entry_id: &str,
    network_id: i32,
) -> Result<DamageTypeEntry, ProtoError> {
    let mut entry = DamageTypeEntry::vanilla_default(entry_id.to_owned(), network_id);
    loop {
        if *cursor >= buf.len() {
            return Err(ProtoError::UnexpectedEof);
        }
        let child_tag = buf[*cursor];
        *cursor += 1;
        if child_tag == 0 {
            break;
        }
        let key = read_nbt_key(buf, cursor)?;
        match key {
            "message_id" => {
                if let Some(s) = read_nbt_string_value(buf, cursor, child_tag)? {
                    if !s.is_empty() {
                        entry.message_id = s;
                    }
                }
            }
            "exhaustion" => {
                if let Some(v) = read_nbt_f64_value(buf, cursor, child_tag)? {
                    if v.is_finite() && v >= 0.0 {
                        entry.exhaustion = (v as f32).clamp(0.0, 40.0);
                    }
                }
            }
            "scaling" => {
                if let Some(s) = read_nbt_string_value(buf, cursor, child_tag)? {
                    if !s.is_empty() {
                        entry.scaling = s;
                    }
                }
            }
            "effects" => {
                if let Some(s) = read_nbt_string_value(buf, cursor, child_tag)? {
                    if !s.is_empty() {
                        entry.effects = Some(s);
                    }
                }
            }
            "death_message_type" => {
                if let Some(s) = read_nbt_string_value(buf, cursor, child_tag)? {
                    if !s.is_empty() {
                        entry.death_message_type = Some(s);
                    }
                }
            }
            _ => skip_nbt_payload(buf, cursor, child_tag, 1)?,
        }
    }
    Ok(entry)
}

fn humanize_resource_id(id: &str) -> String {
    let path = id.split(':').next_back().unwrap_or(id);
    path.split('_')
        .filter(|part| !part.is_empty())
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                Some(first) => format!("{}{}", first.to_ascii_uppercase(), chars.as_str()),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn roman_numeral(level: i32) -> String {
    match level {
        1 => "I".to_owned(),
        2 => "II".to_owned(),
        3 => "III".to_owned(),
        4 => "IV".to_owned(),
        5 => "V".to_owned(),
        6 => "VI".to_owned(),
        7 => "VII".to_owned(),
        8 => "VIII".to_owned(),
        9 => "IX".to_owned(),
        10 => "X".to_owned(),
        n => n.to_string(),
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
    use crate::{write_string, write_varint};

    fn put_nbt_name(out: &mut Vec<u8>, name: &str) {
        out.extend_from_slice(&(name.len() as u16).to_be_bytes());
        out.extend_from_slice(name.as_bytes());
    }

    fn put_nbt_byte(out: &mut Vec<u8>, name: &str, v: u8) {
        out.push(1);
        put_nbt_name(out, name);
        out.push(v);
    }

    fn put_nbt_int(out: &mut Vec<u8>, name: &str, v: i32) {
        out.push(3);
        put_nbt_name(out, name);
        out.extend_from_slice(&v.to_be_bytes());
    }

    fn put_nbt_float(out: &mut Vec<u8>, name: &str, v: f32) {
        out.push(5);
        put_nbt_name(out, name);
        out.extend_from_slice(&v.to_be_bytes());
    }

    fn put_nbt_double(out: &mut Vec<u8>, name: &str, v: f64) {
        out.push(6);
        put_nbt_name(out, name);
        out.extend_from_slice(&v.to_be_bytes());
    }

    fn put_nbt_str(out: &mut Vec<u8>, name: &str, s: &str) {
        out.push(8);
        put_nbt_name(out, name);
        put_nbt_name(out, s);
    }

    fn build_registry_packet(registry_id: &str, entries: &[(&str, Option<Vec<u8>>)]) -> Vec<u8> {
        let mut pkt = Vec::new();
        write_string(&mut pkt, registry_id);
        write_varint(&mut pkt, entries.len() as i32);
        for (entry_id, nbt_opt) in entries {
            write_string(&mut pkt, entry_id);
            match nbt_opt {
                Some(nbt) => {
                    pkt.push(1);
                    pkt.extend_from_slice(nbt);
                }
                None => pkt.push(0),
            }
        }
        pkt
    }

    #[test]
    fn sound_subtitle_and_cookie_registry_work() {
        assert_eq!(
            map_vanilla_sound_subtitle("minecraft:entity.creeper.primed"),
            "Creeper hisses"
        );
        assert_eq!(
            map_vanilla_sound_subtitle("item.totem.use"),
            "Totem activates"
        );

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

    #[test]
    fn parse_biome_registry_data_extracts_all_26_4_1_fields_and_colors() {
        // Entry 0: vanilla integer colors inside `effects`
        let mut pale_nbt = vec![10u8];
        put_nbt_byte(&mut pale_nbt, "has_precipitation", 1);
        put_nbt_float(&mut pale_nbt, "temperature", 0.7);
        pale_nbt.push(10);
        put_nbt_name(&mut pale_nbt, "effects");
        put_nbt_int(&mut pale_nbt, "sky_color", 0xB9C4CE);
        put_nbt_int(&mut pale_nbt, "fog_color", 0x817770);
        put_nbt_int(&mut pale_nbt, "water_color", 0x76889D);
        put_nbt_int(&mut pale_nbt, "water_fog_color", 0x556980);
        put_nbt_int(&mut pale_nbt, "foliage_color", 0x878D76);
        put_nbt_int(&mut pale_nbt, "grass_color", 0x778272);
        pale_nbt.push(0); // end effects
        pale_nbt.push(0); // end root

        // Entry 1: 26.4.1 `attributes` compound with hex strings & no optional grass/foliage
        let mut desert_nbt = vec![10u8];
        put_nbt_byte(&mut desert_nbt, "has_precipitation", 0);
        put_nbt_float(&mut desert_nbt, "temperature", 2.0);
        desert_nbt.push(10);
        put_nbt_name(&mut desert_nbt, "attributes");
        put_nbt_str(&mut desert_nbt, "minecraft:visual/sky_color", "#6EB1FF");
        put_nbt_str(&mut desert_nbt, "minecraft:visual/fog_color", "#C0D8FF");
        put_nbt_str(&mut desert_nbt, "minecraft:visual/water_color", "#3F76E4");
        put_nbt_str(
            &mut desert_nbt,
            "minecraft:visual/water_fog_color",
            "#050533",
        );
        desert_nbt.push(0); // end attributes
        desert_nbt.push(0); // end root

        let pkt = build_registry_packet(
            "minecraft:worldgen/biome",
            &[
                ("minecraft:pale_garden", Some(pale_nbt)),
                ("minecraft:desert", Some(desert_nbt)),
            ],
        );

        let mut store = VanillaRegistryStore::default();
        let report = store
            .apply_registry_data_packet(&pkt)
            .expect("biome parse ok");
        assert_eq!(report.entry_count, 2);
        assert_eq!(report.parsed_nbt_count, 2);

        let pale = store
            .biome_by_name("pale_garden")
            .expect("pale_garden found");
        assert_eq!(pale.network_id, 0);
        assert!(pale.has_precipitation);
        assert!((pale.temperature - 0.7).abs() < 1e-5);
        assert_eq!(pale.sky_color, srgb_u32_to_linear(0xB9C4CE));
        assert_eq!(pale.fog_color, srgb_u32_to_linear(0x817770));
        assert_eq!(pale.water_color, srgb_u32_to_linear(0x76889D));
        assert_eq!(pale.water_fog_color, srgb_u32_to_linear(0x556980));
        assert_eq!(pale.foliage_color, Some(srgb_u32_to_linear(0x878D76)));
        assert_eq!(pale.grass_color, Some(srgb_u32_to_linear(0x778272)));
        assert!(store.biomes.contains_key("minecraft:pale_garden"));

        let desert = store.biome_by_network_id(1).expect("desert by id");
        assert_eq!(desert.id, "minecraft:desert");
        assert!(!desert.has_precipitation);
        assert!((desert.temperature - 2.0).abs() < 1e-5);
        assert_eq!(desert.sky_color, srgb_u32_to_linear(0x6EB1FF));
        assert_eq!(desert.grass_color, None);
        assert_eq!(desert.foliage_color, None);
    }

    #[test]
    fn parse_dimension_type_registry_data_and_clamps_anomalies() {
        // Normal Nether
        let mut nether_nbt = vec![10u8];
        put_nbt_int(&mut nether_nbt, "min_y", 0);
        put_nbt_int(&mut nether_nbt, "height", 256);
        put_nbt_byte(&mut nether_nbt, "has_skylight", 0);
        put_nbt_byte(&mut nether_nbt, "has_ceiling", 1);
        put_nbt_double(&mut nether_nbt, "coordinate_scale", 8.0);
        put_nbt_float(&mut nether_nbt, "ambient_light", 0.1);
        nether_nbt.push(0);

        // Malformed / extreme values (must clamp safely without NaN/negative height)
        let mut weird_nbt = vec![10u8];
        put_nbt_int(&mut weird_nbt, "min_y", -999_999);
        put_nbt_int(&mut weird_nbt, "height", -128); // ignored -> keeps default 384
        put_nbt_double(&mut weird_nbt, "coordinate_scale", f64::NAN); // ignored -> keeps 1.0
        put_nbt_float(&mut weird_nbt, "ambient_light", 5.0); // clamped to 1.0
        weird_nbt.push(0);

        let pkt = build_registry_packet(
            "minecraft:dimension_type",
            &[
                ("minecraft:the_nether", Some(nether_nbt)),
                ("custom:void_realm", Some(weird_nbt)),
            ],
        );

        let mut store = VanillaRegistryStore::default();
        let report = store
            .apply_registry_data_packet(&pkt)
            .expect("dim parse ok");
        assert_eq!(report.entry_count, 2);

        let nether = store.dimension_type_by_name("the_nether").expect("nether");
        assert_eq!(nether.network_id, 0);
        assert_eq!(nether.min_y, 0);
        assert_eq!(nether.height, 256);
        assert_eq!(nether.max_y(), 256);
        assert_eq!(nether.section_count(), 16);
        assert!(!nether.has_skylight);
        assert!(nether.has_ceiling);
        assert!((nether.coordinate_scale - 8.0).abs() < 1e-9);
        assert!((nether.ambient_light - 0.1).abs() < 1e-5);

        let weird = store.dimension_type_by_network_id(1).expect("weird");
        assert_eq!(weird.min_y, -2032);
        assert_eq!(weird.height, 384);
        assert!((weird.coordinate_scale - 1.0).abs() < 1e-9);
        assert!((weird.ambient_light - 1.0).abs() < 1e-5);
    }

    #[test]
    fn parse_enchantment_and_damage_type_network_id_maps_and_formatters() {
        // Enchantment 0: Sharpness (compound description)
        let mut sharp_nbt = vec![10u8];
        sharp_nbt.push(10);
        put_nbt_name(&mut sharp_nbt, "description");
        put_nbt_str(
            &mut sharp_nbt,
            "translate",
            "enchantment.minecraft.sharpness",
        );
        sharp_nbt.push(0);
        put_nbt_int(&mut sharp_nbt, "max_level", 5);
        put_nbt_int(&mut sharp_nbt, "weight", 10);
        put_nbt_int(&mut sharp_nbt, "anvil_cost", 1);
        sharp_nbt.push(0);

        // Enchantment 1: Mending (KnownPacks has_data = false)
        let ench_pkt = build_registry_packet(
            "minecraft:enchantment",
            &[
                ("minecraft:sharpness", Some(sharp_nbt)),
                ("minecraft:mending", None),
            ],
        );

        // DamageType 0: sonic_boom
        let mut sonic_nbt = vec![10u8];
        put_nbt_str(&mut sonic_nbt, "message_id", "sonic_boom");
        put_nbt_float(&mut sonic_nbt, "exhaustion", 0.0);
        put_nbt_str(&mut sonic_nbt, "scaling", "always");
        put_nbt_str(&mut sonic_nbt, "effects", "hurt");
        sonic_nbt.push(0);

        // DamageType 1: lava (KnownPacks has_data = false)
        let dmg_pkt = build_registry_packet(
            "minecraft:damage_type",
            &[
                ("minecraft:sonic_boom", Some(sonic_nbt)),
                ("minecraft:lava", None),
            ],
        );

        let mut store = VanillaRegistryStore::default();
        store
            .apply_registry_data_packet(&ench_pkt)
            .expect("ench ok");
        store.apply_registry_data_packet(&dmg_pkt).expect("dmg ok");

        let sharp = store.enchantment_by_network_id(0).expect("sharpness id 0");
        assert_eq!(sharp.max_level, 5);
        assert_eq!(sharp.weight, 10);
        assert_eq!(store.format_enchantment_tooltip(0, 5), "Sharpness V");

        let mending = store
            .enchantment_by_name("mending")
            .expect("mending by name");
        assert_eq!(mending.network_id, 1);
        assert_eq!(store.format_enchantment_tooltip(1, 1), "Mending");

        let sonic = store.damage_type_by_network_id(0).expect("sonic_boom id 0");
        assert_eq!(sonic.message_id, "sonic_boom");
        assert_eq!(sonic.scaling, "always");
        assert_eq!(sonic.effects.as_deref(), Some("hurt"));
        assert!(
            store
                .format_death_message(0, "Steve", Some("Warden"))
                .contains("Warden")
        );

        let lava = store.damage_type_by_name("minecraft:lava").expect("lava");
        assert_eq!(lava.network_id, 1);
        assert_eq!(
            store.format_death_message(1, "Steve", None),
            "Steve tried to swim in lava"
        );
    }

    #[test]
    fn truncated_or_malformed_registry_nbt_returns_error_without_panic() {
        let mut store = VanillaRegistryStore::default();
        store.register_biome_entry(BiomeRegistryEntry::vanilla_default(
            "minecraft:plains".to_owned(),
            0,
        ));

        // Truncated inside NBT compound must fail atomically without wiping prior state
        let bad_nbt = vec![10u8, 5u8, 0u8, 11u8, b't', b'e', b'm'];
        let pkt = build_registry_packet(
            "minecraft:worldgen/biome",
            &[("minecraft:desert", Some(bad_nbt))],
        );
        assert!(store.apply_registry_data_packet(&pkt).is_err());
        assert!(store.biome_by_name("plains").is_some());
        assert!(store.biome_by_name("desert").is_none());

        // Absurd entry count rejected & signed hex color rejected
        let mut huge = Vec::new();
        write_string(&mut huge, "minecraft:dimension_type");
        write_varint(&mut huge, 999_999);
        assert!(store.apply_registry_data_packet(&huge).is_err());
        assert_eq!(parse_biome_color_str("#+00001"), None);
    }

    #[test]
    fn painting_variant_registry_data_parses_dimensions_and_asset_id() {
        let mut painting_nbt = vec![10u8]; // Root TAG_Compound
        put_nbt_str(&mut painting_nbt, "asset_id", "custom_pack:starry_night");
        put_nbt_int(&mut painting_nbt, "width", 4);
        put_nbt_int(&mut painting_nbt, "height", 3);
        put_nbt_str(&mut painting_nbt, "title", "Starry Night");
        put_nbt_str(&mut painting_nbt, "author", "Painter");
        painting_nbt.push(0); // TAG_End

        let pkt = build_registry_packet(
            "minecraft:painting_variant",
            &[
                ("custom_pack:starry_night", Some(painting_nbt)),
                ("minecraft:kebab", None),
            ],
        );

        let mut store = VanillaRegistryStore::default();
        store
            .apply_registry_data_packet(&pkt)
            .expect("painting registry ok");

        let custom = store
            .painting_variant_by_network_id(0)
            .expect("painting id 0");
        assert_eq!(custom.asset_id, "custom_pack:starry_night");
        assert_eq!(custom.width, 4);
        assert_eq!(custom.height, 3);
        assert_eq!(custom.title.as_deref(), Some("Starry Night"));
        assert_eq!(custom.author.as_deref(), Some("Painter"));

        let kebab = store
            .painting_variant_by_name("kebab")
            .expect("kebab by short name");
        assert_eq!(kebab.network_id, 1);
        assert_eq!(kebab.width, 1);
        assert_eq!(kebab.height, 1);
    }
}
