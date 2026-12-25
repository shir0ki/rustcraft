//! Complete Vanilla Java Edition `26.4.1` (protocol 779) Smithing Template catalog.
//!
//! Covers all 19 Vanilla Smithing Templates (1 Netherite Upgrade + 18 Armor Trims),
//! aligned 1:1 with `minecraft:item` protocol IDs `1607..=1625` from `registries.json`.

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct SmithingTemplateDef {
    pub protocol_id: i32,
    pub id: &'static str,
    pub display_name: &'static str,
    pub source_structure: &'static str,
    pub is_netherite_upgrade: bool,
}

/// All 19 Vanilla `26.4.1` Smithing Templates in exact registry protocol-ID order (`1607..=1625`).
pub const SMITHING_TEMPLATES_26_4_1: [SmithingTemplateDef; 19] = [
    SmithingTemplateDef {
        protocol_id: 1607,
        id: "minecraft:netherite_upgrade_smithing_template",
        display_name: "Netherite Upgrade",
        source_structure: "Bastion Remnant",
        is_netherite_upgrade: true,
    },
    SmithingTemplateDef {
        protocol_id: 1608,
        id: "minecraft:sentry_armor_trim_smithing_template",
        display_name: "Sentry Armor Trim",
        source_structure: "Pillager Outpost",
        is_netherite_upgrade: false,
    },
    SmithingTemplateDef {
        protocol_id: 1609,
        id: "minecraft:dune_armor_trim_smithing_template",
        display_name: "Dune Armor Trim",
        source_structure: "Desert Pyramid",
        is_netherite_upgrade: false,
    },
    SmithingTemplateDef {
        protocol_id: 1610,
        id: "minecraft:coast_armor_trim_smithing_template",
        display_name: "Coast Armor Trim",
        source_structure: "Shipwreck",
        is_netherite_upgrade: false,
    },
    SmithingTemplateDef {
        protocol_id: 1611,
        id: "minecraft:wild_armor_trim_smithing_template",
        display_name: "Wild Armor Trim",
        source_structure: "Jungle Temple",
        is_netherite_upgrade: false,
    },
    SmithingTemplateDef {
        protocol_id: 1612,
        id: "minecraft:ward_armor_trim_smithing_template",
        display_name: "Ward Armor Trim",
        source_structure: "Ancient City",
        is_netherite_upgrade: false,
    },
    SmithingTemplateDef {
        protocol_id: 1613,
        id: "minecraft:eye_armor_trim_smithing_template",
        display_name: "Eye Armor Trim",
        source_structure: "Stronghold",
        is_netherite_upgrade: false,
    },
    SmithingTemplateDef {
        protocol_id: 1614,
        id: "minecraft:vex_armor_trim_smithing_template",
        display_name: "Vex Armor Trim",
        source_structure: "Woodland Mansion",
        is_netherite_upgrade: false,
    },
    SmithingTemplateDef {
        protocol_id: 1615,
        id: "minecraft:tide_armor_trim_smithing_template",
        display_name: "Tide Armor Trim",
        source_structure: "Ocean Monument (Elder Guardian)",
        is_netherite_upgrade: false,
    },
    SmithingTemplateDef {
        protocol_id: 1616,
        id: "minecraft:snout_armor_trim_smithing_template",
        display_name: "Snout Armor Trim",
        source_structure: "Bastion Remnant",
        is_netherite_upgrade: false,
    },
    SmithingTemplateDef {
        protocol_id: 1617,
        id: "minecraft:rib_armor_trim_smithing_template",
        display_name: "Rib Armor Trim",
        source_structure: "Nether Fortress",
        is_netherite_upgrade: false,
    },
    SmithingTemplateDef {
        protocol_id: 1618,
        id: "minecraft:spire_armor_trim_smithing_template",
        display_name: "Spire Armor Trim",
        source_structure: "End City",
        is_netherite_upgrade: false,
    },
    SmithingTemplateDef {
        protocol_id: 1619,
        id: "minecraft:wayfinder_armor_trim_smithing_template",
        display_name: "Wayfinder Armor Trim",
        source_structure: "Trail Ruins",
        is_netherite_upgrade: false,
    },
    SmithingTemplateDef {
        protocol_id: 1620,
        id: "minecraft:shaper_armor_trim_smithing_template",
        display_name: "Shaper Armor Trim",
        source_structure: "Trail Ruins",
        is_netherite_upgrade: false,
    },
    SmithingTemplateDef {
        protocol_id: 1621,
        id: "minecraft:silence_armor_trim_smithing_template",
        display_name: "Silence Armor Trim",
        source_structure: "Ancient City",
        is_netherite_upgrade: false,
    },
    SmithingTemplateDef {
        protocol_id: 1622,
        id: "minecraft:raiser_armor_trim_smithing_template",
        display_name: "Raiser Armor Trim",
        source_structure: "Trail Ruins",
        is_netherite_upgrade: false,
    },
    SmithingTemplateDef {
        protocol_id: 1623,
        id: "minecraft:host_armor_trim_smithing_template",
        display_name: "Host Armor Trim",
        source_structure: "Trail Ruins",
        is_netherite_upgrade: false,
    },
    SmithingTemplateDef {
        protocol_id: 1624,
        id: "minecraft:flow_armor_trim_smithing_template",
        display_name: "Flow Armor Trim",
        source_structure: "Trial Chambers (Ominous Vault)",
        is_netherite_upgrade: false,
    },
    SmithingTemplateDef {
        protocol_id: 1625,
        id: "minecraft:bolt_armor_trim_smithing_template",
        display_name: "Bolt Armor Trim",
        source_structure: "Trial Chambers (Vault)",
        is_netherite_upgrade: false,
    },
];

/// Lookup a Vanilla `26.4.1` Smithing Template by its `minecraft:item` protocol ID (`1607..=1625`).
pub fn smithing_template_by_protocol_id(protocol_id: i32) -> Option<&'static SmithingTemplateDef> {
    if !(1607..=1625).contains(&protocol_id) {
        return None;
    }
    SMITHING_TEMPLATES_26_4_1.get((protocol_id - 1607) as usize)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_19_vanilla_26_4_1_smithing_templates_are_contiguous() {
        assert_eq!(SMITHING_TEMPLATES_26_4_1.len(), 19);
        for (i, t) in SMITHING_TEMPLATES_26_4_1.iter().enumerate() {
            let expected_id = 1607 + i as i32;
            assert_eq!(t.protocol_id, expected_id);
            assert_eq!(smithing_template_by_protocol_id(expected_id), Some(t));
        }
        assert!(
            smithing_template_by_protocol_id(1607)
                .unwrap()
                .is_netherite_upgrade
        );
        assert_eq!(
            smithing_template_by_protocol_id(1625).unwrap().id,
            "minecraft:bolt_armor_trim_smithing_template"
        );
        assert!(smithing_template_by_protocol_id(1606).is_none());
        assert!(smithing_template_by_protocol_id(1626).is_none());
    }
}
