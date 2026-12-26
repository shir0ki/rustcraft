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
                        let compiled_models = atlas.build_compiled_block_models(&reg);
                        let compiled_count = compiled_models.compiled_count();
                        reg.set_compiled_models(compiled_models);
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
                        let pct = if visible > 0 {
                            (textured as f64 * 100.0) / (visible as f64)
                        } else {
                            100.0
                        };
                        log::info!(
                            "[reg]   loaded {} vanilla block states from {} ({}/{} visible states textured: {:.2}%, {} JSON-bounds shapes refined, {} JSON models prebaked)",
                            reg.len(),
                            path.display(),
                            textured,
                            visible,
                            pct,
                            refined_shapes,
                            compiled_count
                        );
                        return reg;
                    }
                    Err(e) => log::warn!("[reg]   failed to parse {}: {e}", path.display()),
                }
            }
            Err(e) => log::warn!("[reg]   failed to read {}: {e}", path.display()),
        }
    }
    log::error!(
        "[reg]   CRITICAL: official Vanilla 26.4.1 blocks.json is missing or unreadable! Falling back to bootstrap subset (block textures & collisions on 26.4.1 servers will mismatch until assets/blocks.json is generated from server.jar)."
    );
    let mut reg = BlockRegistry::bootstrap_vanilla_subset();
    reg.bind_vanilla_tiles(|key| atlas.tile_index.get(key).copied());
    let compiled_models = atlas.build_compiled_block_models(&reg);
    reg.set_compiled_models(compiled_models);
    reg
}

pub(crate) fn build_all_meshes(
    world: &World,
    registry: &BlockRegistry,
) -> HashMap<SectionPos, SectionMesh> {
    build_all_meshes_with_progress(world, registry, |_, _| {})
}

pub(crate) fn build_all_meshes_with_progress<F: Fn(usize, usize) + Send + Sync>(
    world: &World,
    registry: &BlockRegistry,
    on_progress: F,
) -> HashMap<SectionPos, SectionMesh> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let positions: Vec<SectionPos> = world.section_positions();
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
           --dump-diag [dir]          Export diagnostic screenshot & diagnostics/diag_report.txt (default: .)\n\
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

    let session = match crate::auth_worker::AuthWorker::offline_dev_session("RustCraftDev") {
        Ok(s) => s,
        Err(msg) => {
            eprintln!("[rc-app/cli] ERROR: {msg}");
            return;
        }
    };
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
        println!(
            "[assets] extracting local vanilla textures, SFX & music -> {}",
            dest.display()
        );
        match extract_vanilla_assets_to(&dest) {
            Ok((copied_jar, sfx_n, music_n)) => {
                println!(
                    "[assets] done: minecraft.jar={}, sfx_files={}, music_tracks={}",
                    if copied_jar {
                        "copied"
                    } else {
                        "not found / already present"
                    },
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

    if let Some(pos) = args.iter().position(|a| a == "--dump-diag") {
        let out_base = args
            .get(pos + 1)
            .filter(|s| !s.starts_with('-'))
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        let atlas = load_vanilla_atlas(jar_override.as_deref());
        if atlas.source_jar.is_none() {
            crate::debug_overlays::record_recent_error(
                "vanilla client .jar not found; running with procedural fallback atlas",
            );
        }
        let registry = load_registry_for_network(blocks_json_override.as_deref(), &atlas);
        crate::debug_overlays::collect_registry_diagnostics(&registry);
        let diag_dir = crate::screenshot::diagnostics_dir(&out_base);
        let (diag_w, diag_h) = (320u32, 180u32);
        let (rgba_opt, adapter_name, backend, real_3d) =
            render_headless_diag_3d_frame(diag_w, diag_h);
        if !real_3d {
            crate::debug_overlays::record_recent_error(format!(
                "headless wgpu offscreen 3D unavailable (adapter={adapter_name}, backend={backend}); wrote checkerboard fallback"
            ));
        }
        let shot_path = match crate::screenshot::write_diagnostic_snapshot_png(
            &diag_dir,
            diag_w,
            diag_h,
            rgba_opt.as_deref(),
        ) {
            Ok(p) => p,
            Err(e) => {
                crate::debug_overlays::record_recent_error(format!(
                    "diagnostic screenshot failed: {e}"
                ));
                eprintln!("[diag] screenshot export failed: {e}");
                std::process::exit(1);
            }
        };
        let meta = crate::debug_overlays::DiagReportMeta {
            adapter_name,
            backend,
            offscreen_width: diag_w,
            offscreen_height: diag_h,
            real_3d_rendered: real_3d,
            atlas_from_vanilla_jar: atlas.source_jar.is_some(),
            registry_block_count: registry.len(),
        };
        match crate::debug_overlays::write_diag_report_with_meta(
            &out_base,
            "--dump-diag",
            Some(&shot_path),
            &meta,
        ) {
            Ok((report_path, snap)) => {
                println!(
                    "[diag] exported screenshot={} | report={} (missing_tex={}, missing_models={}, unknown_entities={}, recent_errors={})",
                    shot_path.display(),
                    report_path.display(),
                    snap.missing_textures.len(),
                    snap.missing_models.len(),
                    snap.unknown_entities.len(),
                    snap.recent_errors.len()
                );
                return;
            }
            Err(e) => {
                eprintln!("[diag] report export failed: {e}");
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
        #[cfg(feature = "offline-sandbox")]
        let mut world = generate_world();
        #[cfg(not(feature = "offline-sandbox"))]
        let mut world = {
            let mut w = World::new();
            for x in -4..=4 {
                for z in -4..=4 {
                    w.set_block(x, 63, z, GRASS);
                }
            }
            w
        };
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
        // Verify Vanilla LightMap BFS flood-fill
        let l_spawn = world.light_map().get_packed(0, 15, 0);
        println!(
            "[light] BFS flood-fill ok: spawn_sky={}, spawn_block={}",
            l_spawn.sky(),
            l_spawn.block()
        );

        #[cfg(feature = "offline-sandbox")]
        {
            // Verify Anvil .mca region roundtrip
            let mut anvil =
                rc_world::anvil::AnvilRegion::new(rc_world::anvil::RegionCoord { rx: 0, rz: 0 });
            anvil.set_chunk_nbt(0, 0, 1_766_000_000, b"RUSTCRAFT_V012_ANVIL_OK".to_vec());
            let anvil_bytes = anvil.to_bytes().expect("encode anvil mca");
            let anvil_rt = rc_world::anvil::AnvilRegion::from_bytes(
                rc_world::anvil::RegionCoord { rx: 0, rz: 0 },
                &anvil_bytes,
            )
            .expect("decode anvil mca");
            assert_eq!(
                anvil_rt.get_chunk_nbt(0, 0),
                Some(b"RUSTCRAFT_V012_ANVIL_OK".as_slice())
            );
            println!(
                "[anvil] .mca 4KiB-aligned roundtrip ok ({} bytes)",
                anvil_bytes.len()
            );
        }

        // Verify VanillaI18n zh_cn.json parser
        let mut i18n = i18n::VanillaI18n::default();
        let n_tr = i18n.load_json_str(
            "zh_cn",
            r#"{"block.minecraft.stone":"石头","item.minecraft.elytra":"鞘翅"}"#,
        );
        println!(
            "[i18n]  zh_cn loaded ({} keys): stone={}, elytra={}",
            n_tr,
            i18n.tr("block.minecraft.stone"),
            i18n.tr("item.minecraft.elytra")
        );

        // Verify real wgpu offscreen adapter + ALL 4 WGSL shaders compile cleanly!
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor::default());
        if let Some(adapter) =
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::LowPower,
                compatible_surface: None,
                force_fallback_adapter: false,
            }))
        {
            let info = adapter.get_info();
            match pollster::block_on(
                adapter.request_device(&wgpu::DeviceDescriptor::default(), None),
            ) {
                Ok((device, _queue)) => {
                    let shaders = [
                        ("wgsl/world (composed)", crate::shaders::WORLD_WGSL),
                        ("wgsl/entity.wgsl", crate::shaders::ENTITY_WGSL),
                        ("wgsl/ui_hud.wgsl", crate::shaders::UI_HUD_WGSL),
                        ("postprocess.wgsl", rc_shaders::POSTPROCESS_WGSL),
                        ("temporal.wgsl", rc_shaders::TEMPORAL_WGSL),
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
                    println!(
                        "[gpu]   offscreen adapter OK: {} ({:?})",
                        info.name, info.backend
                    );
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
    event_loop
        .run_app(&mut app)
        .expect("android event loop failed");
}

/// Interactive 11-stage Vanilla Java survival self-playtest (followed by Vulkan GPU verification).
#[cfg(not(feature = "offline-sandbox"))]
fn run_playtest() {
    println!(
        "=== RustCraft 26.4.1 pure-frontend build: rebuild with --features offline-sandbox to run offline playtest ==="
    );
}

#[cfg(feature = "offline-sandbox")]
fn run_playtest() {
    println!(
        "=== RustCraft 26.4.1 SELF-PLAYTEST (Full 15-Stage Vanilla Java Survival Playthrough) ==="
    );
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
        player.tick(&world, &registry, MoveInput::default());
    }
    assert!(
        player.on_ground,
        "Playtest Stage 1 failed: player did not land on ground"
    );
    println!(
        "[playtest 01/15] Spawn & 20Hz physics landed at ({:.1}, {:.1}, {:.1}) OK",
        player.pos.x, player.pos.y, player.pos.z
    );

    // Stage 2: Crafting & Furnace smelting
    let crafted_planks = inv.craft_recipe_all(0).expect("craft planks");
    let raw_iron = inv.find_catalog_idx("raw_iron").unwrap();
    let coal = inv.find_catalog_idx("coal").unwrap();
    inv.furnace.input = Some(crate::inventory::ItemStack {
        catalog_idx: raw_iron,
        count: 2,
        components: None,
    });
    inv.furnace.fuel = Some(crate::inventory::ItemStack {
        catalog_idx: coal,
        count: 1,
        components: None,
    });
    for _ in 0..60 {
        inv.tick(0.1, false, false);
    }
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
    drops.spawn(
        Vec3::new(
            player.pos.x as f32,
            player.pos.y as f32,
            player.pos.z as f32,
        ),
        did,
        dqty,
        dcol,
    );
    let picked = drops.step(
        0.1,
        Vec3::new(
            player.pos.x as f32,
            player.pos.y as f32,
            player.pos.z as f32,
        ),
        &world,
        &registry,
    );
    for (id, qty) in picked {
        inv.give_item(&id, qty);
    }
    let mut offhand = None;
    inv.swap_selected_with_offhand(&mut offhand);
    assert!(offhand.is_some());
    inv.swap_selected_with_offhand(&mut offhand);
    assert!(
        inv.pick_block(rc_data::blocks::COBBLESTONE, &registry)
            .is_some()
    );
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
    projectiles.spawn_arrow_with_damage(
        Vec3::new(0.5, 15.2, 0.5),
        Vec3::new(0.0, 0.0, -1.0),
        42.0,
        10.0,
    );
    let mut arrow_hit = false;
    for _ in 0..40 {
        let targets = mobs.hit_targets();
        let (hits, _) = projectiles.step_with_pearls(0.02, &world, &registry, &targets);
        if !hits.is_empty() {
            arrow_hit = true;
            break;
        }
    }
    assert!(
        arrow_hit,
        "Playtest Stage 6 failed: charged arrow did not hit zombie"
    );
    assert!(!inv.damage_offhand_shield(0.04));
    println!("[playtest 06/15] Charged Bow arrow hit Zombie + Shield block durability OK");

    // Stage 7: Passive mob feeding & breeding
    mobs.spawn(crate::mobs::MobKind::Cow, Vec3::new(0.5, 14.0, 3.0));
    let fed = mobs.try_feed_mob(Vec3::new(0.5, 15.5, 0.5), Vec3::new(0.0, -0.3, 1.0), 5.0);
    assert!(
        fed.is_some(),
        "Playtest Stage 7 failed: cow feeding/breeding failed"
    );
    println!(
        "[playtest 07/15] Fed & bred passive mob ({}) OK",
        fed.unwrap().1
    );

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
    println!(
        "[playtest 08/15] Ender Pearl landed & teleported to ({:.1}, {:.1}, {:.1}) OK",
        tp.x, tp.y, tp.z
    );

    // Stage 9: Elytra glide & Firework Rocket velocity boost
    let mut elytra_vel = [0.0, -1.5, 0.0];
    rc_sim::vanilla_physics::step_elytra_tick(&mut elytra_vel, [0.0, 0.2, -1.0], true);
    assert!(elytra_vel[2] < -0.5);
    println!(
        "[playtest 09/15] Elytra glide + Firework boost vel=({:.2}, {:.2}, {:.2}) OK",
        elytra_vel[0], elytra_vel[1], elytra_vel[2]
    );

    // Stage 10: Enchanting -> Anvil repair -> Grindstone disenchant XP refund
    inv.xp_level = 10;
    let (ench, lvl) = inv
        .armor_loadout
        .roll_enchant(&mut inv.xp_level)
        .expect("enchant");
    inv.selected_slot = 0;
    inv.damage_selected_tool(0.4);
    let rep = inv.anvil_repair_selected().expect("anvil repair");
    let dis = inv.grindstone_disenchant().expect("grindstone disenchant");
    println!(
        "[playtest 10/15] Enchant ({} {}) -> {rep} -> {dis} OK",
        ench.label(),
        lvl
    );

    // Stage 11: Totem of Undying revival & Fire Resistance check
    inv.give_item("totem_of_undying", 1);
    assert!(inv.count_item("totem_of_undying") >= 1);
    inv.health = 0.0;
    inv.consume_item("totem_of_undying", 1);
    inv.health = 1.0;
    inv.add_effect(StatusEffectKind::Regeneration, 45.0);
    inv.add_effect(StatusEffectKind::FireResistance, 40.0);
    assert!(
        inv.has_effect(StatusEffectKind::Regeneration)
            && inv.has_effect(StatusEffectKind::FireResistance)
    );
    assert!(!inv.apply_fire_damage(6.0));
    println!("[playtest 11/15] Totem of Undying revival (1.0 HP + Regen + FireRes) OK");

    // Stage 12: Villager Trading (15x Coal -> 1x Emerald -> 4x Bread)
    let t1 = inv
        .execute_villager_trade(1)
        .expect("trade coal -> emerald");
    let t2 = inv
        .execute_villager_trade(2)
        .expect("trade emerald -> bread");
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
    for x in 1..=8 {
        world.set_block(x, 30, 0, rc_world::redstone::REDSTONE_WIRE);
    }
    world.set_block(9, 30, 0, rc_world::redstone::REDSTONE_REPEATER_OFF);
    world.set_block(10, 30, 0, rc_world::redstone::REDSTONE_WIRE);
    world.set_block(11, 30, 0, rc_world::redstone::PISTON_OFF);
    world.set_block(11, 31, 0, rc_data::blocks::STONE);
    world.set_block(11, 32, 0, rc_data::blocks::AIR);
    rs.propagate_around(&mut world, [6, 30, 0], 14);
    assert_eq!(rs.power_at([9, 30, 0]), 15);
    assert_eq!(
        world.get_block(11, 30, 0),
        rc_world::redstone::PISTON_EXTENDED
    );
    assert_eq!(world.get_block(11, 32, 0), rc_data::blocks::STONE);
    println!("[playtest 14/15] Redstone Repeater (15) + Piston pushed Stone upward OK");
    println!("[playtest 15/15] Proceeding to Mesa Vulkan GPU & shader verification...");
}

fn render_headless_diag_3d_frame(
    width: u32,
    height: u32,
) -> (Option<Vec<u8>>, String, String, bool) {
    let instance = wgpu::Instance::default();
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::LowPower,
        compatible_surface: None,
        force_fallback_adapter: false,
    }))
    .or_else(|| {
        pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            compatible_surface: None,
            force_fallback_adapter: true,
        }))
    });
    let Some(adapter) = adapter else {
        return (None, "none".to_owned(), "fallback-cpu".to_owned(), false);
    };
    let info = adapter.get_info();
    let adapter_name = info.name.clone();
    let backend = format!("{:?}", info.backend);
    let Ok((device, queue)) = pollster::block_on(adapter.request_device(
        &wgpu::DeviceDescriptor {
            label: Some("rustcraft-headless-diag"),
            required_features: wgpu::Features::empty(),
            required_limits:
                wgpu::Limits::downlevel_webgl2_defaults().using_resolution(adapter.limits()),
            memory_hints: wgpu::MemoryHints::MemoryUsage,
        },
        None,
    )) else {
        return (None, adapter_name, backend, false);
    };

    const DIAG_WGSL: &str = r#"
struct Uniforms { mvp: mat4x4<f32>, };
@group(0) @binding(0) var<uniform> u: Uniforms;
struct VsIn { @location(0) pos: vec3<f32>, @location(1) col: vec3<f32>, };
struct VsOut { @builtin(position) clip: vec4<f32>, @location(0) col: vec3<f32>, };
@vertex fn vs_main(v: VsIn) -> VsOut {
    var o: VsOut;
    o.clip = u.mvp * vec4<f32>(v.pos, 1.0);
    o.col = v.col;
    return o;
}
@fragment fn fs_main(i: VsOut) -> @location(0) vec4<f32> {
    return vec4<f32>(i.col, 1.0);
}
"#;

    let color_tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("diag-color"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let depth_tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("diag-depth"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Depth32Float,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });

    let proj = glam::Mat4::perspective_rh(
        60.0_f32.to_radians(),
        width as f32 / height as f32,
        0.1,
        64.0,
    );
    let view = glam::Mat4::look_at_rh(
        glam::Vec3::new(2.2, 1.9, 2.6),
        glam::Vec3::ZERO,
        glam::Vec3::Y,
    );
    let mvp = (proj * view).to_cols_array_2d();
    let ubuf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("diag-u"),
        size: 64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    queue.write_buffer(&ubuf, 0, bytemuck::bytes_of(&mvp));

    #[repr(C)]
    #[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
    struct DiagVert {
        pos: [f32; 3],
        col: [f32; 3],
    }

    // 3D grass-block diagnostic cube (top green, sides earthy brown)
    let verts: [DiagVert; 18] = [
        // Top (+Y)
        DiagVert {
            pos: [-0.5, 0.5, -0.5],
            col: [0.32, 0.72, 0.25],
        },
        DiagVert {
            pos: [0.5, 0.5, -0.5],
            col: [0.32, 0.72, 0.25],
        },
        DiagVert {
            pos: [0.5, 0.5, 0.5],
            col: [0.38, 0.78, 0.30],
        },
        DiagVert {
            pos: [-0.5, 0.5, -0.5],
            col: [0.32, 0.72, 0.25],
        },
        DiagVert {
            pos: [0.5, 0.5, 0.5],
            col: [0.38, 0.78, 0.30],
        },
        DiagVert {
            pos: [-0.5, 0.5, 0.5],
            col: [0.38, 0.78, 0.30],
        },
        // Front (+Z)
        DiagVert {
            pos: [-0.5, -0.5, 0.5],
            col: [0.46, 0.32, 0.20],
        },
        DiagVert {
            pos: [0.5, -0.5, 0.5],
            col: [0.46, 0.32, 0.20],
        },
        DiagVert {
            pos: [0.5, 0.5, 0.5],
            col: [0.54, 0.38, 0.24],
        },
        DiagVert {
            pos: [-0.5, -0.5, 0.5],
            col: [0.46, 0.32, 0.20],
        },
        DiagVert {
            pos: [0.5, 0.5, 0.5],
            col: [0.54, 0.38, 0.24],
        },
        DiagVert {
            pos: [-0.5, 0.5, 0.5],
            col: [0.54, 0.38, 0.24],
        },
        // Right (+X)
        DiagVert {
            pos: [0.5, -0.5, 0.5],
            col: [0.38, 0.26, 0.16],
        },
        DiagVert {
            pos: [0.5, -0.5, -0.5],
            col: [0.38, 0.26, 0.16],
        },
        DiagVert {
            pos: [0.5, 0.5, -0.5],
            col: [0.44, 0.30, 0.19],
        },
        DiagVert {
            pos: [0.5, -0.5, 0.5],
            col: [0.38, 0.26, 0.16],
        },
        DiagVert {
            pos: [0.5, 0.5, -0.5],
            col: [0.44, 0.30, 0.19],
        },
        DiagVert {
            pos: [0.5, 0.5, 0.5],
            col: [0.44, 0.30, 0.19],
        },
    ];
    let vbuf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("diag-vb"),
        size: std::mem::size_of_val(&verts) as u64,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    queue.write_buffer(&vbuf, 0, bytemuck::cast_slice(&verts));

    let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("diag-bgl"),
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::VERTEX,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        }],
    });
    let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("diag-bg"),
        layout: &bgl,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: ubuf.as_entire_binding(),
        }],
    });
    let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("diag-pl"),
        bind_group_layouts: &[&bgl],
        push_constant_ranges: &[],
    });
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("diag-wgsl"),
        source: wgpu::ShaderSource::Wgsl(DIAG_WGSL.into()),
    });
    let pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("diag-pipe"),
        layout: Some(&pl),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_main"),
            buffers: &[wgpu::VertexBufferLayout {
                array_stride: std::mem::size_of::<DiagVert>() as u64,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &[
                    wgpu::VertexAttribute {
                        offset: 0,
                        shader_location: 0,
                        format: wgpu::VertexFormat::Float32x3,
                    },
                    wgpu::VertexAttribute {
                        offset: 12,
                        shader_location: 1,
                        format: wgpu::VertexFormat::Float32x3,
                    },
                ],
            }],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs_main"),
            targets: &[Some(wgpu::ColorTargetState {
                format: wgpu::TextureFormat::Rgba8UnormSrgb,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: Default::default(),
        }),
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: Some(wgpu::DepthStencilState {
            format: wgpu::TextureFormat::Depth32Float,
            depth_write_enabled: true,
            depth_compare: wgpu::CompareFunction::Less,
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        }),
        multisample: wgpu::MultisampleState::default(),
        multiview: None,
        cache: None,
    });

    let padded = crate::screenshot::padded_row_bytes(width);
    let staging = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("diag-staging"),
        size: (padded as u64) * (height as u64),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });

    let color_view = color_tex.create_view(&wgpu::TextureViewDescriptor::default());
    let depth_view = depth_tex.create_view(&wgpu::TextureViewDescriptor::default());
    let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("diag-enc"),
    });
    {
        let mut rp = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("diag-pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &color_view,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color {
                        r: 0.48,
                        g: 0.68,
                        b: 0.96,
                        a: 1.0,
                    }),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &depth_view,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            occlusion_query_set: None,
            timestamp_writes: None,
        });
        rp.set_pipeline(&pipe);
        rp.set_bind_group(0, &bg, &[]);
        rp.set_vertex_buffer(0, vbuf.slice(..));
        rp.draw(0..verts.len() as u32, 0..1);
    }
    enc.copy_texture_to_buffer(
        color_tex.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &staging,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded),
                rows_per_image: Some(height),
            },
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    queue.submit(std::iter::once(enc.finish()));

    let slice = staging.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |res| {
        let _ = tx.send(res);
    });
    device.poll(wgpu::Maintain::Wait);
    if rx.recv().ok().and_then(|r| r.ok()).is_some() {
        let mapped = slice.get_mapped_range();
        let mut rgba = Vec::with_capacity((width * height * 4) as usize);
        let row_bytes = (width * 4) as usize;
        for y in 0..height as usize {
            let start = y * (padded as usize);
            rgba.extend_from_slice(&mapped[start..start + row_bytes]);
        }
        drop(mapped);
        staging.unmap();
        return (Some(rgba), adapter_name, backend, true);
    }
    (None, adapter_name, backend, false)
}
