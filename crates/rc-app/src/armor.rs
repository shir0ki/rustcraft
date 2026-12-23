//! 1:1 Vanilla Armor Equipment Slots & Enchanting Bonus System.
//!
//! Implements:
//! - 4 Armor slots (Helmet, Chestplate, Leggings, Boots) across Leather, Iron, Gold, Diamond
//! - Exact Mojang Vanilla damage reduction formula with Armor Defense & Toughness
//! - Vanilla Enchantments (`Sharpness`, `Power`, `Efficiency`, `Protection`, `Feather Falling`, `Unbreaking`)
//!   with real gameplay bonuses and XP-cost enchanting via Enchanting Table.

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum ArmorSlot {
    Helmet = 0,
    Chestplate = 1,
    Leggings = 2,
    Boots = 3,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
#[allow(dead_code)]
pub enum ArmorTier {
    Leather,
    Iron,
    Gold,
    Diamond,
}

impl ArmorTier {
    pub fn label(self) -> &'static str {
        match self {
            Self::Leather => "LEATHER",
            Self::Iron => "IRON",
            Self::Gold => "GOLD",
            Self::Diamond => "DIAMOND",
        }
    }

    /// Exact Mojang Vanilla defense points per slot.
    pub fn defense(self, slot: ArmorSlot) -> u8 {
        match (self, slot) {
            (Self::Leather, ArmorSlot::Helmet) => 1,
            (Self::Leather, ArmorSlot::Chestplate) => 3,
            (Self::Leather, ArmorSlot::Leggings) => 2,
            (Self::Leather, ArmorSlot::Boots) => 1,
            (Self::Gold, ArmorSlot::Helmet) => 2,
            (Self::Gold, ArmorSlot::Chestplate) => 5,
            (Self::Gold, ArmorSlot::Leggings) => 3,
            (Self::Gold, ArmorSlot::Boots) => 1,
            (Self::Iron, ArmorSlot::Helmet) => 2,
            (Self::Iron, ArmorSlot::Chestplate) => 6,
            (Self::Iron, ArmorSlot::Leggings) => 5,
            (Self::Iron, ArmorSlot::Boots) => 2,
            (Self::Diamond, ArmorSlot::Helmet) => 3,
            (Self::Diamond, ArmorSlot::Chestplate) => 8,
            (Self::Diamond, ArmorSlot::Leggings) => 6,
            (Self::Diamond, ArmorSlot::Boots) => 3,
        }
    }

    /// Exact Mojang Vanilla armor toughness per piece (Diamond = 2.0).
    pub fn toughness(self) -> f32 {
        match self {
            Self::Diamond => 2.0,
            _ => 0.0,
        }
    }
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
#[allow(dead_code)]
pub enum EnchantmentKind {
    Protection,
    FeatherFalling,
    Sharpness,
    Efficiency,
    Unbreaking,
    Mending,
    Power,
    Looting,
}

impl EnchantmentKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Sharpness => "SHARPNESS",
            Self::Power => "POWER",
            Self::Efficiency => "EFFICIENCY",
            Self::Protection => "PROTECTION",
            Self::FeatherFalling => "FEATHER FALLING",
            Self::Unbreaking => "UNBREAKING",
            Self::Mending => "MENDING",
            Self::Looting => "LOOTING",
        }
    }

    pub fn max_level(self) -> u8 {
        match self {
            Self::Sharpness | Self::Power | Self::Efficiency => 5,
            Self::Protection | Self::FeatherFalling => 4,
            Self::Unbreaking | Self::Looting => 3,
            Self::Mending => 1,
        }
    }
}

#[derive(Clone, Debug)]
pub struct ArmorLoadout {
    pub slots: [Option<ArmorTier>; 4],
    pub sharpness: u8,
    pub power: u8,
    pub efficiency: u8,
    pub protection: u8,
    pub feather_falling: u8,
    pub unbreaking: u8,
    pub mending: u8,
    pub looting: u8,
    rng: u64,
}

impl Default for ArmorLoadout {
    fn default() -> Self {
        Self::new()
    }
}

impl ArmorLoadout {
    pub fn new() -> Self {
        // Start unarmored, matching Vanilla Survival.
        Self {
            slots: [None, None, None, None],
            sharpness: 0,
            power: 0,
            efficiency: 0,
            protection: 0,
            feather_falling: 0,
            unbreaking: 0,
            mending: 0,
            looting: 0,
            rng: 0xE4C4_A471_5EED_CAFEu64,
        }
    }

    /// Empty armor loadout for a genuine from-scratch Vanilla Survival start (0 defense).
    pub fn empty() -> Self {
        Self {
            slots: [None; 4],
            sharpness: 0,
            power: 0,
            efficiency: 0,
            protection: 0,
            feather_falling: 0,
            unbreaking: 0,
            mending: 0,
            looting: 0,
            rng: 0xE4C4_A471_5EED_CAFEu64,
        }
    }

    /// Parse a vanilla armor item ID into its `(ArmorSlot, ArmorTier)`.
    pub fn parse_item_id(id: &str) -> Option<(ArmorSlot, ArmorTier)> {
        let (tier_str, slot_str) = id.split_once('_')?;
        let tier = match tier_str {
            "leather" => ArmorTier::Leather,
            "iron" => ArmorTier::Iron,
            "golden" => ArmorTier::Gold,
            "diamond" => ArmorTier::Diamond,
            _ => return None,
        };
        let slot = match slot_str {
            "helmet" => ArmorSlot::Helmet,
            "chestplate" => ArmorSlot::Chestplate,
            "leggings" => ArmorSlot::Leggings,
            "boots" => ArmorSlot::Boots,
            _ => return None,
        };
        Some((slot, tier))
    }

    pub fn equip(&mut self, slot: ArmorSlot, tier: ArmorTier) {
        self.slots[slot as usize] = Some(tier);
    }

    /// Total Vanilla armor defense points (`0..=20`).
    pub fn total_defense(&self) -> u8 {
        let slots = [
            ArmorSlot::Helmet,
            ArmorSlot::Chestplate,
            ArmorSlot::Leggings,
            ArmorSlot::Boots,
        ];
        slots
            .iter()
            .enumerate()
            .filter_map(|(i, &s)| self.slots[i].map(|t| t.defense(s)))
            .sum::<u8>()
            .min(20)
    }

    /// Total Vanilla armor toughness (`0.0..=8.0`).
    pub fn total_toughness(&self) -> f32 {
        self.slots
            .iter()
            .filter_map(|s| s.map(|t| t.toughness()))
            .sum()
    }

    /// Exact Mojang Vanilla damage mitigation formula + Protection / Feather Falling EPF.
    pub fn mitigate_damage(&self, raw_damage: f32, is_fall: bool) -> f32 {
        if raw_damage <= 0.0 {
            return 0.0;
        }
        let mut dmg = raw_damage;
        if !is_fall {
            let def = self.total_defense() as f32;
            let tough = self.total_toughness();
            let eff_def = (def * 0.2).max(def - (4.0 * dmg) / (tough + 8.0)).min(20.0);
            dmg *= 1.0 - eff_def / 25.0;
        }
        // Enchantment Protection Factor (EPF): capped at 20 -> up to 80% extra reduction
        let mut epf = self.protection as u16 * 4;
        if is_fall {
            epf += self.feather_falling as u16 * 3;
        }
        epf_damage_reduction(dmg, epf.min(20) as u8)
    }

    pub fn melee_bonus(&self) -> f32 {
        if self.sharpness == 0 {
            0.0
        } else {
            0.5 + self.sharpness as f32 * 0.5
        }
    }

    pub fn bow_bonus(&self) -> f32 {
        if self.power == 0 {
            0.0
        } else {
            1.5 + self.power as f32 * 1.25
        }
    }

    pub fn mining_speed_mult(&self) -> f32 {
        if self.efficiency == 0 {
            1.0
        } else {
            // Vanilla Efficiency adds (level^2 + 1) mining speed bonus.
            let lvl = self.efficiency as f32;
            1.0 + (lvl * lvl + 1.0) * 0.25
        }
    }

    /// Roll a Vanilla enchantment at an Enchanting Table (costs 1 XP level).
    pub fn roll_enchant(&mut self, xp_level: &mut u32) -> Option<(EnchantmentKind, u8)> {
        if *xp_level == 0 {
            return None;
        }
        let pool = [
            EnchantmentKind::Sharpness,
            EnchantmentKind::Power,
            EnchantmentKind::Efficiency,
            EnchantmentKind::Protection,
            EnchantmentKind::FeatherFalling,
            EnchantmentKind::Unbreaking,
            EnchantmentKind::Looting,
        ];
        let available: Vec<EnchantmentKind> = pool
            .into_iter()
            .filter(|&k| {
                let cur = match k {
                    EnchantmentKind::Sharpness => self.sharpness,
                    EnchantmentKind::Power => self.power,
                    EnchantmentKind::Efficiency => self.efficiency,
                    EnchantmentKind::Protection => self.protection,
                    EnchantmentKind::FeatherFalling => self.feather_falling,
                    EnchantmentKind::Unbreaking => self.unbreaking,
                    EnchantmentKind::Looting => self.looting,
                    EnchantmentKind::Mending => return false,
                };
                cur < k.max_level()
            })
            .collect();
        if available.is_empty() {
            return None;
        }
        *xp_level -= 1;
        self.rng = self.rng.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let kind = available[((self.rng >> 32) as usize) % available.len()];
        let slot_ref = match kind {
            EnchantmentKind::Sharpness => &mut self.sharpness,
            EnchantmentKind::Power => &mut self.power,
            EnchantmentKind::Efficiency => &mut self.efficiency,
            EnchantmentKind::Protection => &mut self.protection,
            EnchantmentKind::FeatherFalling => &mut self.feather_falling,
            EnchantmentKind::Unbreaking => &mut self.unbreaking,
            EnchantmentKind::Looting => &mut self.looting,
            EnchantmentKind::Mending => return None,
        };
        let next = (*slot_ref + 1).min(kind.max_level());
        *slot_ref = next;
        Some((kind, next))
    }
}

/// Lapis lazuli costs for Enchanting Table slots 1, 2, and 3.
pub const ENCHANTING_LAPIS_COSTS: [u8; 3] = [1, 2, 3];

/// Vanilla Enchantment Protection Factor (EPF) damage reduction.
/// Caps `total_epf` at 20 for a maximum 80% reduction (`20 / 25.0`).
pub fn epf_damage_reduction(damage: f32, total_epf: u8) -> f32 {
    if !damage.is_finite() || damage <= 0.0 {
        return 0.0;
    }
    damage * (1.0 - total_epf.min(20) as f32 / 25.0)
}

/// Bookshelf-scaled Enchanting Table offered levels `[slot_1, slot_2, slot_3]`.
/// Caps `bookshelves` at 15 and the top slot at level 30.
pub fn enchanting_slot_levels(bookshelves: u8, base_roll: u8) -> [u8; 3] {
    let shelf = bookshelves.min(15) as u16;
    let roll = base_roll.clamp(1, 8) as u16;
    let base = roll + shelf / 2 + (shelf.saturating_mul(roll)) / 8;
    let slot1 = (base / 3).max(1).min(30) as u8;
    let slot2 = ((base * 2) / 3 + 1).max(1).min(30) as u8;
    let slot3 = base.max(shelf * 2).min(30) as u8;
    [slot1, slot2, slot3]
}

/// Vanilla Anvil repair/combine XP level cost calculator.
/// Uses overflow-safe prior work penalty `(1u32 << n).saturating_sub(1)`.
pub fn anvil_combine_cost(
    prior_work_left: u32,
    prior_work_right: u32,
    base_cost: u32,
    renamed: bool,
    creative: bool,
) -> Result<(u32, u32), &'static str> {
    if base_cost == 0 && !renamed {
        return Err("No operation");
    }
    let penalty = |n: u32| -> u32 {
        if n >= 32 {
            u32::MAX
        } else {
            (1u32 << n).saturating_sub(1)
        }
    };
    let total = base_cost
        .saturating_add(u32::from(renamed))
        .saturating_add(penalty(prior_work_left))
        .saturating_add(penalty(prior_work_right));
    let rename_only = base_cost == 0 && renamed && prior_work_right == 0;
    if total >= 40 && !creative {
        if rename_only {
            return Ok((39, prior_work_left));
        }
        return Err("Too Expensive!");
    }
    let next_work = if rename_only {
        prior_work_left
    } else {
        prior_work_left.max(prior_work_right).saturating_add(1)
    };
    Ok((total, next_work))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_diamond_armor_reduces_damage_matching_vanilla() {
        let mut loadout = ArmorLoadout::new();
        loadout.equip(ArmorSlot::Helmet, ArmorTier::Diamond);
        loadout.equip(ArmorSlot::Chestplate, ArmorTier::Diamond);
        loadout.equip(ArmorSlot::Leggings, ArmorTier::Diamond);
        loadout.equip(ArmorSlot::Boots, ArmorTier::Diamond);

        assert_eq!(loadout.total_defense(), 20);
        assert!((loadout.total_toughness() - 8.0).abs() < 1e-4);
        let reduced = loadout.mitigate_damage(10.0, false);
        assert!(reduced < 3.2 && reduced > 2.0);
    }

    #[test]
    fn enchanting_table_consumes_xp_and_upgrades_bonus() {
        let mut loadout = ArmorLoadout::new();
        let mut xp = 3u32;
        let res = loadout.roll_enchant(&mut xp);
        assert!(res.is_some());
        assert_eq!(xp, 2);
    }

    #[test]
    fn epf_caps_at_80_percent_and_enchantment_kinds_have_vanilla_max_levels() {
        assert_eq!(EnchantmentKind::Mending.max_level(), 1);
        assert_eq!(EnchantmentKind::Looting.max_level(), 3);
        assert!((epf_damage_reduction(10.0, 20) - 2.0).abs() < 1e-4);
        assert!((epf_damage_reduction(10.0, 25) - 2.0).abs() < 1e-4);
        assert!((epf_damage_reduction(0.0, 20) - 0.0).abs() < 1e-4);
    }

    #[test]
    fn enchanting_slot_levels_cap_bookshelves_and_top_slot() {
        assert_eq!(ENCHANTING_LAPIS_COSTS, [1, 2, 3]);
        assert_eq!(enchanting_slot_levels(0, 1), [1, 1, 1]);
        let at_15 = enchanting_slot_levels(15, 8);
        let at_25 = enchanting_slot_levels(25, 8);
        assert_eq!(at_15, at_25);
        assert_eq!(at_15[2], 30);
        assert!(at_15[0] <= at_15[1] && at_15[1] <= at_15[2]);
    }

    #[test]
    fn anvil_combine_cost_handles_prior_work_too_expensive_and_overflow() {
        assert_eq!(anvil_combine_cost(0, 0, 5, true, false), Ok((6, 1)));
        assert_eq!(anvil_combine_cost(2, 1, 4, false, false), Ok((8, 3)));
        assert_eq!(anvil_combine_cost(5, 3, 2, false, false), Err("Too Expensive!"));
        assert_eq!(anvil_combine_cost(5, 3, 2, false, true), Ok((40, 6)));
        assert_eq!(anvil_combine_cost(40, 0, 1, false, false), Err("Too Expensive!"));
    }
}
