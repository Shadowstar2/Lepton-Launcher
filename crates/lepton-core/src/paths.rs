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
    pub instances_dir: PathBuf,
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
        let instances_dir = data_dir.join("instances");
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
            instances_dir,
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
            &self.instances_dir,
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
