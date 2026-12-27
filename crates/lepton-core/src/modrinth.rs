use lepton_abi::{
    LeptonError, ModStatus, ResolvedMod, Result, CURATED_OPTIMIZATION_MOD_SLUGS,
};
use reqwest::Client;
use serde::Deserialize;
use sha1::{Digest as Sha1Digest, Sha1};
use sha2::Sha512;
use std::collections::HashMap;
use std::fs;
use std::path::Path;

use crate::paths::LeptonPaths;

const MODRINTH_API_BASE: &str = "https://api.modrinth.com/v2";

/// Client for resolving, verifying, and globally caching Fabric optimization mods via Modrinth.
#[derive(Clone)]
pub struct ModrinthClient {
    http: Client,
}

#[derive(Debug, Deserialize)]
struct ModrinthVersion {
    id: String,
    project_id: String,
    version_number: String,
    files: Vec<ModrinthFile>,
}

#[derive(Debug, Deserialize)]
struct ModrinthFile {
    url: String,
    filename: String,
    primary: bool,
    size: u64,
    hashes: HashMap<String, String>,
}

impl ModrinthClient {
    pub fn new(http: Client) -> Self {
        Self { http }
    }

    /// Resolves the latest compatible Fabric release for a single Modrinth project slug.
    pub async fn resolve_mod(
        &self,
        slug: &str,
        purpose: &str,
        mc_version: &str,
    ) -> ResolvedMod {
        let mut out = ResolvedMod::pending(slug, purpose);
        let loaders = serde_json::to_string(&["fabric"]).unwrap_or_else(|_| "[\"fabric\"]".into());
        let game_versions =
            serde_json::to_string(&[mc_version]).unwrap_or_else(|_| format!("[\"{mc_version}\"]"));
        let url = format!("{MODRINTH_API_BASE}/project/{slug}/version");

        let resp = match self
            .http
            .get(&url)
            .query(&[
                ("loaders", loaders.as_str()),
                ("game_versions", game_versions.as_str()),
            ])
            .send()
            .await
        {
            Ok(r) => r,
            Err(e) => {
                out.status = ModStatus::Error;
                out.message = Some(format!("Network error: {e}"));
                return out;
            }
        };

        if !resp.status().is_success() {
            out.status = ModStatus::Error;
            out.message = Some(format!("Modrinth returned HTTP {}", resp.status()));
            return out;
        }

        let versions: Vec<ModrinthVersion> = match resp.json().await {
            Ok(v) => v,
            Err(e) => {
                out.status = ModStatus::Error;
                out.message = Some(format!("Failed to parse Modrinth response: {e}"));
                return out;
            }
        };

        let Some(latest) = versions.into_iter().next() else {
            out.status = ModStatus::Incompatible;
            out.message = Some(format!("No Fabric build found for MC {mc_version}"));
            return out;
        };

        let Some(file) = latest
            .files
            .iter()
            .find(|f| f.primary)
            .or_else(|| latest.files.first())
        else {
            out.status = ModStatus::Error;
            out.message = Some("Modrinth version entry had no downloadable files".to_string());
            return out;
        };

        out.status = ModStatus::Resolved;
        out.project_id = Some(latest.project_id);
        out.version_id = Some(latest.id);
        out.version_number = Some(latest.version_number);
        out.file_name = Some(file.filename.clone());
        out.download_url = Some(file.url.clone());
        out.sha1 = file.hashes.get("sha1").map(|s| s.to_ascii_lowercase());
        out.sha512 = file.hashes.get("sha512").map(|s| s.to_ascii_lowercase());
        out.size_bytes = Some(file.size);
        out.message = Some("Pinned SHA checksums ready".to_string());
        out
    }

    /// Resolves all 6 curated optimization mods for the given Minecraft version.
    pub async fn resolve_curated_stack(&self, mc_version: &str) -> Vec<ResolvedMod> {
        let mut results = Vec::with_capacity(CURATED_OPTIMIZATION_MOD_SLUGS.len());
        for (slug, purpose) in CURATED_OPTIMIZATION_MOD_SLUGS {
            results.push(self.resolve_mod(slug, purpose, mc_version).await);
        }
        results
    }

    /// Downloads (or loads from global SHA cache), verifies SHA-1 & SHA-512 hashes,
    /// and writes a resolved mod jar into `<game_dir>/mods/<file_name>`.
    pub async fn download_and_verify_mod(
        &self,
        paths: &LeptonPaths,
        game_dir: &Path,
        mod_entry: &mut ResolvedMod,
    ) -> Result<()> {
        let url = mod_entry
            .download_url
            .clone()
            .ok_or_else(|| LeptonError::Modrinth(format!("Missing download URL for {}", mod_entry.slug)))?;
        let file_name = mod_entry
            .file_name
            .clone()
            .ok_or_else(|| LeptonError::Modrinth(format!("Missing file name for {}", mod_entry.slug)))?;

        let cache_key = mod_entry
            .sha512
            .as_deref()
            .map(|h| ("sha512", h))
            .or_else(|| mod_entry.sha1.as_deref().map(|h| ("sha1", h)));

        let bytes = if let Some((algo, hash)) = cache_key {
            let cache_path = paths.cached_artifact_path(algo, hash);
            if cache_path.exists() {
                let cached = fs::read(&cache_path)?;
                if verify_hashes(&cached, mod_entry.sha1.as_deref(), mod_entry.sha512.as_deref(), &file_name).is_ok() {
                    cached
                } else {
                    self.fetch_and_cache(&url, &cache_path, mod_entry, &file_name).await?
                }
            } else {
                self.fetch_and_cache(&url, &cache_path, mod_entry, &file_name).await?
            }
        } else {
            let resp = self
                .http
                .get(&url)
                .send()
                .await
                .map_err(|e| LeptonError::Http(e.to_string()))?;
            if !resp.status().is_success() {
                return Err(LeptonError::Modrinth(format!(
                    "Download failed ({}) for {}",
                    resp.status(),
                    mod_entry.slug
                )));
            }
            resp.bytes()
                .await
                .map_err(|e| LeptonError::Http(e.to_string()))?
                .to_vec()
        };

        verify_hashes(
            &bytes,
            mod_entry.sha1.as_deref(),
            mod_entry.sha512.as_deref(),
            &file_name,
        )?;

        let mods_dir = game_dir.join("mods");
        fs::create_dir_all(&mods_dir)?;
        fs::write(mods_dir.join(&file_name), &bytes)?;

        mod_entry.status = ModStatus::Verified;
        mod_entry.message = Some("Verified & cached".to_string());
        Ok(())
    }

    async fn fetch_and_cache(
        &self,
        url: &str,
        cache_path: &Path,
        mod_entry: &ResolvedMod,
        file_name: &str,
    ) -> Result<Vec<u8>> {
        let resp = self
            .http
            .get(url)
            .send()
            .await
            .map_err(|e| LeptonError::Http(e.to_string()))?;
        if !resp.status().is_success() {
            return Err(LeptonError::Modrinth(format!(
                "Download failed ({}) for {}",
                resp.status(),
                mod_entry.slug
            )));
        }
        let bytes = resp
            .bytes()
            .await
            .map_err(|e| LeptonError::Http(e.to_string()))?
            .to_vec();
        verify_hashes(
            &bytes,
            mod_entry.sha1.as_deref(),
            mod_entry.sha512.as_deref(),
            file_name,
        )?;
        LeptonPaths::ensure_parent(cache_path)?;
        fs::write(cache_path, &bytes)?;
        Ok(bytes)
    }

    /// Resolves and downloads the entire curated optimization stack into `game_dir/mods`.
    pub async fn sync_curated_stack(
        &self,
        paths: &LeptonPaths,
        game_dir: &Path,
        mc_version: &str,
    ) -> Vec<ResolvedMod> {
        let mut mods = self.resolve_curated_stack(mc_version).await;
        for m in &mut mods {
            if m.status == ModStatus::Resolved {
                if let Err(err) = self.download_and_verify_mod(paths, game_dir, m).await {
                    m.status = ModStatus::Error;
                    m.message = Some(err.to_string());
                }
            }
        }
        mods
    }
}

/// Verifies SHA-1 and/or SHA-512 checksums against pinned Modrinth metadata.
pub fn verify_hashes(
    bytes: &[u8],
    expected_sha1: Option<&str>,
    expected_sha512: Option<&str>,
    artifact: &str,
) -> Result<()> {
    if let Some(expected) = expected_sha1 {
        let mut h = Sha1::new();
        h.update(bytes);
        let actual = hex::encode(h.finalize());
        if actual != expected.to_ascii_lowercase() {
            return Err(LeptonError::HashMismatch {
                artifact: artifact.to_string(),
                expected: expected.to_string(),
                actual,
            });
        }
    }
    if let Some(expected) = expected_sha512 {
        let mut h = Sha512::new();
        h.update(bytes);
        let actual = hex::encode(h.finalize());
        if actual != expected.to_ascii_lowercase() {
            return Err(LeptonError::HashMismatch {
                artifact: artifact.to_string(),
                expected: expected.to_string(),
                actual,
            });
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curated_stack_contains_all_six_required_mods() {
        let slugs: Vec<&str> = CURATED_OPTIMIZATION_MOD_SLUGS
            .iter()
            .map(|(s, _)| *s)
            .collect();
        for required in [
            "sodium",
            "lithium",
            "ferrite-core",
            "modernfix",
            "immediatelyfast",
            "entityculling",
        ] {
            assert!(slugs.contains(&required), "missing curated mod {required}");
        }
    }

    #[test]
    fn hash_verification_catches_mismatch() {
        let data = b"lepton-test-bytes";
        let err = verify_hashes(data, Some("deadbeef"), None, "test.jar").unwrap_err();
        assert!(matches!(err, LeptonError::HashMismatch { .. }));
    }
}
