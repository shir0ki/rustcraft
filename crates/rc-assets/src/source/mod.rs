//! Unified Game Assets Directory & Automatic File Integrity Verification.

mod discovery;
mod downloader;
mod hash;
mod integrity;
mod java_runtime;
mod manifest;

#[allow(unused_imports)]
pub use discovery::{
    AssetObjectIndex, configured_custom_asset_source, discover_client_jar_in_path,
    discover_launcher_minecraft_dirs, discover_official_client_jar,
    discover_official_minecraft_dir, ensure_unified_layout, ensure_vanilla_blocks_json,
    load_vanilla_registry_table, normalize_user_path_input, parse_vanilla_registry_table,
    resolve_server_jar, resolve_textures_jar,
    resolve_textures_jar_with_mc_dir, set_configured_custom_asset_source, unified_assets_root,
};
pub use downloader::{
    DownloadProgressUpdate, DownloadSyncResult, asset_mirror_base,
    auto_download_enabled_by_default, auto_download_missing_assets_with_metrics,
    auto_download_missing_assets_with_progress, is_asset_download_cancelled,
    request_cancel_asset_download, reset_asset_download_cancel, rewrite_asset_url_for_mirror,
    set_configured_asset_mirror, set_configured_proxy_override,
};
pub use hash::{hash_file_sha1, hash_file_sha256};
#[allow(unused_imports)]
pub use integrity::{
    CLIENT_JAR_FILENAME, IntegrityIssue, IntegrityReport, IssueSeverity, client_jar_path,
    validate_audio_magic, verify_game_assets_integrity,
};
pub use java_runtime::{
    adoptium_jre21_api_url, check_java_available, discover_java_executable,
    ensure_portable_java_21, parse_adoptium_release_json, parse_java_major_version,
    probe_java_major_version,
};
pub use manifest::{
    extract_asset_index, extract_download_entry, plan_unified_audio_downloads,
    resolve_manifest_version,
};

#[cfg(test)]
mod tests {
    use super::hash::{Sha1, Sha256};
    use super::*;
    use std::fs::{self, File};
    use std::io::Write;
    use std::path::Path;
    use zip::write::SimpleFileOptions;

    #[test]
    fn sha256_matches_nist_vectors() {
        let mut h_empty = Sha256::new();
        h_empty.update(b"");
        assert_eq!(
            h_empty.finalize_hex(),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );

        let mut h_abc = Sha256::new();
        h_abc.update(b"abc");
        assert_eq!(
            h_abc.finalize_hex(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn unified_integrity_detects_missing_and_corrupted_files() {
        let dir = std::env::temp_dir().join(format!("rc_integrity_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        ensure_unified_layout(&dir);

        // 1. Empty unified directory -> reports missing textures, music, and server.jar
        let rep0 = verify_game_assets_integrity(&dir);
        assert!(!rep0.textures_ok);
        assert!(!rep0.music_ok);
        assert!(!rep0.server_jar_ok);

        // 2. Populate valid synthetic minecraft.jar, server/server.jar, and OGG music/SFX
        let jar_path = dir.join("minecraft.jar");
        {
            let f = File::create(&jar_path).unwrap();
            let mut zw = zip::ZipWriter::new(f);
            zw.start_file(
                "assets/minecraft/textures/block/stone.png",
                SimpleFileOptions::default(),
            )
            .unwrap();
            zw.write_all(&[137, 80, 78, 71]).unwrap();
            zw.finish().unwrap();
        }
        let server_jar = dir.join("server").join("server.jar");
        {
            let f = File::create(&server_jar).unwrap();
            let mut zw = zip::ZipWriter::new(f);
            zw.start_file("META-INF/MANIFEST.MF", SimpleFileOptions::default())
                .unwrap();
            zw.write_all(b"Manifest-Version: 1.0\nMain-Class: net.minecraft.bundler.Main\n")
                .unwrap();
            zw.finish().unwrap();
        }
        let music_file = dir.join("sounds").join("music").join("calm1.ogg");
        fs::write(&music_file, b"OggS\x00\x02dummy_ogg_payload").unwrap();

        let rep1 = verify_game_assets_integrity(&dir);
        assert!(rep1.textures_ok);
        assert!(rep1.music_ok);
        assert!(rep1.server_jar_ok);
        assert!(rep1.manifest_generated);
        assert_eq!(rep1.manifest_verified_files, 3);

        // 3. Corrupt 1 byte in music file -> SHA-256 mismatch caught immediately!
        fs::write(&music_file, b"OggS\x00\x02TAMPERED_payload").unwrap();
        let rep2 = verify_game_assets_integrity(&dir);
        assert!(
            rep2.issues
                .iter()
                .any(|i| i.severity == IssueSeverity::Corrupted
                    && i.relative_path == "sounds/music/calm1.ogg"),
            "expected SHA-256 corruption issue, got {:?}",
            rep2.issues
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn sha1_matches_nist_vectors() {
        let mut h_empty = Sha1::new();
        h_empty.update(b"");
        assert_eq!(
            h_empty.finalize_hex(),
            "da39a3ee5e6b4b0d3255bfef95601890afd80709"
        );

        let mut h_abc = Sha1::new();
        h_abc.update(b"abc");
        assert_eq!(
            h_abc.finalize_hex(),
            "a9993e364706816aba3e25717850c26c9cd0d89d"
        );
    }

    #[test]
    fn manifest_and_audio_index_parsers_extract_client_server_and_audio() {
        let manifest = r#"{
            "latest": { "release": "1.21.4", "snapshot": "25w01a" },
            "versions": [
                { "id": "1.21.4", "type": "release", "url": "https://piston-meta.mojang.com/v1/packages/abc/1.21.4.json" }
            ]
        }"#;
        let (ver, url) = resolve_manifest_version(manifest, "latest").unwrap();
        assert_eq!(ver, "1.21.4");
        assert!(url.ends_with("/1.21.4.json"));

        let ver_json = r#"{
            "assetIndex": { "id": "19", "sha1": "0123456789abcdef0123456789abcdef01234567", "url": "https://piston-meta.mojang.com/19.json" },
            "downloads": {
                "client": { "sha1": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", "size": 25000000, "url": "https://piston-data.mojang.com/client.jar" },
                "server": { "sha1": "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb", "size": 50000000, "url": "https://piston-data.mojang.com/server.jar" }
            }
        }"#;
        let (c_url, c_sha, c_sz) = extract_download_entry(ver_json, "client").unwrap();
        assert_eq!(c_url, "https://piston-data.mojang.com/client.jar");
        assert_eq!(c_sha.len(), 40);
        assert_eq!(c_sz, 25000000);

        let (s_url, s_sha, s_sz) = extract_download_entry(ver_json, "server").unwrap();
        assert_eq!(s_url, "https://piston-data.mojang.com/server.jar");
        assert_eq!(s_sha.len(), 40);
        assert_eq!(s_sz, 50000000);

        let idx_json = r#"{
            "objects": {
                "minecraft/sounds/music/game/calm1.ogg": { "hash": "1111111111111111111111111111111111111111", "size": 1024 },
                "minecraft/sounds/random/click.ogg": { "hash": "2222222222222222222222222222222222222222", "size": 512 }
            }
        }"#;
        let plan = plan_unified_audio_downloads(idx_json, Path::new("assets"));
        assert_eq!(plan.len(), 2);
        assert!(
            plan.iter()
                .any(|(is_m, _, dest)| *is_m && dest.ends_with("sounds/music/track_00.ogg"))
        );
        assert!(
            plan.iter()
                .any(|(is_m, _, dest)| !*is_m && dest.ends_with("sounds/ui_click/0.ogg"))
        );
    }

    #[test]
    fn n52_manifest_resolves_26_4_1_and_26_4_x_fallback() {
        let manifest = r#"{
            "latest": { "release": "26.4.2" },
            "versions": [
                { "id": "26.4.2", "type": "release", "url": "https://piston-meta.mojang.com/26.4.2.json" },
                { "id": "26.4.0", "type": "release", "url": "https://piston-meta.mojang.com/26.4.0.json" }
            ]
        }"#;
        let (ver, url) = resolve_manifest_version(manifest, "26.4.1").unwrap();
        assert_eq!(ver, "26.4.2");
        assert!(url.ends_with("/26.4.2.json"));
    }

    #[test]
    fn n53_parses_java_major_version_and_adoptium_json() {
        assert_eq!(
            parse_java_major_version("openjdk version \"21.0.5\" 2024-10-15"),
            Some(21)
        );
        assert_eq!(
            parse_java_major_version("java version \"1.8.0_402\""),
            Some(8)
        );
        assert_eq!(
            parse_java_major_version("openjdk 25.0.1 2025-10-21"),
            Some(25)
        );
        let adoptium = r#"[{"binary":{"package":{"checksum":"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef","link":"https://github.com/adoptium/jre21.tar.gz"}}}]"#;
        let (link, sha) = parse_adoptium_release_json(adoptium).unwrap();
        assert!(link.ends_with("jre21.tar.gz"));
        assert_eq!(sha.len(), 64);
    }

    #[test]
    fn r08_textures_jar_precedence_and_official_readonly_fallback() {
        let base =
            std::env::temp_dir().join(format!("rustcraft_r08_jar_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let local_assets = base.join("assets");
        let mc_dir = base.join(".minecraft");
        let ver_dir = mc_dir.join("versions").join(rc_data::VANILLA_VERSION);
        let old_ver_dir = mc_dir.join("versions").join("1.21.4");
        fs::create_dir_all(&local_assets).unwrap();
        fs::create_dir_all(&ver_dir).unwrap();
        fs::create_dir_all(&old_ver_dir).unwrap();

        let old_jar = old_ver_dir.join("1.21.4.jar");
        fs::write(&old_jar, b"old").unwrap();
        // 1. Falls back to available version in .minecraft when local assets/ is empty
        assert_eq!(
            resolve_textures_jar_with_mc_dir(&local_assets, None, Some(&mc_dir)),
            Some(old_jar.clone())
        );

        // 2. Prefers exact VANILLA_VERSION in .minecraft over older versions
        let exact_jar = ver_dir.join(format!("{}.jar", rc_data::VANILLA_VERSION));
        fs::write(&exact_jar, b"exact").unwrap();
        assert_eq!(
            resolve_textures_jar_with_mc_dir(&local_assets, None, Some(&mc_dir)),
            Some(exact_jar.clone())
        );
        // Zero-copy check: nothing was copied into local_assets
        assert!(!local_assets.join("minecraft.jar").exists());
        assert!(!local_assets.join("client.jar").exists());

        // 3. Local assets/client.jar overrides .minecraft
        let local_client = local_assets.join("client.jar");
        fs::write(&local_client, b"local-client").unwrap();
        assert_eq!(
            resolve_textures_jar_with_mc_dir(&local_assets, None, Some(&mc_dir)),
            Some(local_client.clone())
        );

        // 4. Local assets/minecraft.jar overrides assets/client.jar
        let local_mc = local_assets.join("minecraft.jar");
        fs::write(&local_mc, b"local-mc").unwrap();
        assert_eq!(
            resolve_textures_jar_with_mc_dir(&local_assets, None, Some(&mc_dir)),
            Some(local_mc.clone())
        );

        // 5. Explicit CLI override has highest precedence
        let cli_jar = base.join("override.jar");
        fs::write(&cli_jar, b"cli").unwrap();
        assert_eq!(
            resolve_textures_jar_with_mc_dir(&local_assets, Some(&cli_jar), Some(&mc_dir)),
            Some(cli_jar)
        );

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn r08_asset_object_index_precedence_and_official_fallback() {
        let base =
            std::env::temp_dir().join(format!("rustcraft_r08_idx_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let local_assets = base.join("assets");
        let mc_assets = base.join(".minecraft").join("assets");
        fs::create_dir_all(local_assets.join("indexes")).unwrap();
        fs::create_dir_all(local_assets.join("objects").join("aa")).unwrap();
        fs::create_dir_all(mc_assets.join("indexes")).unwrap();
        fs::create_dir_all(mc_assets.join("objects").join("bb")).unwrap();

        let official_hash = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
        let official_obj = mc_assets.join("objects").join("bb").join(official_hash);
        fs::write(&official_obj, b"ogg-official").unwrap();
        fs::write(
            mc_assets.join("indexes").join("26.json"),
            format!(
                r#"{{"objects":{{"minecraft/sounds/dig/stone1.ogg":{{"hash":"{official_hash}","size":12}}}}}}"#
            ),
        )
        .unwrap();

        // 1. Local indexes empty -> falls back read-only to .minecraft/assets/objects
        let idx =
            AssetObjectIndex::discover_with_mc_dir(&local_assets, Some(&base.join(".minecraft")));
        assert_eq!(
            idx.resolve("minecraft/sounds/dig/stone1.ogg"),
            Some(official_obj)
        );

        // 2. Local index present -> takes priority over .minecraft
        let local_hash = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        let local_obj = local_assets.join("objects").join("aa").join(local_hash);
        fs::write(&local_obj, b"ogg-local").unwrap();
        fs::write(
            local_assets.join("indexes").join("26.json"),
            format!(
                r#"{{"objects":{{"minecraft/sounds/dig/stone1.ogg":{{"hash":"{local_hash}","size":9}}}}}}"#
            ),
        )
        .unwrap();
        let idx_local =
            AssetObjectIndex::discover_with_mc_dir(&local_assets, Some(&base.join(".minecraft")));
        assert_eq!(
            idx_local.resolve("minecraft/sounds/dig/stone1.ogg"),
            Some(local_obj)
        );

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn online_download_requires_verified_official_license() {
        let base = std::env::temp_dir().join(format!(
            "rustcraft_license_gate_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();
        reset_asset_download_cancel();

        let err = auto_download_missing_assets_with_metrics(&base, false, |_| {})
            .expect_err("unlicensed online asset download must be rejected");
        assert!(
            err.contains("正版 Minecraft 账号授权"),
            "unexpected error: {err}"
        );

        let _ = fs::remove_dir_all(&base);
    }
}
