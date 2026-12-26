#![allow(clippy::too_many_arguments, clippy::type_complexity)]
//! Player inventory, survival vitals, status effects, 2x2/3x3 crafting,
//! and interactive Furnace smelting powered by `rc-data`.
//! Split into `state`, `actions`, `tooltip`, and `containers`.

pub mod actions;
pub mod catalog_sync;
pub mod containers;
pub mod state;
pub mod tooltip;
pub mod villager;

pub use containers::*;
pub use state::*;
pub use villager::*;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eating_food_and_potions_updates_vitals_and_effects() {
        let mut inv = PlayerInventory::new();
        inv.health = 10.0;
        inv.hunger = 10.0;
        inv.selected_slot = 7; // Steak
        assert!(inv.try_consume_selected().is_some());
        assert_eq!(inv.hunger, 18.0);
        assert_eq!(inv.health, 12.0);

        inv.selected_slot = 8; // Night Vision potion
        assert!(inv.try_consume_selected().is_some());
        assert!(inv.has_effect(StatusEffectKind::NightVision));
    }

    #[test]
    fn crafting_and_furnace_smelting_work_end_to_end() {
        let mut inv = PlayerInventory::new();
        // Craft Oak Planks x4 from Oak Log (recipe 0)
        assert!(inv.craft_recipe(0).is_some());
        assert!(inv.count_item("oak_planks") >= 4);

        // Smelt Raw Iron -> Iron Ingot in Furnace
        let raw_iron = inv.find_catalog_idx("raw_iron").unwrap();
        let coal = inv.find_catalog_idx("coal").unwrap();
        inv.furnace.input = Some(ItemStack {
            catalog_idx: raw_iron,
            count: 2,
            components: None,
        });
        inv.furnace.fuel = Some(ItemStack {
            catalog_idx: coal,
            count: 1,
            components: None,
        });
        for _ in 0..60 {
            inv.tick(0.1, false, false);
        }
        assert!(inv.furnace.output.is_some());
        assert!(inv.furnace_take_output().is_some());
        assert!(inv.count_item("iron_ingot") >= 1);
    }

    #[test]
    fn split_and_quick_move_hotbar_slots() {
        let mut inv = PlayerInventory::new();
        // Hotbar slot 3 starts with 32 cobblestone
        assert_eq!(inv.hotbar[3].as_ref().unwrap().count, 32);
        assert!(inv.split_hotbar_slot(3).is_some());
        assert_eq!(inv.hotbar[3].as_ref().unwrap().count, 16);
        assert!(inv.quick_move_hotbar_to_storage(3).is_some());
        assert!(inv.hotbar[3].is_none());
        assert_eq!(inv.count_item("cobblestone"), 32);
    }

    #[test]
    fn fire_resistance_blocks_fire_damage_and_tool_shatters_at_zero() {
        let mut inv = PlayerInventory::new();
        let start_hp = inv.health;
        inv.add_effect(StatusEffectKind::FireResistance, 30.0);
        assert!(!inv.apply_fire_damage(5.0));
        assert_eq!(inv.health, start_hp);

        // Damage diamond pickaxe in slot 0 until it shatters
        inv.selected_slot = 0;
        let mut broke = false;
        for _ in 0..10 {
            if inv.damage_selected_tool(0.35) {
                broke = true;
                break;
            }
        }
        assert!(broke);
        assert!(inv.hotbar[0].is_none());
    }

    #[test]
    fn craft_all_and_shield_durability_work() {
        let mut inv = PlayerInventory::new();
        // Oak Log (16) -> Oak Planks x4 (recipe 0)
        assert!(inv.can_craft_idx(0));
        let msg = inv.craft_recipe_all(0).expect("craft all should succeed");
        assert!(msg.contains("16X"));
        assert!(inv.count_item("oak_planks") >= 64);

        // Shield durability degrades and shatters at 0
        let mut shield_broke = false;
        for _ in 0..10 {
            if inv.damage_offhand_shield(0.35) {
                shield_broke = true;
                break;
            }
        }
        assert!(shield_broke);
        assert!(inv.offhand_durability.is_none());
    }

    #[test]
    fn java_q_drop_f_swap_and_pick_block_work() {
        let mut inv = PlayerInventory::new();
        // Slot 2 has 16 oak_log -> drop 1, then drop stack
        inv.selected_slot = 2;
        let (id, qty, _) = inv.drop_selected(false).expect("drop 1");
        assert_eq!(id, "oak_log");
        assert_eq!(qty, 1);
        assert_eq!(inv.hotbar[2].as_ref().unwrap().count, 15);
        let (_, qty_all, _) = inv.drop_selected(true).expect("drop stack");
        assert_eq!(qty_all, 15);
        assert!(inv.hotbar[2].is_none());

        // F-key bidirectional off-hand swap
        inv.selected_slot = 3; // 32 cobblestone
        let mut offhand = None;
        inv.swap_selected_with_offhand(&mut offhand);
        assert!(inv.hotbar[3].is_none());
        assert_eq!(offhand.unwrap().0, 32);
        inv.swap_selected_with_offhand(&mut offhand);
        assert!(offhand.is_none());
        assert_eq!(inv.hotbar[3].as_ref().unwrap().count, 32);

        // Middle-click pick block switches to cobblestone slot 3
        inv.selected_slot = 0;
        let reg = rc_world::BlockRegistry::bootstrap_vanilla_subset();
        assert!(inv.pick_block(rc_data::blocks::COBBLESTONE, &reg).is_some());
        assert_eq!(inv.selected_slot, 3);
        inv.give_item("redstone_lamp", 1);
        assert!(
            inv.pick_block(rc_data::blocks::REDSTONE_LAMP_ON, &reg)
                .is_some()
        );
    }
}

#[cfg(test)]
mod bundle_tests {
    use super::*;

    #[test]
    fn bundle_weight_and_selection_cycle_match_1_21_2() {
        let mut b = BundleContents {
            items: vec![
                ("diamond".into(), 12),
                ("bread".into(), 20),
                ("emerald".into(), 32),
            ],
            selected_idx: 0,
        };
        assert_eq!(b.weight(), 64);
        b.cycle_selection(1);
        assert_eq!(b.selected_idx, 1);
        b.cycle_selection(-2);
        assert_eq!(b.selected_idx, 2);
    }

    #[test]
    fn saved_hotbar_roundtrips_1_12_creative_toolbar() {
        let mut inv = PlayerInventory::new();
        inv.save_hotbar(2);
        let original = inv.hotbar[0].as_ref().map(|s| s.catalog_idx);
        inv.hotbar[0] = None;
        inv.load_hotbar(2);
        assert_eq!(inv.hotbar[0].as_ref().map(|s| s.catalog_idx), original);
    }
}

#[cfg(test)]
mod v70_station_tests {
    use super::*;

    #[test]
    fn crafter_slots_enchanting_and_stonecutter_work_end_to_end() {
        let mut inv = PlayerInventory::new_empty_survival();
        assert!(inv.toggle_crafter_slot(4));
        assert_eq!(inv.crafter_disabled_mask, 1 << 4);
        assert!(!inv.toggle_crafter_slot(4));
        assert_eq!(inv.crafter_disabled_mask, 0);

        inv.xp_level = 5;
        // Survival enchanting requires lapis_lazuli (1/2/3 for tiers 1/2/3)
        assert!(inv.enchant_tier(1).is_none());
        inv.give_item("lapis_lazuli", 3);
        assert!(inv.enchant_tier(1).is_some());
        assert_eq!(inv.armor_loadout.sharpness, 1);
        assert_eq!(inv.xp_level, 4);
        assert_eq!(inv.count_item("lapis_lazuli"), 2);
        assert!(inv.grindstone_disenchant().is_some());
        assert_eq!(inv.armor_loadout.sharpness, 0);
        assert_eq!(inv.xp_level, 5);

        inv.give_item("cobblestone", 2);
        assert!(inv.stonecut_variant("stone_bricks").is_some());
    }

    #[test]
    fn vanilla_xp_level_curve_matches_java() {
        assert_eq!(xp_for_next_level(0), 7);
        assert_eq!(xp_for_next_level(15), 37);
        assert_eq!(xp_for_next_level(16), 42);
        assert_eq!(xp_for_next_level(30), 112);
        assert_eq!(xp_for_next_level(31), 121);
        assert_eq!(total_xp_for_level(0), 0);
        assert_eq!(total_xp_for_level(16), 352);
        assert_eq!(total_xp_for_level(31), 1507);
    }

    #[test]
    fn brewing_stand_follows_vanilla_recipes_fuel_and_timer() {
        let mut stand = BrewingStandState {
            bottles: [Some("water_bottle"), Some("water_bottle"), None],
            ingredient: Some("nether_wart"),
            ..Default::default()
        };
        assert!(!stand.step(20.0));
        assert_eq!(stand.bottles[0], Some("water_bottle"));

        stand.refuel();
        assert_eq!(stand.fuel_uses, 20);
        assert!(!stand.step(19.9));
        assert!(stand.step(0.2));
        assert_eq!(stand.fuel_uses, 19);
        assert_eq!(
            stand.bottles,
            [Some("awkward_potion"), Some("awkward_potion"), None]
        );
        assert!(stand.ingredient.is_none());

        stand.ingredient = Some("glistering_melon_slice");
        assert!(stand.step(20.0));
        assert_eq!(stand.bottles[0], Some("potion_healing"));

        stand.ingredient = Some("fermented_spider_eye");
        assert!(stand.step(20.0));
        assert_eq!(stand.bottles[0], Some("potion_harming"));
    }

    #[test]
    fn v75_wired_inventory_systems_work_end_to_end() {
        let mut inv = PlayerInventory::new();
        // 1. Villager trader wired: executes trade, advances XP/level, locks at max_uses
        inv.give_item("emerald", 64);
        let msg = inv
            .execute_villager_trade(5)
            .expect("totem trade should succeed");
        assert!(msg.contains("TRADED"));
        assert_eq!(inv.villager_trader.xp, 30);
        assert_eq!(
            inv.villager_trader.level,
            crate::villager::VillagerLevel::Apprentice
        );
        assert!(inv.execute_villager_trade(5).is_some());
        assert!(inv.execute_villager_trade(5).is_some());
        let locked = inv
            .execute_villager_trade(5)
            .expect("4th trade returns locked message");
        assert!(locked.contains("LOCKED"));

        // 2. Brewing stand wired: 1 blaze_powder fuels 20 uses, unified 20s brewing cycle + busy guard
        inv.give_item("blaze_powder", 1);
        inv.give_item("magma_cream", 2);
        let q1 = inv.brew_potion(0).expect("queue first brew");
        assert!(q1.contains("BREWING"));
        assert_eq!(inv.brewing_stand.fuel_uses, 20);
        let busy = inv
            .brew_potion(0)
            .expect("busy guard should report in-progress");
        assert!(busy.contains("IN PROGRESS"));
        assert_eq!(inv.count_item("magma_cream"), 1); // busy call must not consume extra reagent
        inv.tick(20.1, false, false);
        assert_eq!(inv.brewing_stand.fuel_uses, 19);
        assert!(inv.count_item("potion_fire_res") >= 1);
        assert!(inv.brew_potion(0).is_some());
        inv.tick(20.1, false, false);
        assert_eq!(inv.brewing_stand.fuel_uses, 18);

        // 3. Anvil prior-work escalation & Too Expensive cap
        inv.xp_level = 50;
        let tool_slot = inv
            .hotbar
            .iter()
            .position(|s| {
                s.as_ref()
                    .map(|x| inv.catalog[x.catalog_idx].is_tool_shape)
                    .unwrap_or(false)
            })
            .unwrap_or(0);
        inv.selected_slot = tool_slot;
        inv.anvil_prior_work[tool_slot] = 6; // penalty = 63 >= 40
        let exp = inv
            .anvil_repair_selected()
            .expect("should report too expensive");
        assert!(exp.contains("TOO EXPENSIVE"));

        // 4. Blast Furnace 2x smelting speed
        inv.furnace.variant = crate::containers::FurnaceVariant::BlastFurnace;
        inv.furnace.burn_remaining = 20.0;
        inv.furnace.burn_max = 20.0;
        if let Some(iron_idx) = inv
            .find_catalog_idx("iron_ore")
            .or_else(|| inv.find_catalog_idx("raw_iron"))
        {
            inv.furnace.input = Some(ItemStack {
                catalog_idx: iron_idx,
                count: 1,
                components: None,
            });
            inv.tick_furnace(1.0);
            assert!(inv.furnace.smelt_duration > 0.0);
            let blast_dur = inv.furnace.smelt_duration;
            inv.furnace.variant = crate::containers::FurnaceVariant::Furnace;
            inv.tick_furnace(0.1);
            assert!((inv.furnace.smelt_duration - blast_dur * 2.0).abs() < 1e-4);
        }
    }
}

#[cfg(test)]
mod n30_click_type_tests {
    use super::*;
    use rc_proto::play_send::HashedStack;

    fn hs(inv: &PlayerInventory, id: &str, count: i32) -> Option<HashedStack> {
        let idx = inv
            .find_catalog_idx(id)
            .unwrap_or_else(|| panic!("missing catalog item {id}"));
        Some(HashedStack::simple(idx as i32, count))
    }

    #[test]
    fn all_7_click_types_and_changed_slots_assertions() {
        let mut inv = PlayerInventory::new_empty_survival();
        let mut offhand = None;
        let cobble = inv.find_catalog_idx("cobblestone").unwrap();
        let oak = inv.find_catalog_idx("oak_log").unwrap();
        let torch = inv.find_catalog_idx("torch").unwrap();

        // Mode 0: Pickup (right-click split, place 1, left-click merge, drop outside -999)
        inv.hotbar[0] = Some(ItemStack {
            catalog_idx: cobble,
            count: 10,
            components: None,
        });
        let tx = inv.execute_container_click(36, 1, 0, &mut offhand);
        assert_eq!(tx.mode, 0);
        assert_eq!(tx.carried, hs(&inv, "cobblestone", 5));
        assert_eq!(tx.changed_slots, vec![(36, hs(&inv, "cobblestone", 5))]);

        let tx = inv.execute_container_click(37, 1, 0, &mut offhand);
        assert_eq!(tx.carried, hs(&inv, "cobblestone", 4));
        assert_eq!(tx.changed_slots, vec![(37, hs(&inv, "cobblestone", 1))]);

        let tx = inv.execute_container_click(-999, 1, 0, &mut offhand);
        assert_eq!(tx.carried, hs(&inv, "cobblestone", 3));
        assert!(tx.changed_slots.is_empty());

        let tx = inv.execute_container_click(-999, 0, 0, &mut offhand);
        assert!(tx.carried.is_none());

        // Mode 1: Quick Move (Shift+click hotbar -> storage)
        let tx = inv.execute_container_click(36, 0, 1, &mut offhand);
        assert_eq!(tx.mode, 1);
        assert!(tx.carried.is_none());
        assert!(tx.changed_slots.contains(&(9, hs(&inv, "cobblestone", 5))));
        assert!(tx.changed_slots.contains(&(36, None)));

        // Mode 2: Swap (hotbar key 1..9 & offhand button=40)
        inv.hotbar[1] = Some(ItemStack {
            catalog_idx: oak,
            count: 3,
            components: None,
        });
        let tx = inv.execute_container_click(9, 1, 2, &mut offhand);
        assert_eq!(tx.mode, 2);
        assert_eq!(
            tx.changed_slots,
            vec![
                (9, hs(&inv, "oak_log", 3)),
                (37, hs(&inv, "cobblestone", 5))
            ]
        );
        let tx = inv.execute_container_click(9, 40, 2, &mut offhand);
        assert_eq!(tx.mode, 2);
        assert!(tx.changed_slots.contains(&(9, None)));
        assert!(tx.changed_slots.contains(&(45, hs(&inv, "oak_log", 3))));
        assert!(inv.offhand_stack.is_some());

        // Mode 3: Clone (Survival ignored, Creative produces full 64 stack)
        inv.mode = GameMode::Survival;
        let tx = inv.execute_container_click(37, 2, 3, &mut offhand);
        assert!(tx.carried.is_none());
        inv.mode = GameMode::Creative;
        let tx = inv.execute_container_click(37, 2, 3, &mut offhand);
        assert_eq!(tx.mode, 3);
        assert_eq!(tx.carried, hs(&inv, "cobblestone", 64));
        inv.cursor_item = None;
        inv.mode = GameMode::Survival;

        // Mode 4: Throw (Q=1, Ctrl+Q=stack)
        inv.hotbar[2] = Some(ItemStack {
            catalog_idx: torch,
            count: 3,
            components: None,
        });
        let tx = inv.execute_container_click(38, 0, 4, &mut offhand);
        assert_eq!(tx.mode, 4);
        assert_eq!(tx.changed_slots, vec![(38, hs(&inv, "torch", 2))]);
        let tx = inv.execute_container_click(38, 1, 4, &mut offhand);
        assert_eq!(tx.changed_slots, vec![(38, None)]);

        // Mode 5: Quick Craft drag (0->1->2 left even split, 4->5->6 right single)
        inv.cursor_item = Some(ItemStack {
            catalog_idx: cobble,
            count: 10,
            components: None,
        });
        let b = inv.begin_quick_craft(0).unwrap();
        assert_eq!((b.mode, b.slot, b.button), (5, -999, 0));
        let a1 = inv.add_quick_craft_slot(10).unwrap();
        assert_eq!((a1.mode, a1.slot, a1.button), (5, 10, 1));
        assert!(inv.add_quick_craft_slot(11).is_some());
        assert!(inv.add_quick_craft_slot(12).is_some());
        let f = inv.finish_quick_craft(&mut offhand).unwrap();
        assert_eq!((f.mode, f.slot, f.button), (5, -999, 2));
        assert_eq!(f.carried, hs(&inv, "cobblestone", 1));
        assert_eq!(
            f.changed_slots,
            vec![
                (10, hs(&inv, "cobblestone", 3)),
                (11, hs(&inv, "cobblestone", 3)),
                (12, hs(&inv, "cobblestone", 3)),
            ]
        );

        inv.cursor_item = Some(ItemStack {
            catalog_idx: cobble,
            count: 5,
            components: None,
        });
        let b_r = inv.begin_quick_craft(1).unwrap();
        assert_eq!(b_r.button, 4);
        assert_eq!(inv.add_quick_craft_slot(13).unwrap().button, 5);
        assert_eq!(inv.add_quick_craft_slot(14).unwrap().button, 5);
        let f_r = inv.finish_quick_craft(&mut offhand).unwrap();
        assert_eq!(f_r.button, 6);
        assert_eq!(f_r.carried, hs(&inv, "cobblestone", 3));
        assert_eq!(
            f_r.changed_slots,
            vec![
                (13, hs(&inv, "cobblestone", 1)),
                (14, hs(&inv, "cobblestone", 1))
            ]
        );

        // Mode 6: Pickup All (double-click gathers matching stacks onto cursor)
        inv.storage[0] = Some(ItemStack {
            catalog_idx: cobble,
            count: 64,
            components: None,
        }); // slot 9
        inv.cursor_item = Some(ItemStack {
            catalog_idx: cobble,
            count: 30,
            components: None,
        });
        let tx = inv.execute_container_click(36, 0, 6, &mut offhand);
        assert_eq!(tx.mode, 6);
        assert_eq!(tx.carried, hs(&inv, "cobblestone", 64));
        assert!(!tx.changed_slots.is_empty());
    }
}
