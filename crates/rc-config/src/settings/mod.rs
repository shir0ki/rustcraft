//! Persistent client settings & multiplayer server list (`rustcraft.cfg`).
//! Zero extra dependencies: clean UTF-8 `key=value` format saved alongside world files.

mod conflicts;
mod controls;
mod io;
mod video;

pub use crate::audio_settings::AudioSettings;
#[allow(unused_imports)]
pub use controls::{
    ControlSettings, KEYBIND_COUNT, KEYBIND_DEFS, KeyBindDef, bind_name_display_zh,
};
#[allow(unused_imports)]
pub use io::{ClientSettings, corrupted_backup_path};
pub use video::{VideoOption, VideoSettings};
// Re-export moved keybind helpers for callers outside this track (e.g. `input/ui_hit.rs`).
#[allow(unused_imports)]
pub use conflicts::{KeybindConflictGroup, KeybindConflictSummary, detect_keybind_conflicts, reset_keybinds_to_default};

#[derive(Clone, Debug)]
pub struct ServerEntry {
    pub name: String,
    pub address: String,
    pub username: String,
    pub edition: rc_proto::ServerEdition,
}

#[cfg(test)]
mod social_muted_persistence_tests {
    use super::ClientSettings;

    #[test]
    fn social_muted_players_round_trips_through_config_file() {
        let dir =
            std::env::temp_dir().join(format!("rustcraft_f28_social_cfg_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let cfg_path = dir.join("rustcraft.cfg");

        let s = ClientSettings {
            muted_players: vec![
                "Griefer99".to_owned(),
                "SpamBot".to_owned(),
                "griefer99".to_owned(),
            ],
            ..Default::default()
        };
        s.save(&cfg_path);

        let loaded = ClientSettings::load(&cfg_path);
        assert_eq!(loaded.muted_players.len(), 2);
        assert!(
            loaded
                .muted_players
                .iter()
                .any(|n| n.eq_ignore_ascii_case("Griefer99"))
        );
        assert!(
            loaded
                .muted_players
                .iter()
                .any(|n| n.eq_ignore_ascii_case("SpamBot"))
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod f36_atomic_and_corrupted_recovery_tests {
    use super::{ClientSettings, corrupted_backup_path};

    #[test]
    fn atomic_save_leaves_no_tmp_and_recovers_corrupted_cfg_and_json() {
        let dir =
            std::env::temp_dir().join(format!("rustcraft_f36_settings_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let cfg_path = dir.join("rustcraft.cfg");
        let json_path = dir.join("settings.json");

        let s = ClientSettings {
            fov_deg: 95.0,
            ..Default::default()
        };
        s.save(&cfg_path);

        for entry in std::fs::read_dir(&dir).unwrap() {
            let name = entry.unwrap().file_name().to_string_lossy().to_string();
            assert!(
                !name.ends_with(".tmp"),
                "unexpected leftover temp file: {name}"
            );
        }
        assert_eq!(ClientSettings::load(&cfg_path).fov_deg, 95.0);

        // Corrupt rustcraft.cfg with invalid UTF-8 bytes
        std::fs::write(&cfg_path, [0xFFu8, 0xFE, 0x00, 0x01]).unwrap();
        let recovered = ClientSettings::load(&cfg_path);
        assert_eq!(recovered.fov_deg, ClientSettings::default().fov_deg);
        assert!(corrupted_backup_path(&cfg_path).exists());
        assert!(!cfg_path.exists());

        // Corrupt settings.json with truncated JSON
        std::fs::write(&json_path, "{\"window_width\": 1920").unwrap();
        let _ = ClientSettings::load(&cfg_path);
        assert!(corrupted_backup_path(&json_path).exists());
        assert!(!json_path.exists());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn muted_uuids_and_asset_sources_round_trip_through_cfg_and_json() {
        let dir = std::env::temp_dir().join(format!(
            "rustcraft_v4_settings_rt_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let cfg_path = dir.join("rustcraft.cfg");

        let uuid_a: [u8; 16] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16];
        let uuid_b: [u8; 16] = [16, 15, 14, 13, 12, 11, 10, 9, 8, 7, 6, 5, 4, 3, 2, 1];
        let orig = ClientSettings {
            muted_uuids: vec![uuid_b, uuid_a, uuid_a],
            asset_mirror_url: "https://bmclapi2.bangbang93.com".to_owned(),
            custom_asset_source: r"C:\Games\Minecraft\versions\26.4.1".to_owned(),
            ..Default::default()
        };
        orig.save(&cfg_path);

        let loaded = ClientSettings::load(&cfg_path);
        assert_eq!(loaded.muted_uuids, vec![uuid_a, uuid_b]);
        assert_eq!(loaded.asset_mirror_url, "https://bmclapi2.bangbang93.com");
        assert_eq!(
            loaded.custom_asset_source,
            r"C:\Games\Minecraft\versions\26.4.1"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
