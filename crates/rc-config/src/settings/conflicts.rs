//! Keybind conflict detection and default-restore helpers for `ControlSettings`.

/// F46 (v126): Group of action slots bound to the exact same key name.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KeybindConflictGroup {
    pub key_name: String,
    pub action_indices: Vec<usize>,
}

/// F46 (v126): Snapshot of all duplicate keybindings in `ControlSettings`.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct KeybindConflictSummary {
    pub conflicting_indices: std::collections::HashSet<usize>,
    pub groups: Vec<KeybindConflictGroup>,
}

impl KeybindConflictSummary {
    pub fn has_conflict(&self, idx: usize) -> bool {
        self.conflicting_indices.contains(&idx)
    }

    pub fn conflict_count(&self) -> usize {
        self.conflicting_indices.len()
    }

    pub fn is_empty(&self) -> bool {
        self.conflicting_indices.is_empty()
    }

    /// Return other action indices that share the same key as `idx`.
    pub fn conflict_partners(&self, idx: usize) -> Vec<usize> {
        for group in &self.groups {
            if group.action_indices.contains(&idx) {
                return group
                    .action_indices
                    .iter()
                    .copied()
                    .filter(|&other| other != idx)
                    .collect();
            }
        }
        Vec::new()
    }

    pub fn summary_banner_text(&self) -> Option<String> {
        let count = self.conflict_count();
        if count == 0 {
            return None;
        }
        Some(format!(
            "检测到 {count} 项重复按键绑定（红色高亮），可点击「恢复默认」重置"
        ))
    }
}

/// F46 (v126): Detect all duplicate non-empty key bindings across `ControlSettings`.
pub fn detect_keybind_conflicts(cfg: &super::ControlSettings) -> KeybindConflictSummary {
    let mut by_key: std::collections::BTreeMap<String, Vec<usize>> =
        std::collections::BTreeMap::new();
    for idx in 0..super::KEYBIND_COUNT {
        if let Some(raw_key) = cfg.bind_of(idx) {
            let trimmed = raw_key.trim();
            if trimmed.is_empty() {
                continue;
            }
            by_key
                .entry(trimmed.to_ascii_uppercase())
                .or_default()
                .push(idx);
        }
    }

    let mut summary = KeybindConflictSummary::default();
    for (key_name, indices) in by_key {
        if indices.len() > 1 {
            for &idx in &indices {
                summary.conflicting_indices.insert(idx);
            }
            summary.groups.push(KeybindConflictGroup {
                key_name,
                action_indices: indices,
            });
        }
    }
    summary
}

/// F46 (v126): Restore all keybindings in `ControlSettings` to defaults and return how many changed.
pub fn reset_keybinds_to_default(cfg: &mut super::ControlSettings) -> usize {
    let changed = cfg.modified_count();
    cfg.reset_all();
    changed
}

#[cfg(test)]
mod f46_keybind_conflict_tests {
    use super::{detect_keybind_conflicts, reset_keybinds_to_default};
    use crate::settings::ControlSettings;

    #[test]
    fn f46_detect_keybind_conflicts_identifies_duplicates_and_ignores_unbound() {
        let mut cfg = ControlSettings::default();
        assert!(detect_keybind_conflicts(&cfg).is_empty());

        // Bind Jump (4) to the same key as Move Forward (0, "KeyW")
        cfg.set_bind(4, Some("KeyW".to_owned()));
        // Unbind two slots (7, 8) — unbound slots must never count as conflicts
        cfg.set_bind(7, None);
        cfg.set_bind(8, None);

        let summary = detect_keybind_conflicts(&cfg);
        assert_eq!(summary.conflict_count(), 2);
        assert!(summary.has_conflict(0));
        assert!(summary.has_conflict(4));
        assert!(!summary.has_conflict(7));
        assert!(!summary.has_conflict(8));
        assert_eq!(summary.conflict_partners(4), vec![0]);
        assert!(summary.summary_banner_text().unwrap().contains("2"));
    }

    #[test]
    fn f46_reset_keybinds_to_default_clears_all_conflicts() {
        let mut cfg = ControlSettings::default();
        cfg.set_bind(1, Some("KeyW".to_owned()));
        cfg.set_bind(2, Some("KeyW".to_owned()));
        assert_eq!(detect_keybind_conflicts(&cfg).conflict_count(), 3);

        let restored = reset_keybinds_to_default(&mut cfg);
        assert_eq!(restored, 2);
        assert!(detect_keybind_conflicts(&cfg).is_empty());
        assert_eq!(cfg.modified_count(), 0);
    }
}
