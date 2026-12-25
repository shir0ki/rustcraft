//! Uniform & texture semantic bridge mapping external shader pack inputs
//! (matrices, time, weather, fog, depth, shadow maps) onto RustCraft's wgpu layout.
//!
//! Every mapping explicitly declares its `BridgeSupportStatus` so unsupported or
//! degraded inputs are never silently ignored or faked.

use crate::spec::BindingVisibility;

/// Support level for mapping an external shader uniform or texture into RustCraft.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum BridgeSupportStatus {
    /// Available directly in RustCraft's native WGSL pipeline layout.
    Native,
    /// Available via explicit semantic rename or unit/space conversion.
    Mapped,
    /// Partially supported; fallback or approximation required with warning.
    Degraded,
    /// Not provided by the current RustCraft pipeline; must disable or reject.
    Unsupported,
}

/// Semantic category for a bridged uniform or texture input.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum BridgeCategory {
    Matrix,
    Time,
    Weather,
    Fog,
    Depth,
    Shadow,
}

/// Static mapping entry for a scalar/vector/matrix uniform.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct UniformBridgeEntry {
    pub external_name: &'static str,
    pub category: BridgeCategory,
    pub wgsl_target: &'static str,
    pub wgsl_type: &'static str,
    pub group: u32,
    pub binding: u32,
    pub status: BridgeSupportStatus,
    pub note: &'static str,
}

/// Static mapping entry for a depth/shadow/scene texture sampler input.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct TextureBridgeEntry {
    pub external_name: &'static str,
    pub category: BridgeCategory,
    pub wgsl_target: &'static str,
    pub group: u32,
    pub binding: u32,
    pub visibility: BindingVisibility,
    pub status: BridgeSupportStatus,
    pub note: &'static str,
}

/// Canonical uniform mapping table covering matrices, time, weather, and fog.
pub const UNIFORM_BRIDGE_TABLE: &[UniformBridgeEntry] = &[
    // --- Matrices ---
    UniformBridgeEntry {
        external_name: "gbufferModelView",
        category: BridgeCategory::Matrix,
        wgsl_target: "globals.view",
        wgsl_type: "mat4x4<f32>",
        group: 0,
        binding: 0,
        status: BridgeSupportStatus::Native,
        note: "Direct camera view matrix",
    },
    UniformBridgeEntry {
        external_name: "gbufferModelViewInverse",
        category: BridgeCategory::Matrix,
        wgsl_target: "globals.view_inv",
        wgsl_type: "mat4x4<f32>",
        group: 0,
        binding: 0,
        status: BridgeSupportStatus::Mapped,
        note: "Derived via inverse(globals.view) when not pre-packed",
    },
    UniformBridgeEntry {
        external_name: "gbufferProjection",
        category: BridgeCategory::Matrix,
        wgsl_target: "globals.proj",
        wgsl_type: "mat4x4<f32>",
        group: 0,
        binding: 0,
        status: BridgeSupportStatus::Native,
        note: "Direct camera projection matrix (wgpu 0..1 NDC depth)",
    },
    UniformBridgeEntry {
        external_name: "gbufferProjectionInverse",
        category: BridgeCategory::Matrix,
        wgsl_target: "globals.proj_inv",
        wgsl_type: "mat4x4<f32>",
        group: 0,
        binding: 0,
        status: BridgeSupportStatus::Mapped,
        note: "Requires NDC depth remapping (OpenGL -1..1 -> wgpu 0..1)",
    },
    UniformBridgeEntry {
        external_name: "shadowModelView",
        category: BridgeCategory::Matrix,
        wgsl_target: "globals.shadow_view",
        wgsl_type: "mat4x4<f32>",
        group: 0,
        binding: 0,
        status: BridgeSupportStatus::Mapped,
        note: "Mapped from near cascade directional light view matrix",
    },
    UniformBridgeEntry {
        external_name: "shadowProjection",
        category: BridgeCategory::Matrix,
        wgsl_target: "globals.shadow_proj",
        wgsl_type: "mat4x4<f32>",
        group: 0,
        binding: 0,
        status: BridgeSupportStatus::Mapped,
        note: "Mapped from near cascade orthographic light projection",
    },
    // --- Time ---
    UniformBridgeEntry {
        external_name: "worldTime",
        category: BridgeCategory::Time,
        wgsl_target: "globals.time_of_day",
        wgsl_type: "i32",
        group: 0,
        binding: 0,
        status: BridgeSupportStatus::Mapped,
        note: "Wrapped to 0..24000 ticks per Minecraft day",
    },
    UniformBridgeEntry {
        external_name: "frameTimeCounter",
        category: BridgeCategory::Time,
        wgsl_target: "globals.time_sec",
        wgsl_type: "f32",
        group: 0,
        binding: 0,
        status: BridgeSupportStatus::Native,
        note: "Monotonic elapsed seconds",
    },
    UniformBridgeEntry {
        external_name: "sunAngle",
        category: BridgeCategory::Time,
        wgsl_target: "globals.sun_dir",
        wgsl_type: "f32",
        group: 0,
        binding: 0,
        status: BridgeSupportStatus::Mapped,
        note: "Derived from normalized sun direction vector",
    },
    UniformBridgeEntry {
        external_name: "worldDay",
        category: BridgeCategory::Time,
        wgsl_target: "globals.world_day",
        wgsl_type: "i32",
        group: 0,
        binding: 0,
        status: BridgeSupportStatus::Degraded,
        note: "Optional counter; defaults to 0 when server omits day count",
    },
    // --- Weather ---
    UniformBridgeEntry {
        external_name: "rainStrength",
        category: BridgeCategory::Weather,
        wgsl_target: "globals.weather_params.x",
        wgsl_type: "f32",
        group: 0,
        binding: 0,
        status: BridgeSupportStatus::Native,
        note: "Normalized 0..1 rain intensity",
    },
    UniformBridgeEntry {
        external_name: "thunderStrength",
        category: BridgeCategory::Weather,
        wgsl_target: "globals.weather_params.y",
        wgsl_type: "f32",
        group: 0,
        binding: 0,
        status: BridgeSupportStatus::Mapped,
        note: "Normalized 0..1 thunder intensity",
    },
    UniformBridgeEntry {
        external_name: "wetness",
        category: BridgeCategory::Weather,
        wgsl_target: "globals.weather_params.z",
        wgsl_type: "f32",
        group: 0,
        binding: 0,
        status: BridgeSupportStatus::Degraded,
        note: "Approximated from rainStrength without full temporal hysteresis",
    },
    // --- Fog ---
    UniformBridgeEntry {
        external_name: "fogColor",
        category: BridgeCategory::Fog,
        wgsl_target: "globals.fog_color.rgb",
        wgsl_type: "vec3<f32>",
        group: 0,
        binding: 0,
        status: BridgeSupportStatus::Native,
        note: "Linear RGB sky/biome fog color",
    },
    UniformBridgeEntry {
        external_name: "fogStart",
        category: BridgeCategory::Fog,
        wgsl_target: "globals.fog_params.x",
        wgsl_type: "f32",
        group: 0,
        binding: 0,
        status: BridgeSupportStatus::Native,
        note: "Fog start distance in blocks",
    },
    UniformBridgeEntry {
        external_name: "fogEnd",
        category: BridgeCategory::Fog,
        wgsl_target: "globals.fog_params.y",
        wgsl_type: "f32",
        group: 0,
        binding: 0,
        status: BridgeSupportStatus::Native,
        note: "Fog end distance in blocks",
    },
    UniformBridgeEntry {
        external_name: "fogMode",
        category: BridgeCategory::Fog,
        wgsl_target: "globals.fog_params.z",
        wgsl_type: "i32",
        group: 0,
        binding: 0,
        status: BridgeSupportStatus::Degraded,
        note: "Only linear fog curve is active in baseline renderer",
    },
    UniformBridgeEntry {
        external_name: "fogDensity",
        category: BridgeCategory::Fog,
        wgsl_target: "globals.fog_params.w",
        wgsl_type: "f32",
        group: 0,
        binding: 0,
        status: BridgeSupportStatus::Degraded,
        note: "Mapped to fog_params.w (approximated from linear fog end distance when exponential fog is absent)",
    },
];

/// Canonical texture sampler mapping table covering depth and shadow maps.
pub const TEXTURE_BRIDGE_TABLE: &[TextureBridgeEntry] = &[
    // --- Depth maps (runtime main_bgl @group(0) @binding(19) scene_opaque_depth) ---
    TextureBridgeEntry {
        external_name: "depthtex0",
        category: BridgeCategory::Depth,
        wgsl_target: "scene_opaque_depth",
        group: 0,
        binding: 19,
        visibility: BindingVisibility::Fragment,
        status: BridgeSupportStatus::Native,
        note: "Primary scene depth buffer (@group(0) @binding(19) scene_opaque_depth)",
    },
    TextureBridgeEntry {
        external_name: "depthtex1",
        category: BridgeCategory::Depth,
        wgsl_target: "scene_opaque_depth",
        group: 0,
        binding: 19,
        visibility: BindingVisibility::Fragment,
        status: BridgeSupportStatus::Degraded,
        note: "Falls back to primary scene_opaque_depth buffer when opaque-only pre-copy is absent",
    },
    TextureBridgeEntry {
        external_name: "depthtex2",
        category: BridgeCategory::Depth,
        wgsl_target: "scene_opaque_depth",
        group: 0,
        binding: 19,
        visibility: BindingVisibility::Fragment,
        status: BridgeSupportStatus::Degraded,
        note: "Falls back to primary scene_opaque_depth buffer when hand-excluded pre-copy is absent",
    },
    // --- Shadow maps (runtime main_bgl @group(0) @binding(1) shadow_map array & @binding(17) shadow_color_map) ---
    TextureBridgeEntry {
        external_name: "shadowtex0",
        category: BridgeCategory::Shadow,
        wgsl_target: "shadow_map",
        group: 0,
        binding: 1,
        visibility: BindingVisibility::Fragment,
        status: BridgeSupportStatus::Native,
        note: "Near cascade directional shadow depth map (shadow_map array layer 0)",
    },
    TextureBridgeEntry {
        external_name: "shadowtex1",
        category: BridgeCategory::Shadow,
        wgsl_target: "shadow_map",
        group: 0,
        binding: 1,
        visibility: BindingVisibility::Fragment,
        status: BridgeSupportStatus::Mapped,
        note: "Mapped to far cascade directional shadow depth map (shadow_map array layer 1)",
    },
    TextureBridgeEntry {
        external_name: "shadowcolor0",
        category: BridgeCategory::Shadow,
        wgsl_target: "shadow_color_map",
        group: 0,
        binding: 17,
        visibility: BindingVisibility::Fragment,
        status: BridgeSupportStatus::Degraded,
        note: "Populated only when colored translucent shadow pass is enabled",
    },
    TextureBridgeEntry {
        external_name: "shadowcolor1",
        category: BridgeCategory::Shadow,
        wgsl_target: "shadow_color_map",
        group: 0,
        binding: 17,
        visibility: BindingVisibility::Fragment,
        status: BridgeSupportStatus::Degraded,
        note: "Falls back to primary shadow_color_map attachment when secondary shadow color target is absent",
    },
];

/// Summary counts of bridged symbols grouped by support level.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct BridgeAuditSummary {
    pub native: usize,
    pub mapped: usize,
    pub degraded: usize,
    pub unsupported: usize,
}

impl BridgeAuditSummary {
    pub fn record(&mut self, status: BridgeSupportStatus) {
        match status {
            BridgeSupportStatus::Native => self.native += 1,
            BridgeSupportStatus::Mapped => self.mapped += 1,
            BridgeSupportStatus::Degraded => self.degraded += 1,
            BridgeSupportStatus::Unsupported => self.unsupported += 1,
        }
    }
}

/// Look up a uniform mapping by external shader identifier.
pub fn lookup_uniform(external_name: &str) -> Option<&'static UniformBridgeEntry> {
    UNIFORM_BRIDGE_TABLE
        .iter()
        .find(|entry| entry.external_name == external_name)
}

/// Look up a texture sampler mapping by external shader identifier.
pub fn lookup_texture(external_name: &str) -> Option<&'static TextureBridgeEntry> {
    TEXTURE_BRIDGE_TABLE
        .iter()
        .find(|entry| entry.external_name == external_name)
}

/// Audit a list of referenced external uniform/texture names against the bridge tables.
/// Returns the status summary and any unrecognized or degraded/unsupported identifiers.
/// Runtime assertion verifying that all bridged uniform & texture slots match the
/// renderer's actual bind group layout `(group, binding)` slots.
pub fn validate_bridge_binding_layout(declared_slots: &[(u32, u32)]) -> Result<(), Vec<String>> {
    let mut mismatches = Vec::new();
    for u in UNIFORM_BRIDGE_TABLE {
        if matches!(
            u.status,
            BridgeSupportStatus::Native | BridgeSupportStatus::Mapped
        ) && !declared_slots.contains(&(u.group, u.binding))
        {
            mismatches.push(format!(
                "uniform '{}' expects @group({}) @binding({}) which is absent from pipeline layout",
                u.external_name, u.group, u.binding
            ));
        }
    }
    for t in TEXTURE_BRIDGE_TABLE {
        if matches!(
            t.status,
            BridgeSupportStatus::Native | BridgeSupportStatus::Mapped
        ) && !declared_slots.contains(&(t.group, t.binding))
        {
            mismatches.push(format!(
                "texture '{}' expects @group({}) @binding({}) which is absent from pipeline layout",
                t.external_name, t.group, t.binding
            ));
        }
    }
    if mismatches.is_empty() {
        Ok(())
    } else {
        Err(mismatches)
    }
}

/// Canonical `(group, binding)` slots provided by RustCraft's standard `main_layout` and `post_layout`.
pub const RUSTCRAFT_STANDARD_BINDING_SLOTS: &[(u32, u32)] = &[
    (0, 0),  // globals uniform
    (0, 1),  // shadow_map (texture_depth_2d_array: near=0, far=1)
    (0, 2),  // shadow_sampler
    (0, 3),  // atlas_tex
    (0, 15), // atlas_normal_tex
    (0, 16), // atlas_specular_tex
    (0, 17), // shadow_color_map
    (0, 18), // scene_opaque_color
    (0, 19), // scene_opaque_depth
];

pub fn audit_bridge_references(names: &[&str]) -> (BridgeAuditSummary, Vec<String>) {
    let mut summary = BridgeAuditSummary::default();
    let mut notices = Vec::new();

    for name in names {
        if let Some(u) = lookup_uniform(name) {
            summary.record(u.status);
            if matches!(
                u.status,
                BridgeSupportStatus::Degraded | BridgeSupportStatus::Unsupported
            ) {
                notices.push(format!(
                    "uniform '{}' is {:?}: {}",
                    u.external_name, u.status, u.note
                ));
            }
        } else if let Some(t) = lookup_texture(name) {
            summary.record(t.status);
            if matches!(
                t.status,
                BridgeSupportStatus::Degraded | BridgeSupportStatus::Unsupported
            ) {
                notices.push(format!(
                    "texture '{}' is {:?}: {}",
                    t.external_name, t.status, t.note
                ));
            }
        } else {
            summary.record(BridgeSupportStatus::Unsupported);
            notices.push(format!(
                "symbol '{name}' is not present in RustCraft bridge table"
            ));
        }
    }

    if let Err(mismatches) = validate_bridge_binding_layout(RUSTCRAFT_STANDARD_BINDING_SLOTS) {
        notices.extend(mismatches);
    }
    (summary, notices)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn bridge_tables_have_unique_external_names() {
        let mut uniforms = BTreeSet::new();
        for entry in UNIFORM_BRIDGE_TABLE {
            assert!(
                uniforms.insert(entry.external_name),
                "duplicate uniform entry: {}",
                entry.external_name
            );
        }
        let mut textures = BTreeSet::new();
        for entry in TEXTURE_BRIDGE_TABLE {
            assert!(
                textures.insert(entry.external_name),
                "duplicate texture entry: {}",
                entry.external_name
            );
        }
    }

    #[test]
    fn audits_mixed_support_levels_accurately() {
        let (summary, notices) = audit_bridge_references(&[
            "gbufferModelView",
            "worldTime",
            "wetness",
            "depthtex2",
            "shadowtex0",
            "unknownCustomUniform",
        ]);
        assert_eq!(summary.native, 2);
        assert_eq!(summary.mapped, 1);
        assert_eq!(summary.degraded, 2);
        assert_eq!(summary.unsupported, 1);
        assert_eq!(notices.len(), 3);
    }

    #[test]
    fn bridge_binding_layout_assertion_detects_missing_slots() {
        assert!(validate_bridge_binding_layout(RUSTCRAFT_STANDARD_BINDING_SLOTS).is_ok());
        let err = validate_bridge_binding_layout(&[(0, 0)]).unwrap_err();
        assert!(err.iter().any(|m| m.contains("depthtex0")));
        assert!(err.iter().any(|m| m.contains("shadowtex0")));
        // Every bridged uniform and texture must target @group(0) to match runtime main_bgl/post_bgl.
        for u in UNIFORM_BRIDGE_TABLE {
            assert_eq!(u.group, 0, "uniform '{}' must bind in @group(0)", u.external_name);
        }
        for t in TEXTURE_BRIDGE_TABLE {
            assert_eq!(t.group, 0, "texture '{}' must bind in @group(0)", t.external_name);
        }
        assert_eq!(
            lookup_uniform("fogDensity").unwrap().status,
            BridgeSupportStatus::Degraded
        );
        assert_eq!(
            lookup_texture("depthtex2").unwrap().status,
            BridgeSupportStatus::Degraded
        );
        assert_eq!(
            lookup_texture("shadowcolor1").unwrap().status,
            BridgeSupportStatus::Degraded
        );
    }
}
