//! Headless E2E verification suite for `rc-app` (F44 / v124):
//! 1. Placeholder-mode initialization without local Minecraft `.jar` assets
//!    (`VanillaAtlas::placeholder_atlas()`, bootstrap `BlockRegistry`, world/section meshing,
//!    and `ShaderRegistry` built-in pack discovery).
//! 2. Offline WGSL syntax & semantic validation via `naga::front::wgsl::parse_str` and
//!    `naga::valid::Validator` across the concatenated `WORLD_WGSL`, `ENTITY_WGSL`, `UI_HUD_WGSL`,
//!    all post-processing passes (`postprocess`, `bloom`, `gtao`, `volumetric`, `temporal`), and
//!    all built-in `ShaderPack` option-preprocessed WGSL outputs.

use rc_data::shader_pack_meta::ShaderOptionValues;

use naga::valid::{Capabilities, ValidationFlags, Validator};
use rc_app::assets::{ATLAS_MIP_LEVELS, TILE_SIZE, VanillaAtlas};
use rc_app::shaders::{ENTITY_WGSL, ShaderRegistry, UI_HUD_WGSL, WORLD_WGSL};
use rc_mesh::mesh_section;
use rc_world::{BlockRegistry, SectionPos, World, blocks};

fn validate_wgsl_offline(label: &str, source: &str) {
    let module = naga::front::wgsl::parse_str(source).unwrap_or_else(|err| {
        panic!(
            "WGSL parse failed for {label}:\n{}",
            err.emit_to_string(source)
        )
    });

    let mut validator = Validator::new(ValidationFlags::all(), Capabilities::all());
    validator.validate(&module).unwrap_or_else(|err| {
        panic!(
            "WGSL validation failed for {label}:\n{}",
            err.emit_to_string(source)
        )
    });

    assert!(
        !module.entry_points.is_empty(),
        "WGSL module {label} must declare at least one entry point"
    );
}

#[test]
fn placeholder_mode_initializes_atlas_registry_and_meshes_cleanly() {
    // 1. Placeholder checkerboard atlas initializes with valid dimensions, PBR maps & mip chain
    let atlas = VanillaAtlas::placeholder_atlas();
    assert!(atlas.width >= TILE_SIZE && atlas.height >= TILE_SIZE);
    assert_eq!(atlas.total_tiles, 1);
    assert_eq!(
        atlas.rgba.len(),
        (atlas.width as usize) * (atlas.height as usize) * 4
    );
    assert_eq!(atlas.normal_rgba.len(), atlas.rgba.len());
    assert_eq!(atlas.specular_rgba.len(), atlas.rgba.len());
    assert_eq!(atlas.mip_levels.len(), (ATLAS_MIP_LEVELS as usize) - 1);

    // Verify visible magenta/dark checkerboard pattern in tile 0
    let p0 = &atlas.rgba[0..4];
    let p1 = &atlas.rgba[(4 * 4)..(4 * 4 + 4)];
    assert_eq!(
        p0,
        &[200, 72, 200, 255],
        "top-left placeholder tile pixel should be magenta"
    );
    assert_eq!(
        p1,
        &[44, 44, 52, 255],
        "adjacent 4x4 checker cell should be dark slate"
    );

    // 2. Bootstrap block registry + minimal world can mesh a chunk section without external assets
    let registry = BlockRegistry::bootstrap_vanilla_subset();
    assert!(!registry.is_empty());
    let mut world = World::new();
    for x in 0..4 {
        for z in 0..4 {
            world.set_block(x, 0, z, blocks::STONE);
        }
    }
    world.set_block(1, 1, 1, blocks::WATER);
    let mesh = mesh_section(&world, &registry, SectionPos::new(0, 0, 0));
    assert!(
        !mesh.vertices.is_empty(),
        "placeholder bootstrap world must emit solid geometry"
    );
    assert!(
        !mesh.water_vertices.is_empty(),
        "placeholder bootstrap world must emit water geometry"
    );

    // 3. ShaderRegistry initializes built-in packs cleanly even with a non-existent external dir
    let missing_dir = std::env::temp_dir().join("rustcraft_nonexistent_shaderpacks_e2e");
    let shader_reg = ShaderRegistry::discover(&[missing_dir.as_path()], "vanilla");
    assert!(
        shader_reg.packs().len() >= 3,
        "ShaderRegistry must expose built-in Vanilla, Standard PBR, and Warm Daylight packs"
    );
}

#[test]
fn offline_naga_validates_concatenated_and_auxiliary_wgsl_modules() {
    let shaders: [(&str, &str); 8] = [
        ("wgsl/world (common+sky+water+terrain)", WORLD_WGSL),
        ("wgsl/entity.wgsl", ENTITY_WGSL),
        ("wgsl/ui_hud.wgsl", UI_HUD_WGSL),
        ("postprocess.wgsl", include_str!("../src/postprocess.wgsl")),
        ("bloom.wgsl", include_str!("../src/bloom.wgsl")),
        ("gtao.wgsl", include_str!("../src/gtao.wgsl")),
        ("volumetric.wgsl", include_str!("../src/volumetric.wgsl")),
        ("temporal.wgsl", include_str!("../src/temporal.wgsl")),
    ];

    for (label, src) in shaders {
        validate_wgsl_offline(label, src);
    }
}

#[test]
fn offline_naga_validates_all_builtin_shader_pack_variants() {
    let missing_dir = std::env::temp_dir().join("rustcraft_nonexistent_shaderpacks_variants");
    let shader_reg = ShaderRegistry::discover(&[missing_dir.as_path()], "vanilla");
    let empty_opts = ShaderOptionValues::default();

    for pack in shader_reg.packs() {
        let world_src = pack.world_wgsl_with_options(&empty_opts);
        let post_src = pack.post_wgsl_with_options(&empty_opts);
        validate_wgsl_offline(&format!("pack:{}/world", pack.id()), &world_src);
        validate_wgsl_offline(&format!("pack:{}/post", pack.id()), &post_src);
    }
}
