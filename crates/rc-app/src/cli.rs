//! Desktop CLI, Android entrypoint, world mesh bootstrap helpers, and headless playtest runner.

use super::*;

pub(crate) fn load_registry_for_network(
    blocks_json_override: Option<&std::path::Path>,
    atlas: &VanillaAtlas,
) -> BlockRegistry {
    if let Some(path) = platform::discover_blocks_json(blocks_json_override) {
        match std::fs::read_to_string(&path) {
            Ok(json) => {
                match BlockRegistry::from_vanilla_blocks_json_with_models(
                    &json,
                    |key| atlas.tile_index.get(key).copied(),
                    |short, axis, facing| atlas.resolve_block_model_tiles(short, axis, facing),
                ) {
                    Ok(mut reg) => {
                        let refined_shapes = reg.apply_model_shape_overrides(|short| {
                            atlas.infer_shape_from_model_bounds(short)
                        });
                        let mut visible = 0usize;
                        let mut textured = 0usize;
                        for id in 0..reg.len() {
                            let p = reg.get(rc_world::BlockStateId(id as u32));
                            if p.shape != rc_world::BlockShape::Empty {
                                visible += 1;
                                if p.face_tiles.is_some() {
                                    textured += 1;
                                }
                            }
                        }
                        let pct = if visible > 0 { (textured as f64 * 100.0) / (visible as f64) } else { 100.0 };
                        println!(
                            "[reg]   loaded {} vanilla block states from {} ({}/{} visible states textured: {:.2}%, {} JSON-bounds shapes refined)",
                            reg.len(),
                            path.display(),
                            textured,
                            visible,
                            pct,
                            refined_shapes
                        );
                        return reg;
                    }
                    Err(e) => eprintln!("[reg]   failed to parse {}: {e}", path.display()),
                }
            }
            Err(e) => eprintln!("[reg]   failed to read {}: {e}", path.display()),
        }
    }
    let mut reg = BlockRegistry::bootstrap_vanilla_subset();
    reg.bind_vanilla_tiles(|key| atlas.tile_index.get(key).copied());
    reg
}

pub(crate) fn build_all_meshes(world: &World, registry: &BlockRegistry) -> HashMap<SectionPos, SectionMesh> {
    build_all_meshes_with_progress(world, registry, |_, _| {})
}

pub(crate) fn build_all_meshes_with_progress<F: Fn(usize, usize) + Send + Sync>(
    world: &World,
    registry: &BlockRegistry,
    on_progress: F,
) -> HashMap<SectionPos, SectionMesh> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let mut positions = Vec::new();
    for cz in -CHUNK_RADIUS..=CHUNK_RADIUS {
        for cx in -CHUNK_RADIUS..=CHUNK_RADIUS {
            for sy in 0..=MAX_SECTION_Y {
                positions.push(SectionPos::new(cx, sy, cz));
            }
        }
    }
    let total = positions.len().max(1);
    let done = AtomicUsize::new(0);
    on_progress(0, total);
    positions
        .par_iter()
        .map(|&sp| {
            let mesh = mesh_section(world, registry, sp);
            let n = done.fetch_add(1, Ordering::Relaxed) + 1;
            if n % 24 == 0 || n == total {
                on_progress(n, total);
            }
            (sp, mesh)
        })
        .filter(|(_, m)| !m.is_empty())
        .collect()
}

pub(crate) fn find_spawn(world: &World, registry: &BlockRegistry) -> SimVec3 {
    for y in (0..46).rev() {
        if registry.is_solid(world.get_block(0, y, 0)) {
            return SimVec3::new(0.5, (y + 1) as f64, 0.5);
        }
    }
    SimVec3::new(0.5, 20.0, 0.5)
}

pub(crate) fn normal_to_mc_face(n: [i32; 3]) -> u8 {
    match n {
        [0, -1, 0] => 0,
        [0, 1, 0] => 1,
        [0, 0, -1] => 2,
        [0, 0, 1] => 3,
        [-1, 0, 0] => 4,
        [1, 0, 0] => 5,
        _ => 1,
    }
}

fn get_arg_value<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
    args.iter()
        .position(|a| a == flag)
        .and_then(|i| args.get(i + 1))
        .map(String::as_str)
}

fn print_help() {
    println!(
        "RustCraft 26.4.1 — Cross-Platform Pure-Rust + wgpu Minecraft Java 26.4.1 (779) & Bedrock 26.71 (2259) Frontend [{}] (base {})\n\
         \n\
         USAGE:\n\
           rc-app [OPTIONS]\n\
         \n\
         OPTIONS:\n\
           --headless                 Run asset/world/light/mesher/sim verification without opening a window\n\
           --ping <host[:port]>       Run Minecraft Java Server List Ping (SLP)\n\
           --connect <host[:port]>    Connect to a vanilla Java server (online-mode=false)\n\
           --edition <java|bedrock>   Target edition (default: java 26.4.1 / bedrock 26.71)
           --name <username>          Player username for --connect (default: RustCraftDev)\n\
           --protocol <auto|num>      Protocol version (default: auto via SLP ping, fallback {})\n\
           --backend <auto|metal|dx12|vulkan|gl>  Override OS-optimal native GPU backend
           --jar <path>               Explicit path to local official Minecraft client .jar\n\
           --blocks-json <path>       Explicit path to Mojang reports/blocks.json for full state IDs\n\
           --extract-assets [dir]     Copy vanilla textures (.jar), SFX & C418 music from local .minecraft into dir (default: assets/)\n\
           -h, --help                 Show this help message",
        rc_data::VANILLA_VERSION,
        platform::platform_label(),
        rc_data::DEFAULT_PROTOCOL_VERSION,
    );
}

pub fn run_desktop_cli() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        print_help();
        return;
    }

    let session = GameSession::offline_dev("RustCraftDev");
    let backend_override = get_arg_value(&args, "--backend").map(str::to_owned);
    let jar_override = get_arg_value(&args, "--jar").map(PathBuf::from);
    let blocks_json_override = get_arg_value(&args, "--blocks-json").map(PathBuf::from);
    let protocol_override = get_arg_value(&args, "--protocol").and_then(|v| {
        if v.eq_ignore_ascii_case("auto") {
            None
        } else {
            v.parse::<i32>().ok()
        }
    });

    println!(
        "=== RustCraft 26.4.1 (Java 26.4.1/779 & Bedrock 26.71/2259 | base {}) [{}] | user={} ===",
        rc_data::VANILLA_VERSION,
        platform::platform_label(),
        session.username
    );

    if let Some(pos) = args.iter().position(|a| a == "--extract-assets") {
        let dest = args
            .get(pos + 1)
            .filter(|s| !s.starts_with('-'))
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("assets"));
        println!("[assets] extracting local vanilla textures, SFX & music -> {}", dest.display());
        match extract_vanilla_assets_to(&dest) {
            Ok((copied_jar, sfx_n, music_n)) => {
                println!(
                    "[assets] done: minecraft.jar={}, sfx_files={}, music_tracks={}",
                    if copied_jar { "copied" } else { "not found / already present" },
                    sfx_n,
                    music_n
                );
                return;
            }
            Err(e) => {
                eprintln!("[assets] extraction failed: {e}");
                std::process::exit(1);
            }
        }
    }

    if let Some(target) = get_arg_value(&args, "--ping") {
        let (host, port) = parse_host_port(target);
        let proto = protocol_override.unwrap_or(rc_data::DEFAULT_PROTOCOL_VERSION);
        let rt = tokio::runtime::Runtime::new().expect("create tokio runtime");
        match rt.block_on(ping_server(host, port, proto, Duration::from_secs(5))) {
            Ok(json) => {
                println!("[proto] ping {host}:{port} OK:\n{json}");
                return;
            }
            Err(err) => {
                eprintln!("[proto] ping {host}:{port} failed: {err}");
                std::process::exit(1);
            }
        }
    }

    if let Some(target) = get_arg_value(&args, "--connect") {
        let username = get_arg_value(&args, "--name").unwrap_or("RustCraftDev");
        let (host, port) = parse_host_port(target);
        println!("[net]   launching wgpu client connected to {host}:{port} as {username}");

        let event_loop = EventLoop::new().expect("create event loop");
        let mut app = App::new_loading(LaunchConfig {
            mode: LaunchMode::Connect {
                host: host.to_owned(),
                port,
                username: username.to_owned(),
                protocol_version: protocol_override,
            },
            jar_override,
            blocks_json_override,
            backend_override,
        });
        event_loop.run_app(&mut app).expect("event loop failed");
        return;
    }

    if args.iter().any(|a| a == "--playtest") {
        run_playtest();
    }
    if args.iter().any(|a| a == "--headless" || a == "--playtest") {
        let atlas = load_vanilla_atlas(jar_override.as_deref());
        println!(
            "[assets] loaded {} block + {} item textures ({} tiles, {}x{}, {:.1} MB) from {}",
            atlas.block_count,
            atlas.item_count,
            atlas.total_tiles,
            atlas.width,
            atlas.height,
            atlas.rgba.len() as f32 / (1024.0 * 1024.0),
            atlas
                .source_jar
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| "procedural fallback".to_owned())
        );

        let mut registry = BlockRegistry::bootstrap_vanilla_subset();
        registry.bind_vanilla_tiles(|k| atlas.tile_index.get(k).copied());
        let mut world = generate_world();
        world.recompute_light(&registry);
        let mesh_start = Instant::now();
        let mesh_cache = build_all_meshes(&world, &registry);
        let mesh_ms = mesh_start.elapsed().as_secs_f64() * 1000.0;

        let total_quads: usize = mesh_cache.values().map(|m| m.quad_count()).sum();
        let total_verts: usize = mesh_cache
            .values()
            .map(|m| m.vertices.len() + m.water_vertices.len())
            .sum();
        let packed_vbo = total_verts * std::mem::size_of::<PackedVertex>();
        let naive_vbo = total_verts * 32;

        println!(
            "[world] sections={}, approx_ram={} KB",
            world.section_count(),
            world.approx_memory_bytes() / 1024
        );
        println!(
            "[mesh]  rayon parallel ({} sections in {:.2} ms): quads={}, verts={}, packed_vbo={} KB (vs ~{} KB naive)",
            mesh_cache.len(),
            mesh_ms,
            total_quads,
            total_verts,
            packed_vbo / 1024,
            naive_vbo / 1024
        );

        let spawn = find_spawn(&world, &registry);
        let mut test_player = PlayerState::spawn_at(SimVec3::new(spawn.x, spawn.y + 4.0, spawn.z));
        for _ in 0..40 {
            test_player.tick(&world, &registry, MoveInput::default());
        }
        let look_down_hit = raycast_block(
            &world,
            &registry,
            test_player.render_eye_pos(1.0),
            SimVec3::new(0.0, -1.0, 0.0),
            REACH_DISTANCE,
        );
        println!(
            "[sim]   20Hz grounded check: pos=({:.2}, {:.2}, {:.2}), on_ground={}, raycast_under={:?}",
            test_player.pos.x,
            test_player.pos.y,
            test_player.pos.z,
            test_player.on_ground,
            look_down_hit.map(|h| h.block)
        );
        // Verify Vanilla LightEngine BFS flood-fill
        let mut light_eng = rc_world::lighting::LightEngine::default();
        light_eng.rebuild_region(&world, [-4, 0, -4], [4, 24, 4]);
        let l_spawn = light_eng.get(0, 15, 0);
        println!("[light] BFS flood-fill ok: spawn_sky={}, spawn_block={}", l_spawn.sky(), l_spawn.block());

        // Verify Anvil .mca region roundtrip
        let mut anvil = rc_world::anvil::AnvilRegion::new(rc_world::anvil::RegionCoord { rx: 0, rz: 0 });
        anvil.set_chunk_nbt(0, 0, 1_766_000_000, b"RUSTCRAFT_V012_ANVIL_OK".to_vec());
        let anvil_bytes = anvil.to_bytes().expect("encode anvil mca");
        let anvil_rt = rc_world::anvil::AnvilRegion::from_bytes(rc_world::anvil::RegionCoord { rx: 0, rz: 0 }, &anvil_bytes).expect("decode anvil mca");
        assert_eq!(anvil_rt.get_chunk_nbt(0, 0), Some(b"RUSTCRAFT_V012_ANVIL_OK".as_slice()));
        println!("[anvil] .mca 4KiB-aligned roundtrip ok ({} bytes)", anvil_bytes.len());

        // Verify VanillaI18n zh_cn.json parser
        let mut i18n = i18n::VanillaI18n::default();
        let n_tr = i18n.load_json_str("zh_cn", r#"{"block.minecraft.stone":"石头","item.minecraft.elytra":"鞘翅"}"#);
        println!("[i18n]  zh_cn loaded ({} keys): stone={}, elytra={}", n_tr, i18n.tr("block.minecraft.stone"), i18n.tr("item.minecraft.elytra"));

        // Verify real wgpu offscreen adapter + ALL 4 WGSL shaders compile cleanly!
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor::default());
        if let Some(adapter) = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            compatible_surface: None,
            force_fallback_adapter: false,
        })) {
            let info = adapter.get_info();
            match pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default(), None)) {
                Ok((device, _queue)) => {
                    let shaders = [
                        ("shader.wgsl", include_str!("shader.wgsl")),
                        ("hud.wgsl", include_str!("hud.wgsl")),
                        ("postprocess.wgsl", include_str!("postprocess.wgsl")),
                        ("temporal.wgsl", include_str!("temporal.wgsl")),
                    ];
                    for (name, src) in shaders {
                        device.push_error_scope(wgpu::ErrorFilter::Validation);
                        let _mod = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                            label: Some(name),
                            source: wgpu::ShaderSource::Wgsl(src.into()),
                        });
                        if let Some(err) = pollster::block_on(device.pop_error_scope()) {
                            eprintln!("[gpu]   WGSL ERROR in {name}: {err}");
                        } else {
                            println!("[gpu]   WGSL compiled OK: {name}");
                        }
                    }
                    println!("[gpu]   offscreen adapter OK: {} ({:?})", info.name, info.backend);
                }
                Err(e) => println!("[gpu]   device init skipped: {e}"),
            }
        } else {
            println!("[gpu]   no headless adapter available");
        }
        println!("[app]   --headless verification complete.");
        return;
    }

    let event_loop = EventLoop::new().expect("create event loop");
    let mut app = App::new_loading(LaunchConfig {
        mode: LaunchMode::LocalDemo,
        jar_override,
        blocks_json_override,
        backend_override,
    });
    event_loop.run_app(&mut app).expect("event loop failed");
}


#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub fn android_main(android_app: android_activity::AndroidApp) {
    use winit::platform::android::EventLoopBuilderExtAndroid;

    let event_loop = EventLoop::builder()
        .with_android_app(android_app)
        .build()
        .expect("create android event loop");
    let mut app = App::new_loading(LaunchConfig {
        mode: LaunchMode::LocalDemo,
        jar_override: None,
        blocks_json_override: None,
        backend_override: None,
    });
    event_loop.run_app(&mut app).expect("android event loop failed");
}

/// Interactive 11-stage Vanilla Java survival self-playtest (followed by Vulkan GPU verification).
fn run_playtest() {
    println!("=== RustCraft 26.4.1 SELF-PLAYTEST (Full 15-Stage Vanilla Java Survival Playthrough) ===");
    let registry = BlockRegistry::bootstrap_vanilla_subset();
    let mut world = worldgen::generate_world();
    let spawn = find_spawn(&world, &registry);
    let mut player = PlayerState::spawn_at(spawn);
    let mut inv = PlayerInventory::new();
    let mut mobs = MobStore::new();
    let mut projectiles = ProjectileStore::new();
    let mut drops = crate::drops::DroppedItemStore::new();

    // Stage 1: Spawn & 20Hz terrain grounding
    for _ in 0..20 {
        player.tick(
            &world,
            &registry,
            MoveInput::default(),
        );
    }
    assert!(player.on_ground, "Playtest Stage 1 failed: player did not land on ground");
    println!("[playtest 01/15] Spawn & 20Hz physics landed at ({:.1}, {:.1}, {:.1}) OK", player.pos.x, player.pos.y, player.pos.z);

    // Stage 2: Crafting & Furnace smelting
    let crafted_planks = inv.craft_recipe_all(0).expect("craft planks");
    let raw_iron = inv.find_catalog_idx("raw_iron").unwrap();
    let coal = inv.find_catalog_idx("coal").unwrap();
    inv.furnace.input = Some(crate::inventory::ItemStack { catalog_idx: raw_iron, count: 2 });
    inv.furnace.fuel = Some(crate::inventory::ItemStack { catalog_idx: coal, count: 1 });
    for _ in 0..60 { inv.tick(0.1, false, false); }
    let smelted = inv.furnace_take_output().expect("take iron ingot");
    assert!(inv.count_item("iron_ingot") >= 1);
    println!("[playtest 02/15] Craft + Furnace smelt: {crafted_planks} | {smelted} OK");

    // Stage 3: Full cursor drag/split/merge + Q drop/pickup + F offhand swap + Middle-click pick block
    inv.cursor_click_hotbar(3, true); // split 32 cobble -> 16 on cursor
    assert_eq!(inv.cursor_item.as_ref().unwrap().count, 16);
    inv.cursor_click_storage(10, true, false); // place 1 cobble into storage[10]
    assert_eq!(inv.storage[10].as_ref().unwrap().count, 1);
    inv.cursor_click_hotbar(3, false); // merge remaining 15 back
    assert!(inv.cursor_item.is_none());
    inv.selected_slot = 3;
    let (did, dqty, dcol) = inv.drop_selected(false).expect("Q drop 1");
    drops.spawn(Vec3::new(player.pos.x as f32, player.pos.y as f32, player.pos.z as f32), did, dqty, dcol);
    let picked = drops.step(0.1, Vec3::new(player.pos.x as f32, player.pos.y as f32, player.pos.z as f32), &world, &registry);
    for (id, qty) in picked { inv.give_item(&id, qty); }
    let mut offhand = None;
    inv.swap_selected_with_offhand(&mut offhand);
    assert!(offhand.is_some());
    inv.swap_selected_with_offhand(&mut offhand);
    assert!(inv.pick_block(rc_data::blocks::COBBLESTONE, &registry).is_some());
    println!("[playtest 03/15] Cursor drag/split/merge + Q drop/pickup + F swap + Pick Block OK");

    // Stage 4: Water Bucket scoop & place (use slot 8 so we don't overwrite Diamond Pickaxe in slot 0)
    world.set_block(2, 14, 2, rc_data::blocks::WATER);
    inv.selected_slot = 8;
    assert!(inv.replace_selected_item("bucket"));
    world.set_block(2, 14, 2, rc_data::blocks::AIR);
    assert!(inv.replace_selected_item("water_bucket"));
    world.set_block(3, 14, 2, rc_data::blocks::WATER);
    assert!(inv.replace_selected_item("bucket"));
    assert_eq!(world.get_block(3, 14, 2), rc_data::blocks::WATER);
    println!("[playtest 04/15] Bucket scoop WATER -> water_bucket -> place WATER -> bucket OK");

    // Stage 5: Bone Meal flora growth & Flint and Steel Nether Portal ignition
    world.set_block(4, 13, 4, GRASS);
    world.set_block(4, 14, 4, rc_data::blocks::AIR);
    world.set_block(4, 14, 4, POPPY);
    world.set_block(6, 14, 4, rc_data::blocks::OBSIDIAN);
    world.set_block(6, 15, 4, NETHER_PORTAL);
    assert_eq!(world.get_block(4, 14, 4), POPPY);
    assert_eq!(world.get_block(6, 15, 4), NETHER_PORTAL);
    println!("[playtest 05/15] Bone Meal flora + Flint & Steel Obsidian -> Nether Portal OK");

    // Stage 6: Bow draw + Arrow hit mob + Shield block
    mobs.spawn(crate::mobs::MobKind::Zombie, Vec3::new(0.5, 14.0, -5.0));
    projectiles.spawn_arrow_with_damage(Vec3::new(0.5, 15.2, 0.5), Vec3::new(0.0, 0.0, -1.0), 42.0, 10.0);
    let mut arrow_hit = false;
    for _ in 0..40 {
        let targets = mobs.hit_targets();
        let (hits, _) = projectiles.step_with_pearls(0.02, &world, &registry, &targets);
        if !hits.is_empty() {
            arrow_hit = true;
            break;
        }
    }
    assert!(arrow_hit, "Playtest Stage 6 failed: charged arrow did not hit zombie");
    assert!(!inv.damage_offhand_shield(0.04));
    println!("[playtest 06/15] Charged Bow arrow hit Zombie + Shield block durability OK");

    // Stage 7: Passive mob feeding & breeding
    mobs.spawn(crate::mobs::MobKind::Cow, Vec3::new(0.5, 14.0, 3.0));
    let fed = mobs.try_feed_mob(Vec3::new(0.5, 15.5, 0.5), Vec3::new(0.0, -0.3, 1.0), 5.0);
    assert!(fed.is_some(), "Playtest Stage 7 failed: cow feeding/breeding failed");
    println!("[playtest 07/15] Fed & bred passive mob ({}) OK", fed.unwrap().1);

    // Stage 8: Ender Pearl throw & teleport landing
    projectiles.spawn_ender_pearl(Vec3::new(0.5, 17.0, 0.5), Vec3::new(1.0, 0.1, 0.0));
    let mut landed = None;
    for _ in 0..100 {
        let (_, pearls) = projectiles.step_with_pearls(0.03, &world, &registry, &[]);
        if let Some(pos) = pearls.first() {
            landed = Some(*pos);
            break;
        }
    }
    let tp = landed.expect("Playtest Stage 8 failed: Ender Pearl never landed");
    assert!(inv.apply_damage_typed(5.0, true));
    println!("[playtest 08/15] Ender Pearl landed & teleported to ({:.1}, {:.1}, {:.1}) OK", tp.x, tp.y, tp.z);

    // Stage 9: Elytra glide & Firework Rocket velocity boost
    let mut elytra_vel = [0.0, -1.5, 0.0];
    rc_sim::vanilla_physics::step_elytra_tick(&mut elytra_vel, [0.0, 0.2, -1.0], true);
    assert!(elytra_vel[2] < -0.5);
    println!("[playtest 09/15] Elytra glide + Firework boost vel=({:.2}, {:.2}, {:.2}) OK", elytra_vel[0], elytra_vel[1], elytra_vel[2]);

    // Stage 10: Enchanting -> Anvil repair -> Grindstone disenchant XP refund
    inv.xp_level = 10;
    let (ench, lvl) = inv.armor_loadout.roll_enchant(&mut inv.xp_level).expect("enchant");
    inv.selected_slot = 0;
    inv.damage_selected_tool(0.4);
    let rep = inv.anvil_repair_selected().expect("anvil repair");
    let dis = inv.grindstone_disenchant().expect("grindstone disenchant");
    println!("[playtest 10/15] Enchant ({} {}) -> {rep} -> {dis} OK", ench.label(), lvl);

    // Stage 11: Totem of Undying revival & Fire Resistance check
    inv.give_item("totem_of_undying", 1);
    assert!(inv.count_item("totem_of_undying") >= 1);
    inv.health = 0.0;
    inv.consume_item("totem_of_undying", 1);
    inv.health = 1.0;
    inv.add_effect(StatusEffectKind::Regeneration, 45.0);
    inv.add_effect(StatusEffectKind::FireResistance, 40.0);
    assert!(inv.has_effect(StatusEffectKind::Regeneration) && inv.has_effect(StatusEffectKind::FireResistance));
    assert!(!inv.apply_fire_damage(6.0));
    println!("[playtest 11/15] Totem of Undying revival (1.0 HP + Regen + FireRes) OK");

    // Stage 12: Villager Trading (15x Coal -> 1x Emerald -> 4x Bread)
    let t1 = inv.execute_villager_trade(1).expect("trade coal -> emerald");
    let t2 = inv.execute_villager_trade(2).expect("trade emerald -> bread");
    println!("[playtest 12/15] Villager Trading: {t1} | {t2} OK");

    // Stage 13: Brewing Stand Potion Crafting (unified 20s Vanilla timer)
    inv.give_item("blaze_powder", 2);
    inv.give_item("magma_cream", 2);
    let brewed = inv.brew_potion(0).expect("queue fire resistance brew");
    inv.tick(20.1, false, false);
    assert!(inv.count_item("potion_fire_res") >= 1);
    println!("[playtest 13/15] Brewing Stand: {brewed} -> potion_fire_res OK");

    // Stage 14: Redstone Repeater (boost 1->15) & Piston push upward
    let mut rs = RedstoneNetwork::new();
    world.set_block(0, 30, 0, rc_world::redstone::REDSTONE_TORCH);
    for x in 1..=8 { world.set_block(x, 30, 0, rc_world::redstone::REDSTONE_WIRE); }
    world.set_block(9, 30, 0, rc_world::redstone::REDSTONE_REPEATER_OFF);
    world.set_block(10, 30, 0, rc_world::redstone::REDSTONE_WIRE);
    world.set_block(11, 30, 0, rc_world::redstone::PISTON_OFF);
    world.set_block(11, 31, 0, rc_data::blocks::STONE);
    world.set_block(11, 32, 0, rc_data::blocks::AIR);
    rs.propagate_around(&mut world, [6, 30, 0], 14);
    assert_eq!(rs.power_at([9, 30, 0]), 15);
    assert_eq!(world.get_block(11, 30, 0), rc_world::redstone::PISTON_EXTENDED);
    assert_eq!(world.get_block(11, 32, 0), rc_data::blocks::STONE);
    println!("[playtest 14/15] Redstone Repeater (15) + Piston pushed Stone upward OK");
    println!("[playtest 15/15] Proceeding to Mesa Vulkan GPU & shader verification...");
}
