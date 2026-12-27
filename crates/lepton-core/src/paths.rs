use directories::ProjectDirs;
use lepton_abi::{LeptonError, Result};
use std::fs;
use std::path::{Path, PathBuf};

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
    /// Resolves OS-standard paths (Windows `%APPDATA%`/`%LOCALAPPDATA%`,
    /// macOS `~/Library/Application Support`, Linux XDG directories).
    pub fn discover() -> Result<Self> {
        let proj = ProjectDirs::from("org", "lepton", "LeptonLauncher").ok_or_else(|| {
            LeptonError::Io(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "Unable to determine platform application directories",
            ))
        })?;

        let config_dir = proj.config_dir().to_path_buf();
        let data_dir = proj.data_local_dir().to_path_buf();
        let cache_dir = proj.cache_dir().to_path_buf();

        Ok(Self::from_roots(config_dir, data_dir, cache_dir))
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
