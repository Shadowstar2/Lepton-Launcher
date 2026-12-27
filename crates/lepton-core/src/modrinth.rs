use lepton_abi::{
    InstalledModEntry, LeptonError, ModLoader, ModSearchHit, ModStatus, ResolvedMod, Result,
    CURATED_OPTIMIZATION_MOD_SLUGS,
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

/// Client for searching, resolving, verifying, and hard-link caching Fabric mods via Modrinth.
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

#[derive(Debug, Deserialize)]
struct SearchResponse {
    hits: Vec<RawSearchHit>,
}

#[derive(Debug, Deserialize)]
struct RawSearchHit {
    project_id: String,
    slug: String,
    title: String,
    description: String,
    author: String,
    downloads: u64,
    #[serde(default)]
    categories: Vec<String>,
    #[serde(default)]
    icon_url: Option<String>,
}

impl ModrinthClient {
    pub fn new(http: Client) -> Self {
        Self { http }
    }

    /// Searches Modrinth projects filtered to the active instance's Minecraft version and loader.
    pub async fn search_mods(
        &self,
        query: &str,
        mc_version: &str,
        loader: ModLoader,
        limit: usize,
    ) -> Result<Vec<ModSearchHit>> {
        let mut facets: Vec<Vec<String>> = vec![
            vec!["project_type:mod".to_string()],
            vec![format!("versions:{mc_version}")],
        ];
        if let Some(loader_tag) = loader.modrinth_loader_tag() {
            facets.push(vec![format!("categories:{loader_tag}")]);
        }
        let facets_json = serde_json::to_string(&facets)?;
        let limit_str = limit.clamp(1, 50).to_string();

        let index = if query.trim().is_empty() {
            "downloads"
        } else {
            "relevance"
        };

        let resp = self
            .http
            .get(format!("{MODRINTH_API_BASE}/search"))
            .query(&[
                ("query", query.trim()),
                ("facets", facets_json.as_str()),
                ("limit", limit_str.as_str()),
                ("index", index),
            ])
            .send()
            .await
            .map_err(|e| LeptonError::Http(e.to_string()))?;

        if !resp.status().is_success() {
            return Err(LeptonError::Modrinth(format!(
                "Modrinth search failed (HTTP {})",
                resp.status()
            )));
        }

        let body: SearchResponse = resp
            .json()
            .await
            .map_err(|e| LeptonError::Http(e.to_string()))?;

        Ok(body
            .hits
            .into_iter()
            .map(|h| ModSearchHit {
                project_id: h.project_id,
                slug: h.slug,
                title: h.title,
                description: h.description,
                author: h.author,
                downloads: h.downloads,
                categories: h.categories,
                icon_url: h.icon_url,
            })
            .collect())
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

    /// Resolves and installs a single project from Modrinth into `game_dir/mods` using the
    /// SHA-addressed global hard-link cache.
    pub async fn install_project(
        &self,
        paths: &LeptonPaths,
        game_dir: &Path,
        slug_or_id: &str,
        purpose: &str,
        mc_version: &str,
    ) -> Result<ResolvedMod> {
        let mut entry = self.resolve_mod(slug_or_id, purpose, mc_version).await;
        if entry.status != ModStatus::Resolved {
            return Err(LeptonError::Modrinth(
                entry
                    .message
                    .unwrap_or_else(|| format!("No compatible release found for {slug_or_id}")),
            ));
        }
        self.download_and_verify_mod(paths, game_dir, &mut entry)
            .await?;
        Ok(entry)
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
    /// and installs into `<game_dir>/mods/<file_name>` via `std::fs::hard_link` (with copy fallback).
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

        let mods_dir = game_dir.join("mods");
        fs::create_dir_all(&mods_dir)?;
        let dest_path = mods_dir.join(&file_name);

        let cache_key = mod_entry
            .sha512
            .as_deref()
            .map(|h| ("sha512", h))
            .or_else(|| mod_entry.sha1.as_deref().map(|h| ("sha1", h)));

        if let Some((algo, hash)) = cache_key {
            let cache_path = paths.cached_artifact_path(algo, hash);
            let cache_valid = if cache_path.exists() {
                fs::read(&cache_path)
                    .ok()
                    .is_some_and(|b| {
                        verify_hashes(&b, mod_entry.sha1.as_deref(), mod_entry.sha512.as_deref(), &file_name)
                            .is_ok()
                    })
            } else {
                false
            };

            if !cache_valid {
                self.fetch_and_cache(&url, &cache_path, mod_entry, &file_name)
                    .await?;
            }

            let hard_linked = install_from_cache_or_copy(&cache_path, &dest_path)?;
            mod_entry.status = ModStatus::Verified;
            mod_entry.enabled = true;
            mod_entry.message = Some(if hard_linked {
                "Verified & hard-linked from cache".to_string()
            } else {
                "Verified & copied from cache".to_string()
            });
            return Ok(());
        }

        // Fallback when Modrinth response omits both SHA-1 and SHA-512 hashes.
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
        let bytes = resp
            .bytes()
            .await
            .map_err(|e| LeptonError::Http(e.to_string()))?
            .to_vec();
        fs::write(&dest_path, &bytes)?;

        mod_entry.status = ModStatus::Verified;
        mod_entry.enabled = true;
        mod_entry.message = Some("Installed".to_string());
        Ok(())
    }

    async fn fetch_and_cache(
        &self,
        url: &str,
        cache_path: &Path,
        mod_entry: &ResolvedMod,
        file_name: &str,
    ) -> Result<()> {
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
        Ok(())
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

/// Links a cached JAR into `dest_path` using `std::fs::hard_link`, falling back to
/// `std::fs::copy` when linking fails (e.g., across filesystems/volumes).
///
/// Returns `Ok(true)` when hard-linked, `Ok(false)` when copied.
pub fn install_from_cache_or_copy(cache_path: &Path, dest_path: &Path) -> Result<bool> {
    LeptonPaths::ensure_parent(dest_path)?;
    if dest_path.exists() {
        fs::remove_file(dest_path)?;
    }
    match fs::hard_link(cache_path, dest_path) {
        Ok(()) => Ok(true),
        Err(_) => {
            fs::copy(cache_path, dest_path)?;
            Ok(false)
        }
    }
}

/// Lists all `.jar` and `.jar.disabled` files inside `<game_dir>/mods`.
pub fn list_installed_mods(game_dir: &Path) -> Result<Vec<InstalledModEntry>> {
    let mods_dir = game_dir.join("mods");
    if !mods_dir.exists() {
        return Ok(Vec::new());
    }

    let mut entries = Vec::new();
    for entry in fs::read_dir(&mods_dir)? {
        let entry = entry?;
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let enabled = if name.ends_with(".jar") {
            true
        } else if name.ends_with(".jar.disabled") {
            false
        } else {
            continue;
        };
        let size_bytes = entry.metadata().map(|m| m.len()).unwrap_or(0);
        entries.push(InstalledModEntry {
            file_name: name.to_string(),
            enabled,
            size_bytes,
            path: path.display().to_string(),
        });
    }

    entries.sort_by_key(|a| a.file_name.to_ascii_lowercase());
    Ok(entries)
}

/// Toggles a mod JAR between enabled (`.jar`) and disabled (`.jar.disabled`).
pub fn toggle_mod_enabled(game_dir: &Path, file_name: &str) -> Result<InstalledModEntry> {
    let mods_dir = game_dir.join("mods");
    let src = mods_dir.join(file_name);
    if !src.exists() {
        return Err(LeptonError::Io(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!("Mod file not found: {file_name}"),
        )));
    }

    let (new_name, new_enabled) = if let Some(base) = file_name.strip_suffix(".disabled") {
        (base.to_string(), true)
    } else if file_name.ends_with(".jar") {
        (format!("{file_name}.disabled"), false)
    } else {
        return Err(LeptonError::Modrinth(format!(
            "Unsupported mod filename for toggle: {file_name}"
        )));
    };

    let dst = mods_dir.join(&new_name);
    fs::rename(&src, &dst)?;
    let size_bytes = fs::metadata(&dst).map(|m| m.len()).unwrap_or(0);
    Ok(InstalledModEntry {
        file_name: new_name,
        enabled: new_enabled,
        size_bytes,
        path: dst.display().to_string(),
    })
}

/// Removes a mod JAR (or `.jar.disabled`) from `<game_dir>/mods`.
pub fn delete_installed_mod(game_dir: &Path, file_name: &str) -> Result<()> {
    let target = game_dir.join("mods").join(file_name);
    if target.exists() {
        fs::remove_file(target)?;
    }
    Ok(())
}

/// Parses a mod JAR filename into a clean display name and optional version string.
///
/// Examples:
/// - `entityculling-fabric-1.12.3-mc1.21.4.jar` -> `("Entity Culling", Some("1.12.3"))`
/// - `sodium-fabric-0.8.15+mc1.21.4.jar` -> `("Sodium", Some("0.8.15"))`
/// - `ferritecore-7.1.1-fabric.jar` -> `("FerriteCore", Some("7.1.1"))`
pub fn parse_mod_display_info(file_name: &str) -> (String, Option<String>) {
    let stem = file_name
        .strip_suffix(".jar.disabled")
        .or_else(|| file_name.strip_suffix(".jar"))
        .unwrap_or(file_name);

    let known_names = [
        ("entityculling", "Entity Culling"),
        ("ferritecore", "FerriteCore"),
        ("ferrite-core", "FerriteCore"),
        ("immediatelyfast", "ImmediatelyFast"),
        ("modernfix", "ModernFix"),
        ("sodium", "Sodium"),
        ("lithium", "Lithium"),
        ("fabric-api", "Fabric API"),
        ("modmenu", "Mod Menu"),
        ("iris", "Iris Shaders"),
        ("indium", "Indium"),
        ("phosphor", "Phosphor"),
        ("starlight", "Starlight"),
    ];

    let lower = stem.to_ascii_lowercase();
    let tokens: Vec<&str> = stem.split(['-', '_']).filter(|t| !t.is_empty()).collect();

    // Extract first clean version-like token (stripping trailing `+mc...`).
    let version = tokens.iter().find_map(|tok| {
        let cleaned = tok.strip_prefix('v').unwrap_or(tok);
        let base = cleaned.split('+').next().unwrap_or(cleaned);
        let starts_digit = base.chars().next().is_some_and(|c| c.is_ascii_digit());
        if starts_digit && base.contains('.') {
            Some(base.to_string())
        } else {
            None
        }
    });

    for (prefix, pretty) in known_names {
        if lower.starts_with(prefix) {
            return (pretty.to_string(), version);
        }
    }

    let mut name_parts = Vec::new();
    for tok in tokens {
        let t_low = tok.to_ascii_lowercase();
        if matches!(
            t_low.as_str(),
            "fabric" | "legacyfabric" | "forge" | "neoforge" | "quilt" | "mc"
        ) || t_low.starts_with("mc1.")
        {
            break;
        }
        let cleaned = tok.strip_prefix('v').unwrap_or(tok);
        if cleaned.chars().next().is_some_and(|c| c.is_ascii_digit()) {
            break;
        }
        let mut chars = tok.chars();
        if let Some(first) = chars.next() {
            name_parts.push(format!("{}{}", first.to_ascii_uppercase(), chars.as_str()));
        }
    }

    let display = if name_parts.is_empty() {
        stem.to_string()
    } else {
        name_parts.join(" ")
    };
    (display, version)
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

    fn unique_temp_dir(label: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "lepton-test-{label}-{}",
            uuid::Uuid::new_v4().simple()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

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

    #[test]
    fn hardlink_install_and_toggle_disabled_roundtrip() {
        let root = unique_temp_dir("hardlink-toggle");
        let cache_file = root.join("cache").join("sodium.jar");
        LeptonPaths::ensure_parent(&cache_file).unwrap();
        fs::write(&cache_file, b"fake-jar-content").unwrap();

        let game_dir = root.join("instance").join(".minecraft");
        let dest = game_dir.join("mods").join("sodium.jar");
        let _used_hardlink = install_from_cache_or_copy(&cache_file, &dest).unwrap();
        assert_eq!(fs::read(&dest).unwrap(), b"fake-jar-content");

        let list = list_installed_mods(&game_dir).unwrap();
        assert_eq!(list.len(), 1);
        assert!(list[0].enabled);

        let disabled = toggle_mod_enabled(&game_dir, "sodium.jar").unwrap();
        assert!(!disabled.enabled);
        assert_eq!(disabled.file_name, "sodium.jar.disabled");

        let reenabled = toggle_mod_enabled(&game_dir, "sodium.jar.disabled").unwrap();
        assert!(reenabled.enabled);
        assert_eq!(reenabled.file_name, "sodium.jar");

        delete_installed_mod(&game_dir, "sodium.jar").unwrap();
        assert!(list_installed_mods(&game_dir).unwrap().is_empty());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn parses_clean_mod_display_names_and_versions() {
        assert_eq!(
            parse_mod_display_info("entityculling-fabric-1.12.3-mc1.21.4.jar"),
            ("Entity Culling".to_string(), Some("1.12.3".to_string()))
        );
        assert_eq!(
            parse_mod_display_info("sodium-fabric-0.8.15+mc1.21.4.jar.disabled"),
            ("Sodium".to_string(), Some("0.8.15".to_string()))
        );
        assert_eq!(
            parse_mod_display_info("lithium-fabric-0.21.4+mc1.21.4.jar"),
            ("Lithium".to_string(), Some("0.21.4".to_string()))
        );
        assert_eq!(
            parse_mod_display_info("ferritecore-7.1.1-fabric.jar"),
            ("FerriteCore".to_string(), Some("7.1.1".to_string()))
        );
    }
}
