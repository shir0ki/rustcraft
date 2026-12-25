//! Render pass graph topology validator (`shadow` / `terrain` / `composite` / `final`)
//! with Ping-Pong buffer reuse tracking and safe hardware-limit pruning.

use std::collections::BTreeSet;

use crate::spec::CompatError;

/// Canonical stage ordering for RustCraft's deferred/post-process render graph.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PassStageKind {
    Shadow = 0,
    Terrain = 1,
    Composite = 2,
    Final = 3,
}

impl PassStageKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Shadow => "shadow",
            Self::Terrain => "terrain",
            Self::Composite => "composite",
            Self::Final => "final",
        }
    }
}

/// Logical render pass node participating in the shader compatibility graph.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PassNode {
    pub name: String,
    pub stage: PassStageKind,
    pub reads: Vec<String>,
    pub writes: Vec<String>,
    /// True when the pass intentionally reads from buffer slot A and writes to slot B.
    pub uses_ping_pong: bool,
    pub color_targets: u32,
}

/// Hardware limits used to safely prune optional passes on constrained GPUs.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct HardwareLimits {
    pub max_passes: usize,
    pub max_color_attachments: u32,
    pub max_ping_pong_targets: usize,
    pub max_shadow_passes: usize,
}

impl Default for HardwareLimits {
    fn default() -> Self {
        Self {
            max_passes: 16,
            max_color_attachments: 4,
            max_ping_pong_targets: 4,
            max_shadow_passes: 2,
        }
    }
}

/// Validated render graph topology with explicit pruning and warning diagnostics.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ValidatedPassGraph {
    pub ordered_passes: Vec<PassNode>,
    /// Logical `(read_slot, write_slot)` pairs validated for Ping-Pong reuse.
    pub ping_pong_pairs: Vec<(String, String)>,
    /// Passes safely pruned due to hardware limits as `(pass_name, reason)`.
    pub pruned_passes: Vec<(String, String)>,
    pub warnings: Vec<String>,
}

/// Default RustCraft world + post-process graph topology (`shadow` -> `terrain` -> `composite` -> `final`).
pub fn default_rustcraft_pass_graph() -> Vec<PassNode> {
    vec![
        PassNode {
            name: "shadow_near".to_owned(),
            stage: PassStageKind::Shadow,
            reads: Vec::new(),
            writes: vec!["shadowtex0".to_owned()],
            uses_ping_pong: false,
            color_targets: 0,
        },
        PassNode {
            name: "shadow_far".to_owned(),
            stage: PassStageKind::Shadow,
            reads: Vec::new(),
            writes: vec!["shadowtex1".to_owned()],
            uses_ping_pong: false,
            color_targets: 0,
        },
        PassNode {
            name: "terrain".to_owned(),
            stage: PassStageKind::Terrain,
            reads: vec!["shadowtex0".to_owned(), "shadowtex1".to_owned()],
            writes: vec!["hdr_color".to_owned(), "depthtex0".to_owned()],
            uses_ping_pong: false,
            color_targets: 1,
        },
        PassNode {
            name: "composite_0".to_owned(),
            stage: PassStageKind::Composite,
            reads: vec!["hdr_color".to_owned(), "depthtex0".to_owned()],
            writes: vec!["hdr_color".to_owned()],
            uses_ping_pong: true,
            color_targets: 1,
        },
        PassNode {
            name: "final".to_owned(),
            stage: PassStageKind::Final,
            reads: vec!["hdr_color".to_owned()],
            writes: vec!["swapchain".to_owned()],
            uses_ping_pong: false,
            color_targets: 1,
        },
    ]
}

/// Validate `shadow` / `terrain` / `composite` / `final` topology, Ping-Pong reuse,
/// and safely prune optional passes exceeding `limits`.
pub fn validate_pass_graph(
    nodes: &[PassNode],
    limits: HardwareLimits,
) -> Result<ValidatedPassGraph, CompatError> {
    if nodes.is_empty() {
        return Err(CompatError::InvalidPass {
            pass: "<graph>".to_owned(),
            reason: "render pass graph is empty".to_owned(),
        });
    }

    let mut seen_names = BTreeSet::new();
    let mut ordered_passes = Vec::with_capacity(nodes.len());
    let mut ping_pong_pairs = Vec::new();
    let mut pruned_passes = Vec::new();
    let mut warnings = Vec::new();

    let mut last_stage = PassStageKind::Shadow;
    let mut shadow_count = 0usize;
    let mut ping_pong_count = 0usize;
    let mut has_final = false;

    for node in nodes {
        let key = node.name.trim().to_ascii_lowercase();
        if key.is_empty() {
            return Err(CompatError::InvalidPass {
                pass: "<empty>".to_owned(),
                reason: "pass name must not be empty".to_owned(),
            });
        }
        if !seen_names.insert(key) {
            return Err(CompatError::DuplicatePass {
                pass: node.name.clone(),
            });
        }

        // Enforce monotonic stage ordering: shadow -> terrain -> composite -> final.
        if node.stage < last_stage {
            return Err(CompatError::InvalidPass {
                pass: node.name.clone(),
                reason: format!(
                    "stage '{}' cannot follow '{}'",
                    node.stage.label(),
                    last_stage.label()
                ),
            });
        }
        last_stage = node.stage;

        // Detect unsafe read/write aliasing on the same logical buffer without Ping-Pong.
        for r in &node.reads {
            if node.writes.iter().any(|w| w == r) {
                if node.uses_ping_pong {
                    ping_pong_pairs.push((format!("{r}_ping"), format!("{r}_pong")));
                } else {
                    return Err(CompatError::InvalidPass {
                        pass: node.name.clone(),
                        reason: format!(
                            "buffer '{r}' is both read and written without Ping-Pong reuse enabled"
                        ),
                    });
                }
            }
        }

        let is_mandatory = matches!(node.stage, PassStageKind::Terrain | PassStageKind::Final);

        if node.stage == PassStageKind::Shadow && shadow_count >= limits.max_shadow_passes {
            let reason = format!(
                "shadow pass limit reached ({}/{})",
                shadow_count, limits.max_shadow_passes
            );
            log::warn!("[shader-compat] pruning pass '{}': {reason}", node.name);
            warnings.push(format!("pruned pass '{}': {reason}", node.name));
            pruned_passes.push((node.name.clone(), reason));
            continue;
        }

        if node.uses_ping_pong && ping_pong_count >= limits.max_ping_pong_targets && !is_mandatory {
            let reason = format!(
                "ping-pong target limit reached ({}/{})",
                ping_pong_count, limits.max_ping_pong_targets
            );
            log::warn!("[shader-compat] pruning pass '{}': {reason}", node.name);
            warnings.push(format!("pruned pass '{}': {reason}", node.name));
            pruned_passes.push((node.name.clone(), reason));
            continue;
        }

        if ordered_passes.len() >= limits.max_passes && !is_mandatory {
            let reason = format!(
                "pass count limit reached ({}/{})",
                ordered_passes.len(),
                limits.max_passes
            );
            log::warn!("[shader-compat] pruning pass '{}': {reason}", node.name);
            warnings.push(format!("pruned pass '{}': {reason}", node.name));
            pruned_passes.push((node.name.clone(), reason));
            continue;
        }

        let mut accepted = node.clone();
        if accepted.color_targets > limits.max_color_attachments {
            let msg = format!(
                "pass '{}' color_targets clamped from {} to hardware max {}",
                accepted.name, accepted.color_targets, limits.max_color_attachments
            );
            log::warn!("[shader-compat] {msg}");
            warnings.push(msg);
            accepted.color_targets = limits.max_color_attachments;
        }

        if accepted.stage == PassStageKind::Shadow {
            shadow_count += 1;
        }
        if accepted.uses_ping_pong {
            ping_pong_count += 1;
        }
        if accepted.stage == PassStageKind::Final {
            has_final = true;
        }
        ordered_passes.push(accepted);
    }

    if !has_final {
        warnings.push("render pass graph omits an explicit 'final' output pass".to_owned());
    }

    Ok(ValidatedPassGraph {
        ordered_passes,
        ping_pong_pairs,
        pruned_passes,
        warnings,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_default_graph_and_ping_pong() {
        let graph = default_rustcraft_pass_graph();
        let validated =
            validate_pass_graph(&graph, HardwareLimits::default()).expect("valid default graph");
        assert_eq!(validated.ordered_passes.len(), 5);
        assert_eq!(
            validated.ping_pong_pairs,
            vec![("hdr_color_ping".to_owned(), "hdr_color_pong".to_owned())]
        );
        assert!(validated.pruned_passes.is_empty());
    }

    #[test]
    fn rejects_invalid_stage_order_and_unflagged_hazard() {
        let bad_order = vec![
            PassNode {
                name: "final".to_owned(),
                stage: PassStageKind::Final,
                reads: vec![],
                writes: vec!["swapchain".to_owned()],
                uses_ping_pong: false,
                color_targets: 1,
            },
            PassNode {
                name: "shadow".to_owned(),
                stage: PassStageKind::Shadow,
                reads: vec![],
                writes: vec!["shadowtex0".to_owned()],
                uses_ping_pong: false,
                color_targets: 0,
            },
        ];
        assert!(matches!(
            validate_pass_graph(&bad_order, HardwareLimits::default()),
            Err(CompatError::InvalidPass { .. })
        ));

        let hazard = vec![PassNode {
            name: "composite".to_owned(),
            stage: PassStageKind::Composite,
            reads: vec!["hdr_color".to_owned()],
            writes: vec!["hdr_color".to_owned()],
            uses_ping_pong: false,
            color_targets: 1,
        }];
        assert!(matches!(
            validate_pass_graph(&hazard, HardwareLimits::default()),
            Err(CompatError::InvalidPass { .. })
        ));
    }

    #[test]
    fn prunes_excess_passes_and_clamps_color_targets_with_warnings() {
        let mut nodes = default_rustcraft_pass_graph();
        nodes[2].color_targets = 8; // exceeds limit 4
        let tight = HardwareLimits {
            max_passes: 4,
            max_color_attachments: 4,
            max_ping_pong_targets: 0,
            max_shadow_passes: 1,
        };
        let res = validate_pass_graph(&nodes, tight).expect("pruned graph must succeed");
        assert_eq!(res.pruned_passes.len(), 2); // shadow_far + composite_0
        assert_eq!(res.ordered_passes.len(), 3); // shadow_near + terrain + final
        assert!(res.warnings.len() >= 3);
        let terrain = res
            .ordered_passes
            .iter()
            .find(|p| p.name == "terrain")
            .expect("terrain retained");
        assert_eq!(terrain.color_targets, 4);
    }
}
