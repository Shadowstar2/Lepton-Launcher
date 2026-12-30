use directories::{BaseDirs, ProjectDirs};
use lepton_abi::{LeptonError, Result};
use std::fs;
use std::path::{Path, PathBuf};

/// Folder name used directly under `%APPDATA%` on Windows.
pub const WINDOWS_APP_FOLDER_NAME: &str = "Lepton Launcher";

/// Summary returned by one-time migration from legacy launcher directories.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MigrationReport {
    pub copied_files: usize,
    pub skipped_files: usize,
    pub warning: Option<String>,
}

/// Cross-platform directory layout for Lepton Launcher data and global caches.
#[derive(Debug, Clone)]
pub struct LeptonPaths {
    pub config_dir: PathBuf,
    pub data_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub artifact_cache_dir: PathBuf,
    pub libraries_dir: PathBuf,
    pub assets_dir: PathBuf,
    pub versions_dir: PathBuf,
    pub instances_dir: PathBuf,
    pub runtime_dir: PathBuf,
    pub logs_dir: PathBuf,
    pub config_file: PathBuf,
    pub token_file: PathBuf,
}

impl LeptonPaths {
    /// Resolves OS-standard paths:
    /// - Windows: `%APPDATA%\Lepton Launcher\` for config and data, and
    ///   `%LOCALAPPDATA%\Lepton Launcher\cache\` for shared caches.
    /// - macOS: `~/Library/Application Support/org.lepton.LeptonLauncher`.
    /// - Linux: XDG directories (`~/.config/leptonlauncher`, `~/.local/share/leptonlauncher`).
    pub fn discover() -> Result<Self> {
        #[cfg(windows)]
        {
            let base = BaseDirs::new().ok_or_else(|| {
                LeptonError::Io(std::io::Error::new(
                    std::io::ErrorKind::NotFound,
                    "Unable to determine platform application directories",
                ))
            })?;
            let roaming_root = base.data_dir().join(WINDOWS_APP_FOLDER_NAME);
            let cache_dir = base.cache_dir().join(WINDOWS_APP_FOLDER_NAME).join("cache");
            Ok(Self::from_roots(roaming_root.clone(), roaming_root, cache_dir))
        }

        #[cfg(not(windows))]
        {
            let proj = ProjectDirs::from("org", "lepton", "LeptonLauncher").ok_or_else(|| {
                LeptonError::Io(std::io::Error::new(
                    std::io::ErrorKind::NotFound,
                    "Unable to determine platform application directories",
                ))
            })?;

            let config_dir = proj.config_dir().to_path_buf();
            let data_dir = proj.data_dir().to_path_buf();
            let cache_dir = proj.cache_dir().to_path_buf();

            Ok(Self::from_roots(config_dir, data_dir, cache_dir))
        }
    }

    /// Returns legacy `(data_root, config_root)` candidates from earlier `ProjectDirs`
    /// layouts (`%LOCALAPPDATA%\lepton\LeptonLauncher\data\` and `%APPDATA%\lepton\LeptonLauncher\`).
    pub fn legacy_data_sources() -> Vec<PathBuf> {
        let mut sources = Vec::new();
        if let Some(proj) = ProjectDirs::from("org", "lepton", "LeptonLauncher") {
            let local_data = proj.data_local_dir().to_path_buf();
            if !sources.contains(&local_data) {
                sources.push(local_data);
            }
            let roaming_data = proj.data_dir().to_path_buf();
            if !sources.contains(&roaming_data) {
                sources.push(roaming_data);
            }
            let roaming_config = proj.config_dir().to_path_buf();
            if !sources.contains(&roaming_config) {
                sources.push(roaming_config);
            }
        }
        sources
    }

    pub fn from_roots(config_dir: PathBuf, data_dir: PathBuf, cache_dir: PathBuf) -> Self {
        let artifact_cache_dir = cache_dir.join("artifacts");
        let mc_cache_dir = cache_dir.join("minecraft");
        let libraries_dir = mc_cache_dir.join("libraries");
        let assets_dir = mc_cache_dir.join("assets");
        let versions_dir = mc_cache_dir.join("versions");
        let instances_dir = data_dir.join("instances");
        let runtime_dir = data_dir.join("runtime");
        let logs_dir = data_dir.join("logs");
        let config_file = config_dir.join("config.json");
        #[cfg(windows)]
        let token_file = data_dir.join("auth_session.dpapi");
        #[cfg(not(windows))]
        let token_file = data_dir.join("auth_session.bin");

        Self {
            config_dir,
            data_dir,
            cache_dir,
            artifact_cache_dir,
            libraries_dir,
            assets_dir,
            versions_dir,
            instances_dir,
            runtime_dir,
            logs_dir,
            config_file,
            token_file,
        }
    }

    /// Safely migrates existing data/config from legacy `%LOCALAPPDATA%\lepton\LeptonLauncher\data\`
    /// and `%APPDATA%\lepton\LeptonLauncher\` into the active Roaming directory without
    /// overwriting newer files. Non-fatal: locked or unreadable files are skipped and surfaced
    /// in [`MigrationReport::warning`].
    pub fn migrate_legacy_local_data(&self) -> MigrationReport {
        let sources = Self::legacy_data_sources();
        let refs: Vec<&Path> = sources.iter().map(PathBuf::as_path).collect();
        migrate_from_sources(&refs, &self.data_dir, &self.config_dir)
    }

    /// Creates all base directories if they do not exist.
    pub fn ensure_dirs(&self) -> Result<()> {
        for dir in [
            &self.config_dir,
            &self.data_dir,
            &self.cache_dir,
            &self.artifact_cache_dir,
            &self.libraries_dir,
            &self.assets_dir,
            &self.versions_dir,
            &self.instances_dir,
            &self.runtime_dir,
            &self.logs_dir,
        ] {
            fs::create_dir_all(dir)?;
        }
        Ok(())
    }

    /// Returns the directory for a specific cached artifact keyed by SHA-1 or SHA-512 hash.
    pub fn cached_artifact_path(&self, algo: &str, hash: &str) -> PathBuf {
        let prefix = hash.get(0..2).unwrap_or("00");
        self.artifact_cache_dir.join(algo).join(prefix).join(hash)
    }

    /// Returns the global directory for a cached Minecraft version.
    pub fn version_dir(&self, mc_version: &str) -> PathBuf {
        self.versions_dir.join(mc_version)
    }

    /// Returns the path to a cached vanilla Minecraft version JSON.
    pub fn version_json_path(&self, mc_version: &str) -> PathBuf {
        self.version_dir(mc_version).join(format!("{mc_version}.json"))
    }

    /// Returns the path to a cached vanilla Minecraft client JAR.
    pub fn version_jar_path(&self, mc_version: &str) -> PathBuf {
        self.version_dir(mc_version).join(format!("{mc_version}.jar"))
    }

    /// Returns the version-specific extracted natives directory.
    pub fn natives_dir(&self, mc_version: &str) -> PathBuf {
        self.version_dir(mc_version).join("natives")
    }

    /// Returns the cached path for a Fabric or Legacy Fabric loader profile JSON.
    pub fn fabric_profile_path(&self, mc_version: &str, loader_version: &str) -> PathBuf {
        self.loader_profile_path(mc_version, loader_version, lepton_abi::ModLoader::Fabric)
    }

    pub fn loader_profile_path(
        &self,
        mc_version: &str,
        loader_version: &str,
        loader: lepton_abi::ModLoader,
    ) -> PathBuf {
        let prefix = match loader {
            lepton_abi::ModLoader::LegacyFabric => "legacy-fabric-loader",
            _ => "fabric-loader",
        };
        self.version_dir(mc_version)
            .join(format!("{prefix}-{loader_version}-{mc_version}.json"))
    }

    /// Returns the path to an asset index JSON inside `assets/indexes/`.
    pub fn asset_index_path(&self, index_id: &str) -> PathBuf {
        self.assets_dir
            .join("indexes")
            .join(format!("{index_id}.json"))
    }

    /// Returns the path to a hashed asset object inside `assets/objects/<hh>/<hash>`.
    pub fn asset_object_path(&self, hash: &str) -> PathBuf {
        let lower = hash.to_ascii_lowercase();
        let prefix = lower.get(0..2).unwrap_or("00");
        self.assets_dir.join("objects").join(prefix).join(&lower)
    }

    /// Returns the launcher-managed path for the built-in `lepton-ui.jar` runtime mod
    /// (intentionally stored outside `<instance>/mods/` so it cannot be removed or toggled off).
    pub fn lepton_ui_jar_path(&self) -> PathBuf {
        self.runtime_dir.join("lepton-ui.jar")
    }

    /// Returns the directory holding the user's saved skin `.png` library and `skins.json`.
    pub fn skins_dir(&self) -> PathBuf {
        self.data_dir.join("skins")
    }

    /// Returns the path to the saved skins manifest (`<data_dir>/skins/skins.json`).
    pub fn skins_manifest_path(&self) -> PathBuf {
        self.skins_dir().join("skins.json")
    }

    /// Returns the root folder for a named instance ID.
    pub fn instance_dir(&self, instance_id: &str) -> PathBuf {
        self.instances_dir.join(instance_id)
    }

    /// Ensures a parent directory exists before writing a file.
    pub fn ensure_parent(path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        Ok(())
    }
}

/// Idempotently migrates data/config from a single legacy root into `new_data_dir` / `new_config_dir`.
pub fn migrate_data_dir(
    legacy_root: &Path,
    new_data_dir: &Path,
    new_config_dir: &Path,
) -> MigrationReport {
    migrate_from_sources(&[legacy_root], new_data_dir, new_config_dir)
}

/// Idempotently copies data/config from ordered legacy roots into `new_data_dir` / `new_config_dir`
/// when the destination does not yet exist or is missing core data/config files.
/// Never overwrites newer files already present in the destination.
pub fn migrate_from_sources(
    legacy_roots: &[&Path],
    new_data_dir: &Path,
    new_config_dir: &Path,
) -> MigrationReport {
    let mut report = MigrationReport::default();

    let missing_config = !new_config_dir.join("config.json").exists()
        && !new_config_dir.join("settings.json").exists();
    let needs_data_migration = !new_data_dir.exists()
        || !new_data_dir.join("instances").is_dir()
        || dir_is_empty(&new_data_dir.join("instances"))
        || missing_config;

    if !needs_data_migration {
        return report;
    }

    for legacy_root in legacy_roots {
        if !legacy_root.is_dir() || *legacy_root == new_data_dir || *legacy_root == new_config_dir {
            continue;
        }
        copy_dir_recursive(
            legacy_root,
            legacy_root,
            legacy_roots,
            new_data_dir,
            new_config_dir,
            &mut report,
        );
    }

    report
}

fn dir_is_empty(path: &Path) -> bool {
    match fs::read_dir(path) {
        Ok(mut iter) => iter.next().is_none(),
        Err(_) => true,
    }
}

fn copy_dir_recursive(
    legacy_root: &Path,
    current_src: &Path,
    all_legacy_roots: &[&Path],
    new_data_dir: &Path,
    new_config_dir: &Path,
    report: &mut MigrationReport,
) {
    let Ok(entries) = fs::read_dir(current_src) else {
        report.skipped_files += 1;
        if report.warning.is_none() {
            report.warning = Some(format!(
                "Skipped unreadable directory during migration: {}",
                current_src.display()
            ));
        }
        return;
    };

    for entry in entries.flatten() {
        let src_path = entry.path();
        let Ok(rel) = src_path.strip_prefix(legacy_root) else {
            continue;
        };

        if src_path.is_dir() {
            copy_dir_recursive(
                legacy_root,
                &src_path,
                all_legacy_roots,
                new_data_dir,
                new_config_dir,
                report,
            );
            continue;
        }

        let is_top_level_config = rel.components().count() == 1
            && matches!(
                rel.file_name().and_then(|n| n.to_str()),
                Some("config.json") | Some("settings.json")
            );
        let dst_path = if is_top_level_config {
            new_config_dir.join(rel)
        } else {
            new_data_dir.join(rel)
        };

        if !should_copy_file(&src_path, &dst_path) {
            continue;
        }

        if let Some(parent) = dst_path.parent() {
            if let Err(e) = fs::create_dir_all(parent) {
                report.skipped_files += 1;
                if report.warning.is_none() {
                    report.warning = Some(format!("Skipped migration file ({e})"));
                }
                continue;
            }
        }

        let copy_res = if rel.file_name().and_then(|n| n.to_str()) == Some("instance.json") {
            copy_instance_manifest(&src_path, &dst_path, all_legacy_roots, new_data_dir)
        } else {
            fs::copy(&src_path, &dst_path).map(|_| ())
        };

        match copy_res {
            Ok(()) => report.copied_files += 1,
            Err(e) => {
                report.skipped_files += 1;
                if report.warning.is_none() {
                    report.warning = Some(format!(
                        "Skipped locked/unreadable file during migration: {} ({e})",
                        rel.display()
                    ));
                }
            }
        }
    }
}

fn should_copy_file(src: &Path, dst: &Path) -> bool {
    if !dst.exists() {
        return true;
    }
    let src_mod = fs::metadata(src).and_then(|m| m.modified()).ok();
    let dst_mod = fs::metadata(dst).and_then(|m| m.modified()).ok();
    match (src_mod, dst_mod) {
        (Some(s), Some(d)) => s > d,
        // Conservatively keep existing destination file when timestamps cannot be compared.
        _ => false,
    }
}

fn copy_instance_manifest(
    src: &Path,
    dst: &Path,
    legacy_roots: &[&Path],
    new_data_dir: &Path,
) -> std::io::Result<()> {
    let raw = fs::read_to_string(src)?;
    if let Ok(mut json) = serde_json::from_str::<serde_json::Value>(&raw) {
        if let Some(game_dir_val) = json.get_mut("game_dir") {
            if let Some(old_str) = game_dir_val.as_str() {
                for legacy_root in legacy_roots {
                    if let Ok(rel) = Path::new(old_str).strip_prefix(legacy_root) {
                        *game_dir_val = serde_json::Value::String(
                            new_data_dir.join(rel).display().to_string(),
                        );
                        if let Ok(updated) = serde_json::to_string_pretty(&json) {
                            return fs::write(dst, updated);
                        }
                        break;
                    }
                }
            }
        }
    }
    fs::write(dst, raw)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, SystemTime};

    fn unique_temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("lepton_paths_test_{label}_{nanos}"));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn migrates_legacy_data_and_rewrites_instance_game_dir() {
        let root = unique_temp_dir("migrate");
        let legacy = root.join("local_data");
        let roaming_data = root.join("Lepton Launcher");
        let roaming_cfg = root.join("Lepton Launcher");

        let legacy_inst = legacy.join("instances").join("default");
        let legacy_mc = legacy_inst.join(".minecraft");
        fs::create_dir_all(&legacy_mc).unwrap();
        fs::write(legacy.join("config.json"), r#"{"developer_mode":false}"#).unwrap();
        fs::write(legacy_mc.join("options.txt"), "fov:0.5\n").unwrap();
        let manifest = serde_json::json!({
            "id": "default",
            "name": "Default",
            "game_dir": legacy_mc.display().to_string()
        });
        fs::write(legacy_inst.join("instance.json"), manifest.to_string()).unwrap();

        let report = migrate_data_dir(&legacy, &roaming_data, &roaming_cfg);
        assert!(report.copied_files >= 3);
        assert_eq!(report.skipped_files, 0);
        assert!(roaming_cfg.join("config.json").exists());
        assert!(roaming_data
            .join("instances")
            .join("default")
            .join(".minecraft")
            .join("options.txt")
            .exists());

        let migrated_raw = fs::read_to_string(
            roaming_data
                .join("instances")
                .join("default")
                .join("instance.json"),
        )
        .unwrap();
        let migrated_json: serde_json::Value = serde_json::from_str(&migrated_raw).unwrap();
        assert_eq!(
            migrated_json["game_dir"].as_str().unwrap(),
            roaming_data
                .join("instances")
                .join("default")
                .join(".minecraft")
                .display()
                .to_string()
        );

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn migrates_from_both_legacy_local_and_old_roaming_folders() {
        let root = unique_temp_dir("dual_sources");
        let legacy_local = root.join("local_lepton").join("data");
        let legacy_roaming_data = root.join("roaming_lepton").join("data");
        let legacy_roaming_cfg = root.join("roaming_lepton").join("config");
        let target = root.join("Lepton Launcher");

        fs::create_dir_all(&legacy_local).unwrap();
        fs::create_dir_all(legacy_roaming_data.join("instances").join("fabric")).unwrap();
        fs::create_dir_all(&legacy_roaming_cfg).unwrap();

        fs::write(legacy_local.join("auth_session.dpapi"), b"old_token").unwrap();
        std::thread::sleep(Duration::from_millis(25));
        fs::write(legacy_roaming_data.join("auth_session.dpapi"), b"new_token").unwrap();
        fs::write(legacy_roaming_cfg.join("config.json"), r#"{"global_ram_mb":2048}"#).unwrap();
        let manifest = serde_json::json!({
            "id": "fabric",
            "name": "Fabric",
            "game_dir": legacy_roaming_data.join("instances").join("fabric").join(".minecraft").display().to_string()
        });
        fs::write(
            legacy_roaming_data
                .join("instances")
                .join("fabric")
                .join("instance.json"),
            manifest.to_string(),
        )
        .unwrap();

        let report = migrate_from_sources(
            &[&legacy_local, &legacy_roaming_data, &legacy_roaming_cfg],
            &target,
            &target,
        );
        assert!(report.copied_files >= 3);
        assert_eq!(fs::read(target.join("auth_session.dpapi")).unwrap(), b"new_token");
        assert!(target.join("config.json").exists());

        let migrated_raw =
            fs::read_to_string(target.join("instances").join("fabric").join("instance.json"))
                .unwrap();
        let migrated_json: serde_json::Value = serde_json::from_str(&migrated_raw).unwrap();
        assert_eq!(
            migrated_json["game_dir"].as_str().unwrap(),
            target
                .join("instances")
                .join("fabric")
                .join(".minecraft")
                .display()
                .to_string()
        );

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn migration_does_not_overwrite_newer_roaming_files() {
        let root = unique_temp_dir("newer");
        let legacy = root.join("local_data");
        let target = root.join("Lepton Launcher");

        fs::create_dir_all(&legacy).unwrap();
        fs::create_dir_all(&target).unwrap();

        fs::write(legacy.join("auth_session.dpapi"), b"old").unwrap();
        std::thread::sleep(Duration::from_millis(25));
        fs::write(target.join("auth_session.dpapi"), b"new").unwrap();
        fs::write(target.join("config.json"), r#"{"fresh":true}"#).unwrap();

        let _report = migrate_data_dir(&legacy, &target, &target);
        assert_eq!(fs::read(target.join("auth_session.dpapi")).unwrap(), b"new");

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn migration_is_noop_when_legacy_missing() {
        let root = unique_temp_dir("missing");
        let legacy = root.join("does_not_exist");
        let target = root.join("Lepton Launcher");

        let report = migrate_data_dir(&legacy, &target, &target);
        assert_eq!(report, MigrationReport::default());
        assert!(!target.exists());

        let _ = fs::remove_dir_all(&root);
    }
}
