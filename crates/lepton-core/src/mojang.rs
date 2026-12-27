use lepton_abi::{LeptonError, Result, VersionManifest};
use reqwest::Client;
use sha1::{Digest, Sha1};
use std::fs;
use std::path::Path;

use crate::paths::LeptonPaths;

const VERSION_MANIFEST_URL: &str =
    "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";

/// Client for Mojang Piston Meta manifests and SHA-1 verified artifact downloads.
#[derive(Clone)]
pub struct MojangClient {
    http: Client,
}

impl MojangClient {
    pub fn new(http: Client) -> Self {
        Self { http }
    }

    pub async fn fetch_version_manifest(&self) -> Result<VersionManifest> {
        let resp = self
            .http
            .get(VERSION_MANIFEST_URL)
            .send()
            .await
            .map_err(|e| LeptonError::Http(e.to_string()))?;
        if !resp.status().is_success() {
            return Err(LeptonError::Mojang(format!(
                "Failed to fetch version_manifest_v2.json ({})",
                resp.status()
            )));
        }
        resp.json::<VersionManifest>()
            .await
            .map_err(|e| LeptonError::Http(e.to_string()))
    }

    pub async fn fetch_version_json(&self, version_url: &str) -> Result<serde_json::Value> {
        let resp = self
            .http
            .get(version_url)
            .send()
            .await
            .map_err(|e| LeptonError::Http(e.to_string()))?;
        if !resp.status().is_success() {
            return Err(LeptonError::Mojang(format!(
                "Failed to fetch version JSON ({})",
                resp.status()
            )));
        }
        resp.json::<serde_json::Value>()
            .await
            .map_err(|e| LeptonError::Http(e.to_string()))
    }

    /// Downloads an artifact into the global SHA-1 cache (if not already present)
    /// and copies it to `dest_path`, verifying SHA-1 before accepting bytes.
    pub async fn download_verified_sha1(
        &self,
        paths: &LeptonPaths,
        url: &str,
        expected_sha1: &str,
        dest_path: &Path,
    ) -> Result<()> {
        let normalized_hash = expected_sha1.to_ascii_lowercase();
        let cache_path = paths.cached_artifact_path("sha1", &normalized_hash);

        if cache_path.exists() {
            let cached = fs::read(&cache_path)?;
            if sha1_hex(&cached) == normalized_hash {
                LeptonPaths::ensure_parent(dest_path)?;
                fs::copy(&cache_path, dest_path)?;
                return Ok(());
            }
        }

        let resp = self
            .http
            .get(url)
            .send()
            .await
            .map_err(|e| LeptonError::Http(e.to_string()))?;
        if !resp.status().is_success() {
            return Err(LeptonError::Mojang(format!(
                "Download failed ({}) for {url}",
                resp.status()
            )));
        }
        let bytes = resp
            .bytes()
            .await
            .map_err(|e| LeptonError::Http(e.to_string()))?;
        let actual = sha1_hex(&bytes);
        if actual != normalized_hash {
            return Err(LeptonError::HashMismatch {
                artifact: url.to_string(),
                expected: normalized_hash,
                actual,
            });
        }

        LeptonPaths::ensure_parent(&cache_path)?;
        fs::write(&cache_path, &bytes)?;
        LeptonPaths::ensure_parent(dest_path)?;
        fs::write(dest_path, &bytes)?;
        Ok(())
    }
}

pub fn sha1_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha1::new();
    hasher.update(bytes);
    hex::encode(hasher.finalize())
}
