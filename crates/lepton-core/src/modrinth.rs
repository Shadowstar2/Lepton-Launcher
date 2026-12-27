use lepton_abi::{
    InstalledModEntry, LeptonError, ModLoader, ModSearchHit, ModStatus, ResolvedMod, Result,
    CURATED_OPTIMIZATION_MOD_SLUGS, LEGACY_FABRIC_API_SLUG,
};
use reqwest::Client;
use serde::Deserialize;
use sha1::{Digest as Sha1Digest, Sha1};
use sha2::Sha512;
use std::collections::{HashMap, HashSet, VecDeque};
use std::fs::{self, File};
use std::io::Read;
use std::path::Path;
use zip::ZipArchive;

use crate::paths::LeptonPaths;

const MODRINTH_API_BASE: &str = "https://api.modrinth.com/v2";
const MODERNFIX_FALLBACK_SLUG: &str = "modernfix-mvus";
const MAX_MOD_ICON_BYTES: u64 = 2 * 1024 * 1024;

/// Extracted display metadata and optional icon bytes from a mod JAR's
/// `fabric.mod.json` (or legacy `mcmod.info` fallback).
#[derive(Debug, Clone, Default)]
pub struct ModJarMetadata {
    pub name: Option<String>,
    pub version: Option<String>,
    pub authors: Vec<String>,
    pub icon_png: Option<Vec<u8>>,
}

/// Returns `true` when an optional optimization-stack mod (currently `modernfix` / `modernfix-mvus`)
/// simply lacks a compatible Modrinth build for the target Minecraft version.
pub fn is_optional_stack_mod_unavailable(entry: &ResolvedMod) -> bool {
    let is_mf = matches!(
        entry.slug.to_ascii_lowercase().as_str(),
        "modernfix" | "modernfix-mvus"
    );
    is_mf && entry.status == ModStatus::Incompatible
}

fn read_zip_bytes_limited(archive: &mut ZipArchive<File>, entry_path: &str, max_bytes: u64) -> Option<Vec<u8>> {
    let clean = entry_path.trim().trim_start_matches('/').trim_start_matches("./");
    if clean.is_empty() {
        return None;
    }
    let file = archive.by_name(clean).ok()?;
    if file.size() > max_bytes {
        return None;
    }
    let mut buf = Vec::with_capacity(file.size().min(65536) as usize);
    file.take(max_bytes).read_to_end(&mut buf).ok()?;
    if buf.is_empty() {
        None
    } else {
        Some(buf)
    }
}

fn read_zip_text(archive: &mut ZipArchive<File>, entry_path: &str) -> Option<String> {
    let bytes = read_zip_bytes_limited(archive, entry_path, 512 * 1024)?;
    String::from_utf8(bytes).ok()
}

fn parse_fabric_mod_json(raw: &str) -> (ModJarMetadata, Option<String>) {
    let Ok(val) = serde_json::from_str::<serde_json::Value>(raw) else {
        return (ModJarMetadata::default(), None);
    };
    let name = val
        .get("name")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let version = val
        .get("version")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.contains("${"))
        .map(str::to_string);
    let authors = val
        .get("authors")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|item| {
                    item.as_str()
                        .or_else(|| item.get("name").and_then(|n| n.as_str()))
                })
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    let icon_path = match val.get("icon") {
        Some(serde_json::Value::String(s)) => {
            let trimmed = s.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_string())
        }
        Some(serde_json::Value::Object(map)) => ["32", "64", "48", "128"]
            .iter()
            .find_map(|k| map.get(*k).and_then(|v| v.as_str()))
            .or_else(|| map.values().find_map(|v| v.as_str()))
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        _ => None,
    };

    (
        ModJarMetadata {
            name,
            version,
            authors,
            icon_png: None,
        },
        icon_path,
    )
}

fn parse_mcmod_info(raw: &str) -> (ModJarMetadata, Option<String>) {
    let Ok(val) = serde_json::from_str::<serde_json::Value>(raw) else {
        return (ModJarMetadata::default(), None);
    };
    let entry = val
        .as_array()
        .and_then(|arr| arr.first())
        .or_else(|| {
            val.get("modList")
                .and_then(|v| v.as_array())
                .and_then(|arr| arr.first())
        });
    let Some(obj) = entry else {
        return (ModJarMetadata::default(), None);
    };
    let name = obj
        .get("name")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let version = obj
        .get("version")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.contains("${"))
        .map(str::to_string);
    let authors = obj
        .get("authorList")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|item| item.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    let icon_path = obj
        .get("logoFile")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    (
        ModJarMetadata {
            name,
            version,
            authors,
            icon_png: None,
        },
        icon_path,
    )
}

/// Reads `fabric.mod.json` (falling back to Legacy `mcmod.info`) and icon PNG bytes
/// from a mod JAR on disk. Returns default empty metadata if unreadable.
pub fn read_mod_jar_metadata(jar_path: &Path) -> ModJarMetadata {
    let Ok(file) = File::open(jar_path) else {
        return ModJarMetadata::default();
    };
    let Ok(mut archive) = ZipArchive::new(file) else {
        return ModJarMetadata::default();
    };

    if let Some(raw) = read_zip_text(&mut archive, "fabric.mod.json") {
        let (mut meta, icon_path) = parse_fabric_mod_json(&raw);
        if let Some(ref p) = icon_path {
            meta.icon_png = read_zip_bytes_limited(&mut archive, p, MAX_MOD_ICON_BYTES);
        }
        return meta;
    }

    if let Some(raw) = read_zip_text(&mut archive, "mcmod.info") {
        let (mut meta, icon_path) = parse_mcmod_info(&raw);
        if let Some(ref p) = icon_path {
            meta.icon_png = read_zip_bytes_limited(&mut archive, p, MAX_MOD_ICON_BYTES);
        }
        return meta;
    }

    ModJarMetadata::default()
}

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
    #[serde(default)]
    dependencies: Vec<ModrinthDependency>,
}

#[derive(Debug, Clone, Deserialize)]
struct ModrinthDependency {
    #[serde(default)]
    project_id: Option<String>,
    #[serde(default)]
    dependency_type: String,
}

#[derive(Debug, Deserialize)]
struct ModrinthProjectSummary {
    slug: String,
    title: String,
}

/// Result of installing a primary mod together with any missing required dependencies.
#[derive(Debug, Clone)]
pub struct InstallOutcome {
    pub primary: ResolvedMod,
    pub installed_dependencies: Vec<ResolvedMod>,
}

/// Result of installing a shaderpack (and optionally auto-installing Iris Shaders).
#[derive(Debug, Clone)]
pub struct ShaderInstallOutcome {
    pub shader: ResolvedMod,
    pub installed_iris: Option<InstallOutcome>,
}

/// Returns `true` when `mc_version` supports modern Iris Shaders on Fabric (`>= 1.16.5`).
pub fn supports_iris(mc_version: &str) -> bool {
    let mut parts = mc_version.trim().split('.');
    let Some(major) = parts.next().and_then(|p| p.parse::<u32>().ok()) else {
        return false;
    };
    let minor = parts
        .next()
        .and_then(|p| {
            let digits: String = p.chars().take_while(|c| c.is_ascii_digit()).collect();
            digits.parse::<u32>().ok()
        })
        .unwrap_or(0);
    let patch = parts
        .next()
        .and_then(|p| {
            let digits: String = p.chars().take_while(|c| c.is_ascii_digit()).collect();
            digits.parse::<u32>().ok()
        })
        .unwrap_or(0);

    if major > 1 {
        return true;
    }
    if major == 1 && minor > 16 {
        return true;
    }
    major == 1 && minor == 16 && patch >= 5
}

/// Returns the curated optimization stack tailored to the target loader:
/// - `Fabric`: 7 mods including `fabric-api`.
/// - `LegacyFabric`: swaps `fabric-api` for `legacy-fabric-api`.
/// - `Vanilla`: empty list.
pub fn curated_stack_for_loader(loader: ModLoader) -> Vec<(&'static str, &'static str)> {
    match loader {
        ModLoader::Vanilla => Vec::new(),
        ModLoader::Fabric => CURATED_OPTIMIZATION_MOD_SLUGS.to_vec(),
        ModLoader::LegacyFabric => CURATED_OPTIMIZATION_MOD_SLUGS
            .iter()
            .map(|(slug, purpose)| {
                if *slug == "fabric-api" {
                    (LEGACY_FABRIC_API_SLUG, "Core Legacy Fabric API hooks & compatibility")
                } else {
                    (*slug, *purpose)
                }
            })
            .collect(),
    }
}

/// Pure helper selecting missing required dependency project IDs while guarding against cycles.
pub fn collect_missing_required_deps(
    dep_project_ids: &[String],
    already_installed: &HashSet<String>,
    visited: &mut HashSet<String>,
) -> Vec<String> {
    let mut to_install = Vec::new();
    for id in dep_project_ids {
        if already_installed.contains(id) {
            continue;
        }
        if visited.insert(id.clone()) {
            to_install.push(id.clone());
        }
    }
    to_install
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
    ///
    /// Includes both `project_type:mod` and `project_type:plugin` (OR-ed within the facet) so
    /// hybrid projects like Simple Voice Chat (`9eGKb6K1`) that publish Fabric JARs are found
    /// and installable cleanly.
    pub async fn search_mods(
        &self,
        query: &str,
        mc_version: &str,
        loader: ModLoader,
        limit: usize,
    ) -> Result<Vec<ModSearchHit>> {
        let mut facets: Vec<Vec<String>> = vec![
            vec![
                "project_type:mod".to_string(),
                "project_type:plugin".to_string(),
            ],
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

    /// Searches Modrinth resource packs (`project_type:resourcepack`) compatible with `mc_version`.
    pub async fn search_resource_packs(
        &self,
        query: &str,
        mc_version: &str,
        limit: usize,
    ) -> Result<Vec<ModSearchHit>> {
        let facets = vec![
            vec!["project_type:resourcepack".to_string()],
            vec![format!("versions:{mc_version}")],
        ];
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
                "Modrinth resource pack search failed (HTTP {})",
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

    /// Downloads & SHA-verifies a resource pack `.zip` into the global cache and hard-links it
    /// into `<game_dir>/resourcepacks/` (with copy fallback across filesystems).
    pub async fn install_resource_pack(
        &self,
        paths: &LeptonPaths,
        game_dir: &Path,
        slug_or_id: &str,
        title: &str,
        mc_version: &str,
    ) -> Result<ResolvedMod> {
        let mut pack = self.resolve_shader(slug_or_id, title, mc_version).await?;
        let url = pack
            .download_url
            .clone()
            .ok_or_else(|| LeptonError::Modrinth(format!("Missing download URL for {slug_or_id}")))?;
        let file_name = pack
            .file_name
            .clone()
            .ok_or_else(|| LeptonError::Modrinth(format!("Missing filename for {slug_or_id}")))?;

        let rp_dir = game_dir.join("resourcepacks");
        fs::create_dir_all(&rp_dir)?;
        let dest_path = rp_dir.join(&file_name);

        let cache_key = pack
            .sha512
            .as_deref()
            .map(|h| ("sha512", h))
            .or_else(|| pack.sha1.as_deref().map(|h| ("sha1", h)));

        if let Some((algo, hash)) = cache_key {
            let cache_path = paths.cached_artifact_path(algo, hash);
            let cache_valid = if cache_path.exists() {
                fs::read(&cache_path).ok().is_some_and(|b| {
                    verify_hashes(&b, pack.sha1.as_deref(), pack.sha512.as_deref(), &file_name)
                        .is_ok()
                })
            } else {
                false
            };
            if !cache_valid {
                self.fetch_and_cache(&url, &cache_path, &pack, &file_name)
                    .await?;
            }
            let hard_linked = install_from_cache_or_copy(&cache_path, &dest_path)?;
            pack.status = ModStatus::Verified;
            pack.enabled = true;
            pack.message = Some(if hard_linked {
                "Verified & hard-linked from cache".to_string()
            } else {
                "Verified & copied from cache".to_string()
            });
        } else {
            let resp = self
                .http
                .get(&url)
                .send()
                .await
                .map_err(|e| LeptonError::Http(e.to_string()))?;
            if !resp.status().is_success() {
                return Err(LeptonError::Modrinth(format!(
                    "Resource pack download failed ({}) for {slug_or_id}",
                    resp.status()
                )));
            }
            let bytes = resp
                .bytes()
                .await
                .map_err(|e| LeptonError::Http(e.to_string()))?
                .to_vec();
            fs::write(&dest_path, &bytes)?;
            pack.status = ModStatus::Verified;
            pack.enabled = true;
            pack.message = Some("Installed".to_string());
        }

        Ok(pack)
    }

    /// Searches Modrinth shaderpacks (`project_type:shader`) compatible with `mc_version`.
    pub async fn search_shaders(
        &self,
        query: &str,
        mc_version: &str,
        limit: usize,
    ) -> Result<Vec<ModSearchHit>> {
        let facets = vec![
            vec!["project_type:shader".to_string()],
            vec![format!("versions:{mc_version}")],
        ];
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
                "Modrinth shader search failed (HTTP {})",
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

    /// Resolves the latest compatible shaderpack `.zip` release for `mc_version`.
    pub async fn resolve_shader(
        &self,
        slug_or_id: &str,
        title: &str,
        mc_version: &str,
    ) -> Result<ResolvedMod> {
        let mut out = ResolvedMod::pending(slug_or_id, title);
        let game_versions =
            serde_json::to_string(&[mc_version]).unwrap_or_else(|_| format!("[\"{mc_version}\"]"));
        let url = format!("{MODRINTH_API_BASE}/project/{slug_or_id}/version");

        let resp = self
            .http
            .get(&url)
            .query(&[("game_versions", game_versions.as_str())])
            .send()
            .await
            .map_err(|e| LeptonError::Http(e.to_string()))?;

        if !resp.status().is_success() {
            return Err(LeptonError::Modrinth(format!(
                "Modrinth shader version query returned HTTP {}",
                resp.status()
            )));
        }

        let versions: Vec<ModrinthVersion> = resp
            .json()
            .await
            .map_err(|e| LeptonError::Http(e.to_string()))?;

        let Some(latest) = versions.into_iter().next() else {
            return Err(LeptonError::Modrinth(format!(
                "No shaderpack build found for MC {mc_version}"
            )));
        };

        let Some(file) = latest
            .files
            .iter()
            .find(|f| f.primary)
            .or_else(|| latest.files.first())
        else {
            return Err(LeptonError::Modrinth(
                "Modrinth shader entry had no downloadable files".to_string(),
            ));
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
        Ok(out)
    }

    /// Downloads & SHA-verifies a shaderpack into the global cache, hard-links it into
    /// `<game_dir>/shaderpacks/`, and auto-installs `iris` (with deps) on modern Fabric instances.
    pub async fn install_shader(
        &self,
        paths: &LeptonPaths,
        game_dir: &Path,
        slug_or_id: &str,
        title: &str,
        mc_version: &str,
        loader: ModLoader,
    ) -> Result<ShaderInstallOutcome> {
        let mut shader = self.resolve_shader(slug_or_id, title, mc_version).await?;
        let url = shader
            .download_url
            .clone()
            .ok_or_else(|| LeptonError::Modrinth(format!("Missing download URL for {slug_or_id}")))?;
        let file_name = shader
            .file_name
            .clone()
            .ok_or_else(|| LeptonError::Modrinth(format!("Missing filename for {slug_or_id}")))?;

        let shader_dir = game_dir.join("shaderpacks");
        fs::create_dir_all(&shader_dir)?;
        let dest_path = shader_dir.join(&file_name);

        let cache_key = shader
            .sha512
            .as_deref()
            .map(|h| ("sha512", h))
            .or_else(|| shader.sha1.as_deref().map(|h| ("sha1", h)));

        if let Some((algo, hash)) = cache_key {
            let cache_path = paths.cached_artifact_path(algo, hash);
            let cache_valid = if cache_path.exists() {
                fs::read(&cache_path).ok().is_some_and(|b| {
                    verify_hashes(&b, shader.sha1.as_deref(), shader.sha512.as_deref(), &file_name)
                        .is_ok()
                })
            } else {
                false
            };
            if !cache_valid {
                self.fetch_and_cache(&url, &cache_path, &shader, &file_name)
                    .await?;
            }
            let hard_linked = install_from_cache_or_copy(&cache_path, &dest_path)?;
            shader.status = ModStatus::Verified;
            shader.enabled = true;
            shader.message = Some(if hard_linked {
                "Verified & hard-linked from cache".to_string()
            } else {
                "Verified & copied from cache".to_string()
            });
        } else {
            let resp = self
                .http
                .get(&url)
                .send()
                .await
                .map_err(|e| LeptonError::Http(e.to_string()))?;
            if !resp.status().is_success() {
                return Err(LeptonError::Modrinth(format!(
                    "Shader download failed ({}) for {slug_or_id}",
                    resp.status()
                )));
            }
            let bytes = resp
                .bytes()
                .await
                .map_err(|e| LeptonError::Http(e.to_string()))?
                .to_vec();
            fs::write(&dest_path, &bytes)?;
            shader.status = ModStatus::Verified;
            shader.enabled = true;
            shader.message = Some("Installed".to_string());
        }

        // On modern Fabric (>= 1.16.5), auto-install Iris Shaders if not already present.
        let mut installed_iris = None;
        if loader == ModLoader::Fabric && supports_iris(mc_version) {
            let has_iris = list_installed_mods(game_dir)
                .unwrap_or_default()
                .iter()
                .any(|m| m.file_name.to_ascii_lowercase().contains("iris"));
            if !has_iris {
                let known = HashSet::new();
                if let Ok(outcome) = self
                    .install_project_with_deps(
                        paths,
                        game_dir,
                        "iris",
                        "Iris Shaders",
                        mc_version,
                        &known,
                    )
                    .await
                {
                    installed_iris = Some(outcome);
                }
            }
        }

        Ok(ShaderInstallOutcome {
            shader,
            installed_iris,
        })
    }

    /// Resolves the latest compatible Fabric release for a single Modrinth project slug.
    pub async fn resolve_mod(
        &self,
        slug: &str,
        purpose: &str,
        mc_version: &str,
    ) -> ResolvedMod {
        self.resolve_mod_with_deps(slug, purpose, mc_version)
            .await
            .0
    }

    /// Resolves the latest compatible Fabric release along with required dependency `project_id`s.
    pub async fn resolve_mod_with_deps(
        &self,
        slug_or_id: &str,
        purpose: &str,
        mc_version: &str,
    ) -> (ResolvedMod, Vec<String>) {
        let mut out = ResolvedMod::pending(slug_or_id, purpose);
        let loaders = serde_json::to_string(&["fabric"]).unwrap_or_else(|_| "[\"fabric\"]".into());
        let game_versions =
            serde_json::to_string(&[mc_version]).unwrap_or_else(|_| format!("[\"{mc_version}\"]"));
        let url = format!("{MODRINTH_API_BASE}/project/{slug_or_id}/version");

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
                return (out, Vec::new());
            }
        };

        if !resp.status().is_success() {
            let status = resp.status();
            let body = resp.text().await.unwrap_or_default();
            let snippet = body.trim();
            out.status = ModStatus::Error;
            out.message = Some(if snippet.is_empty() {
                format!("Modrinth returned HTTP {status} for {slug_or_id} (MC {mc_version})")
            } else {
                format!("Modrinth HTTP {status} for {slug_or_id}: {snippet}")
            });
            return (out, Vec::new());
        }

        let versions: Vec<ModrinthVersion> = match resp.json().await {
            Ok(v) => v,
            Err(e) => {
                out.status = ModStatus::Error;
                out.message = Some(format!("Failed to parse Modrinth response: {e}"));
                return (out, Vec::new());
            }
        };

        let Some(latest) = versions.into_iter().next() else {
            out.status = ModStatus::Incompatible;
            out.message = Some(format!(
                "Modrinth returned 0 compatible Fabric builds for '{slug_or_id}' on MC {mc_version}"
            ));
            return (out, Vec::new());
        };

        let required_deps: Vec<String> = latest
            .dependencies
            .into_iter()
            .filter(|d| d.dependency_type.eq_ignore_ascii_case("required"))
            .filter_map(|d| d.project_id)
            .filter(|id| !id.trim().is_empty())
            .collect();

        let Some(file) = latest
            .files
            .iter()
            .find(|f| f.primary)
            .or_else(|| latest.files.first())
        else {
            out.status = ModStatus::Error;
            out.message = Some("Modrinth version entry had no downloadable files".to_string());
            return (out, Vec::new());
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
        (out, required_deps)
    }

    async fn fetch_project_identity(&self, project_id: &str) -> (String, String) {
        let url = format!("{MODRINTH_API_BASE}/project/{project_id}");
        if let Ok(resp) = self.http.get(&url).send().await {
            if resp.status().is_success() {
                if let Ok(meta) = resp.json::<ModrinthProjectSummary>().await {
                    return (meta.slug, meta.title);
                }
            }
        }
        (project_id.to_string(), project_id.to_string())
    }

    /// Resolves and installs a single project from Modrinth into `game_dir/mods` using the
    /// SHA-addressed global hard-link cache, including missing required dependencies.
    pub async fn install_project(
        &self,
        paths: &LeptonPaths,
        game_dir: &Path,
        slug_or_id: &str,
        purpose: &str,
        mc_version: &str,
    ) -> Result<ResolvedMod> {
        let known = HashSet::new();
        Ok(self
            .install_project_with_deps(paths, game_dir, slug_or_id, purpose, mc_version, &known)
            .await?
            .primary)
    }

    /// Installs a project and recursively (iteratively with cycle protection) installs any
    /// missing `required` Modrinth dependencies from the global hard-link cache.
    pub async fn install_project_with_deps(
        &self,
        paths: &LeptonPaths,
        game_dir: &Path,
        slug_or_id: &str,
        purpose: &str,
        mc_version: &str,
        known_installed_ids: &HashSet<String>,
    ) -> Result<InstallOutcome> {
        let (mut primary, initial_deps) = self
            .resolve_mod_with_deps(slug_or_id, purpose, mc_version)
            .await;
        if primary.status != ModStatus::Resolved {
            return Err(LeptonError::Modrinth(
                primary
                    .message
                    .unwrap_or_else(|| format!("No compatible release found for {slug_or_id}")),
            ));
        }

        self.download_and_verify_mod(paths, game_dir, &mut primary)
            .await?;

        let mut visited: HashSet<String> = HashSet::new();
        if let Some(ref pid) = primary.project_id {
            visited.insert(pid.clone());
        }
        visited.insert(primary.slug.clone());

        let existing_files: Vec<String> = list_installed_mods(game_dir)
            .unwrap_or_default()
            .into_iter()
            .map(|e| e.file_name.to_ascii_lowercase())
            .collect();

        let mut queue: VecDeque<String> =
            collect_missing_required_deps(&initial_deps, known_installed_ids, &mut visited)
                .into_iter()
                .collect();
        let mut installed_dependencies = Vec::new();

        while let Some(dep_id) = queue.pop_front() {
            let (dep_slug, dep_title) = self.fetch_project_identity(&dep_id).await;
            let dep_slug_low = dep_slug.to_ascii_lowercase();
            if existing_files.iter().any(|f| f.contains(&dep_slug_low)) {
                visited.insert(dep_slug);
                continue;
            }
            if !visited.insert(dep_slug.clone()) && dep_slug != dep_id {
                continue;
            }

            let (mut dep_entry, nested_deps) = self
                .resolve_mod_with_deps(&dep_slug, &dep_title, mc_version)
                .await;
            if dep_entry.status == ModStatus::Resolved {
                if self
                    .download_and_verify_mod(paths, game_dir, &mut dep_entry)
                    .await
                    .is_ok()
                {
                    if let Some(ref pid) = dep_entry.project_id {
                        visited.insert(pid.clone());
                    }
                    installed_dependencies.push(dep_entry);
                    for next_id in
                        collect_missing_required_deps(&nested_deps, known_installed_ids, &mut visited)
                    {
                        queue.push_back(next_id);
                    }
                }
            }
        }

        Ok(InstallOutcome {
            primary,
            installed_dependencies,
        })
    }

    /// Resolves the curated optimization stack for `mc_version`, routing `fabric-api` vs `legacy-fabric-api`.
    pub async fn resolve_curated_stack(&self, mc_version: &str) -> Vec<ResolvedMod> {
        let loader = ModLoader::recommended_for_mc_version(mc_version);
        self.resolve_curated_stack_for(mc_version, loader)
            .await
            .0
    }

    /// Resolves the curated optimization stack for an explicit loader along with required dep IDs.
    pub async fn resolve_curated_stack_for(
        &self,
        mc_version: &str,
        loader: ModLoader,
    ) -> (Vec<ResolvedMod>, Vec<String>) {
        let stack = curated_stack_for_loader(loader);
        let mut results = Vec::with_capacity(stack.len());
        let mut required_dep_ids = Vec::new();
        for (slug, purpose) in stack {
            let (mut entry, mut deps) = self.resolve_mod_with_deps(slug, purpose, mc_version).await;
            if slug.eq_ignore_ascii_case("modernfix") && entry.status == ModStatus::Incompatible {
                let (fallback_entry, fallback_deps) = self
                    .resolve_mod_with_deps(MODERNFIX_FALLBACK_SLUG, purpose, mc_version)
                    .await;
                if fallback_entry.status == ModStatus::Resolved {
                    entry = fallback_entry;
                    deps = fallback_deps;
                }
            }
            results.push(entry);
            required_dep_ids.extend(deps);
        }
        (results, required_dep_ids)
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
            .map_err(|e| LeptonError::Http(format!("{url}: {e}")))?;
        if !resp.status().is_success() {
            return Err(LeptonError::Modrinth(format!(
                "Modrinth download failed (HTTP {}) for {} ({url})",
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

    /// Resolves and downloads the entire curated optimization stack into `game_dir/mods`,
    /// auto-detecting `fabric-api` vs `legacy-fabric-api` from `mc_version`.
    pub async fn sync_curated_stack(
        &self,
        paths: &LeptonPaths,
        game_dir: &Path,
        mc_version: &str,
    ) -> Vec<ResolvedMod> {
        let loader = ModLoader::recommended_for_mc_version(mc_version);
        self.sync_curated_stack_for(paths, game_dir, mc_version, loader)
            .await
    }

    /// Resolves, verifies, and hard-link installs the curated optimization stack for `loader`
    /// plus any missing required dependencies declared in Modrinth version metadata.
    pub async fn sync_curated_stack_for(
        &self,
        paths: &LeptonPaths,
        game_dir: &Path,
        mc_version: &str,
        loader: ModLoader,
    ) -> Vec<ResolvedMod> {
        let (mut mods, pending_deps) = self.resolve_curated_stack_for(mc_version, loader).await;
        let mut installed_ids: HashSet<String> = HashSet::new();

        for m in &mut mods {
            if m.status == ModStatus::Resolved {
                match self.download_and_verify_mod(paths, game_dir, m).await {
                    Ok(()) => {
                        if let Some(ref pid) = m.project_id {
                            installed_ids.insert(pid.clone());
                        }
                        installed_ids.insert(m.slug.clone());
                    }
                    Err(err) => {
                        m.status = ModStatus::Error;
                        m.message = Some(err.to_string());
                    }
                }
            }
        }

        // Resolve & install any additional required dependencies not already in the stack.
        let mut visited = installed_ids.clone();
        let mut queue: VecDeque<String> =
            collect_missing_required_deps(&pending_deps, &installed_ids, &mut visited)
                .into_iter()
                .collect();

        while let Some(dep_id) = queue.pop_front() {
            let (dep_slug, dep_title) = self.fetch_project_identity(&dep_id).await;
            if installed_ids.contains(&dep_slug) {
                continue;
            }
            visited.insert(dep_slug.clone());
            let (mut dep_entry, nested) = self
                .resolve_mod_with_deps(&dep_slug, &dep_title, mc_version)
                .await;
            if dep_entry.status == ModStatus::Resolved
                && self
                    .download_and_verify_mod(paths, game_dir, &mut dep_entry)
                    .await
                    .is_ok()
            {
                if let Some(ref pid) = dep_entry.project_id {
                    installed_ids.insert(pid.clone());
                    visited.insert(pid.clone());
                }
                installed_ids.insert(dep_entry.slug.clone());
                mods.push(dep_entry);
                for next in collect_missing_required_deps(&nested, &installed_ids, &mut visited) {
                    queue.push_back(next);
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

/// Normalizes a slug, title, or filename for fuzzy matching (strips `-`, `_`, spaces, `.`, `+`,
/// and folds possessive `xaeros` -> `xaero` so `Xaeros_Minimap` / `XaeroWorldMap` match cleanly).
fn normalize_match_token(raw: &str) -> String {
    let alnum: String = raw
        .to_ascii_lowercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect();
    alnum.replace("xaeros", "xaero")
}

/// Returns `true` when an installed filename corresponds to a Modrinth slug/title.
pub fn filename_matches_slug(file_name: &str, slug: &str) -> bool {
    let norm_file = normalize_match_token(file_name);
    let norm_slug = normalize_match_token(slug);
    !norm_slug.is_empty() && norm_file.contains(&norm_slug)
}

/// Matches a Modrinth search hit against installed disk files:
/// 1. Exact `project_id` match against persisted `instance.mods` manifest.
/// 2. Exact `slug` match against persisted `instance.mods` manifest.
/// 3. Normalized substring match against `slug` or `title` (handles underscores/hyphens/spaces
///    and Xaero's `Xaeros_Minimap_...` / `XaerosWorldMap_...` JAR filenames).
pub fn match_installed_file<'a>(
    installed: &'a [InstalledModEntry],
    tracked_mods: &[ResolvedMod],
    project_id: &str,
    slug: &str,
    title: &str,
) -> Option<&'a str> {
    // 1. Exact Modrinth project_id match in persisted manifest.
    if let Some(tracked) = tracked_mods
        .iter()
        .find(|m| m.project_id.as_deref() == Some(project_id))
    {
        if let Some(ref fname) = tracked.file_name {
            let disabled = format!("{fname}.disabled");
            if let Some(hit) = installed
                .iter()
                .find(|e| e.file_name.eq_ignore_ascii_case(fname) || e.file_name.eq_ignore_ascii_case(&disabled))
            {
                return Some(hit.file_name.as_str());
            }
        }
    }

    // 2. Exact slug match in persisted manifest.
    if let Some(tracked) = tracked_mods
        .iter()
        .find(|m| m.slug.eq_ignore_ascii_case(slug))
    {
        if let Some(ref fname) = tracked.file_name {
            let disabled = format!("{fname}.disabled");
            if let Some(hit) = installed
                .iter()
                .find(|e| e.file_name.eq_ignore_ascii_case(fname) || e.file_name.eq_ignore_ascii_case(&disabled))
            {
                return Some(hit.file_name.as_str());
            }
        }
    }

    // 3. Normalized filename substring fallback against slug and title.
    installed
        .iter()
        .find(|e| {
            filename_matches_slug(&e.file_name, slug) || filename_matches_slug(&e.file_name, title)
        })
        .map(|e| e.file_name.as_str())
}

/// Removes a mod JAR (or `.jar.disabled`) from `<game_dir>/mods`.
pub fn delete_installed_mod(game_dir: &Path, file_name: &str) -> Result<()> {
    let target = game_dir.join("mods").join(file_name);
    if target.exists() {
        fs::remove_file(target)?;
    }
    Ok(())
}

/// Lists all `.zip` and `.zip.disabled` shaderpacks inside `<game_dir>/shaderpacks`.
pub fn list_installed_shaders(game_dir: &Path) -> Result<Vec<InstalledModEntry>> {
    let dir = game_dir.join("shaderpacks");
    if !dir.exists() {
        return Ok(Vec::new());
    }

    let mut entries = Vec::new();
    for entry in fs::read_dir(&dir)? {
        let entry = entry?;
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let enabled = if name.ends_with(".zip") {
            true
        } else if name.ends_with(".zip.disabled") {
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

/// Toggles a shaderpack between enabled (`.zip`) and disabled (`.zip.disabled`).
pub fn toggle_shader_enabled(game_dir: &Path, file_name: &str) -> Result<InstalledModEntry> {
    let dir = game_dir.join("shaderpacks");
    let src = dir.join(file_name);
    if !src.exists() {
        return Err(LeptonError::Io(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!("Shaderpack not found: {file_name}"),
        )));
    }

    let (new_name, new_enabled) = if let Some(base) = file_name.strip_suffix(".disabled") {
        (base.to_string(), true)
    } else if file_name.ends_with(".zip") {
        (format!("{file_name}.disabled"), false)
    } else {
        return Err(LeptonError::Modrinth(format!(
            "Unsupported shaderpack filename for toggle: {file_name}"
        )));
    };

    let dst = dir.join(&new_name);
    fs::rename(&src, &dst)?;
    let size_bytes = fs::metadata(&dst).map(|m| m.len()).unwrap_or(0);
    Ok(InstalledModEntry {
        file_name: new_name,
        enabled: new_enabled,
        size_bytes,
        path: dst.display().to_string(),
    })
}

/// Removes a shaderpack `.zip` (or `.zip.disabled`) from `<game_dir>/shaderpacks`.
pub fn delete_installed_shader(game_dir: &Path, file_name: &str) -> Result<()> {
    let target = game_dir.join("shaderpacks").join(file_name);
    if target.exists() {
        fs::remove_file(target)?;
    }
    Ok(())
}

/// Lists all `.zip` and `.zip.disabled` resource packs inside `<game_dir>/resourcepacks`.
pub fn list_installed_resource_packs(game_dir: &Path) -> Result<Vec<InstalledModEntry>> {
    let dir = game_dir.join("resourcepacks");
    if !dir.exists() {
        return Ok(Vec::new());
    }

    let mut entries = Vec::new();
    for entry in fs::read_dir(&dir)? {
        let entry = entry?;
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let enabled = if name.ends_with(".zip") {
            true
        } else if name.ends_with(".zip.disabled") {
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

/// Toggles a resource pack between enabled (`.zip`) and disabled (`.zip.disabled`).
pub fn toggle_resource_pack_enabled(
    game_dir: &Path,
    file_name: &str,
) -> Result<InstalledModEntry> {
    let dir = game_dir.join("resourcepacks");
    let src = dir.join(file_name);
    if !src.exists() {
        return Err(LeptonError::Io(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!("Resource pack not found: {file_name}"),
        )));
    }

    let (new_name, new_enabled) = if let Some(base) = file_name.strip_suffix(".disabled") {
        (base.to_string(), true)
    } else if file_name.ends_with(".zip") {
        (format!("{file_name}.disabled"), false)
    } else {
        return Err(LeptonError::Modrinth(format!(
            "Unsupported resource pack filename for toggle: {file_name}"
        )));
    };

    let dst = dir.join(&new_name);
    fs::rename(&src, &dst)?;
    let size_bytes = fs::metadata(&dst).map(|m| m.len()).unwrap_or(0);
    Ok(InstalledModEntry {
        file_name: new_name,
        enabled: new_enabled,
        size_bytes,
        path: dst.display().to_string(),
    })
}

/// Removes a resource pack `.zip` (or `.zip.disabled`) from `<game_dir>/resourcepacks`.
pub fn delete_installed_resource_pack(game_dir: &Path, file_name: &str) -> Result<()> {
    let target = game_dir.join("resourcepacks").join(file_name);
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
        ("modernfix-mvus", "ModernFix"),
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
    fn curated_stack_includes_fabric_api_for_modern_and_legacy_for_1_8_9() {
        let modern_loader = ModLoader::recommended_for_mc_version("1.21.11");
        assert_eq!(modern_loader, ModLoader::Fabric);
        let modern_slugs: Vec<&str> = curated_stack_for_loader(modern_loader)
            .into_iter()
            .map(|(s, _)| s)
            .collect();
        assert_eq!(modern_slugs.len(), 7);
        for required in [
            "fabric-api",
            "sodium",
            "lithium",
            "ferrite-core",
            "modernfix",
            "immediatelyfast",
            "entityculling",
        ] {
            assert!(
                modern_slugs.contains(&required),
                "missing curated mod {required} in modern Fabric stack"
            );
        }

        let legacy_loader = ModLoader::recommended_for_mc_version("1.8.9");
        assert_eq!(legacy_loader, ModLoader::LegacyFabric);
        let legacy_slugs: Vec<&str> = curated_stack_for_loader(legacy_loader)
            .into_iter()
            .map(|(s, _)| s)
            .collect();
        assert!(legacy_slugs.contains(&"legacy-fabric-api"));
        assert!(!legacy_slugs.contains(&"fabric-api"));
    }

    #[test]
    fn required_dependency_resolution_is_cycle_safe() {
        let installed: HashSet<String> = ["already-have".to_string()].into_iter().collect();
        let mut visited: HashSet<String> = ["mod-a".to_string()].into_iter().collect();

        // mod-a depends on mod-b and already-have
        let step1 = collect_missing_required_deps(
            &["mod-b".to_string(), "already-have".to_string(), "mod-b".to_string()],
            &installed,
            &mut visited,
        );
        assert_eq!(step1, vec!["mod-b".to_string()]);

        // mod-b depends back on mod-a (cycle!) and mod-c
        let step2 = collect_missing_required_deps(
            &["mod-a".to_string(), "mod-c".to_string()],
            &installed,
            &mut visited,
        );
        assert_eq!(step2, vec!["mod-c".to_string()]);

        // mod-c depends on mod-a and mod-b (both already visited) -> terminates cleanly
        let step3 = collect_missing_required_deps(
            &["mod-a".to_string(), "mod-b".to_string()],
            &installed,
            &mut visited,
        );
        assert!(step3.is_empty());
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
    fn shaderpack_hardlink_install_and_zip_disabled_toggle_roundtrip() {
        let root = unique_temp_dir("shader-toggle");
        let cache_file = root.join("cache").join("complementary.zip");
        LeptonPaths::ensure_parent(&cache_file).unwrap();
        fs::write(&cache_file, b"fake-shader-zip").unwrap();

        let game_dir = root.join("instance").join(".minecraft");
        let dest = game_dir.join("shaderpacks").join("complementary.zip");
        let _hard_linked = install_from_cache_or_copy(&cache_file, &dest).unwrap();
        assert_eq!(fs::read(&dest).unwrap(), b"fake-shader-zip");

        let list = list_installed_shaders(&game_dir).unwrap();
        assert_eq!(list.len(), 1);
        assert!(list[0].enabled);

        let disabled = toggle_shader_enabled(&game_dir, "complementary.zip").unwrap();
        assert!(!disabled.enabled);
        assert_eq!(disabled.file_name, "complementary.zip.disabled");

        let reenabled = toggle_shader_enabled(&game_dir, "complementary.zip.disabled").unwrap();
        assert!(reenabled.enabled);
        assert_eq!(reenabled.file_name, "complementary.zip");

        delete_installed_shader(&game_dir, "complementary.zip").unwrap();
        assert!(list_installed_shaders(&game_dir).unwrap().is_empty());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn resource_pack_hardlink_install_and_zip_disabled_toggle_roundtrip() {
        let root = unique_temp_dir("resourcepack-toggle");
        let cache_file = root.join("cache").join("faithful.zip");
        LeptonPaths::ensure_parent(&cache_file).unwrap();
        fs::write(&cache_file, b"fake-resourcepack-zip").unwrap();

        let game_dir = root.join("instance").join(".minecraft");
        let dest = game_dir.join("resourcepacks").join("faithful.zip");
        let _hard_linked = install_from_cache_or_copy(&cache_file, &dest).unwrap();
        assert_eq!(fs::read(&dest).unwrap(), b"fake-resourcepack-zip");

        let list = list_installed_resource_packs(&game_dir).unwrap();
        assert_eq!(list.len(), 1);
        assert!(list[0].enabled);

        let disabled = toggle_resource_pack_enabled(&game_dir, "faithful.zip").unwrap();
        assert!(!disabled.enabled);
        assert_eq!(disabled.file_name, "faithful.zip.disabled");

        let reenabled =
            toggle_resource_pack_enabled(&game_dir, "faithful.zip.disabled").unwrap();
        assert!(reenabled.enabled);
        assert_eq!(reenabled.file_name, "faithful.zip");

        delete_installed_resource_pack(&game_dir, "faithful.zip").unwrap();
        assert!(list_installed_resource_packs(&game_dir).unwrap().is_empty());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn iris_support_version_check() {
        assert!(supports_iris("1.21.11"));
        assert!(supports_iris("1.20.4"));
        assert!(supports_iris("1.16.5"));
        assert!(!supports_iris("1.16.4"));
        assert!(!supports_iris("1.12.2"));
        assert!(!supports_iris("1.8.9"));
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
        assert!(filename_matches_slug("ferritecore-7.1.1-fabric.jar", "ferrite-core"));
        assert!(filename_matches_slug("entityculling-fabric-1.12.3-mc1.21.4.jar", "entityculling"));
        assert!(filename_matches_slug("fabric-api-0.115.0+1.21.4.jar", "fabric-api"));
    }

    #[test]
    fn matches_xaero_mods_by_project_id_and_normalized_filename() {
        let installed = vec![
            InstalledModEntry {
                file_name: "Xaeros_Minimap_25.2.0_Fabric_1.21.4.jar".to_string(),
                enabled: true,
                size_bytes: 1234,
                path: "mods/Xaeros_Minimap_25.2.0_Fabric_1.21.4.jar".to_string(),
            },
            InstalledModEntry {
                file_name: "XaeroWorldMap_1.39.4_Fabric_1.21.4.jar.disabled".to_string(),
                enabled: false,
                size_bytes: 5678,
                path: "mods/XaeroWorldMap_1.39.4_Fabric_1.21.4.jar.disabled".to_string(),
            },
            InstalledModEntry {
                file_name: "custom-renamed-minimap.jar".to_string(),
                enabled: true,
                size_bytes: 999,
                path: "mods/custom-renamed-minimap.jar".to_string(),
            },
        ];

        // Normalized fallback handles underscores AND possessive xaeros->xaero.
        assert_eq!(
            match_installed_file(
                &installed,
                &[],
                "1bokaNcj",
                "xaeros-minimap",
                "Xaero's Minimap",
            ),
            Some("Xaeros_Minimap_25.2.0_Fabric_1.21.4.jar")
        );
        assert_eq!(
            match_installed_file(
                &installed,
                &[],
                "NcUtCpym",
                "xaeros-world-map",
                "Xaero's World Map",
            ),
            Some("XaeroWorldMap_1.39.4_Fabric_1.21.4.jar.disabled")
        );

        // Exact project_id in persisted manifest takes highest priority even for renamed jars.
        let mut tracked = ResolvedMod::pending("custom-slug", "Renamed");
        tracked.project_id = Some("9eGKb6K1".to_string());
        tracked.file_name = Some("custom-renamed-minimap.jar".to_string());
        assert_eq!(
            match_installed_file(
                &installed,
                &[tracked],
                "9eGKb6K1",
                "simple-voice-chat",
                "Simple Voice Chat",
            ),
            Some("custom-renamed-minimap.jar")
        );
    }

    #[test]
    fn parses_fabric_mod_json_authors_and_icon_paths() {
        let raw = r#"{
            "schemaVersion": 1,
            "name": "Sodium",
            "version": "0.6.13+mc1.21.4",
            "authors": ["JellySquid", {"name": "IMS212"}, "  "],
            "icon": {"64": "assets/sodium/icon64.png", "32": "assets/sodium/icon32.png"}
        }"#;
        let (meta, icon) = parse_fabric_mod_json(raw);
        assert_eq!(meta.name.as_deref(), Some("Sodium"));
        assert_eq!(meta.version.as_deref(), Some("0.6.13+mc1.21.4"));
        assert_eq!(meta.authors, vec!["JellySquid", "IMS212"]);
        assert_eq!(icon.as_deref(), Some("assets/sodium/icon32.png"));

        let legacy_raw = r#"[{"name": "Legacy Mod", "version": "${version}", "authorList": ["DevA", "DevB"], "logoFile": "/logo.png"}]"#;
        let (lmeta, licon) = parse_mcmod_info(legacy_raw);
        assert_eq!(lmeta.name.as_deref(), Some("Legacy Mod"));
        assert_eq!(lmeta.version, None);
        assert_eq!(lmeta.authors, vec!["DevA", "DevB"]);
        assert_eq!(licon.as_deref(), Some("/logo.png"));
    }

    #[test]
    fn reads_mod_jar_metadata_and_icon_from_zip() {
        use std::io::Write;
        let dir = std::env::temp_dir().join(format!(
            "lepton-jar-meta-{}",
            uuid::Uuid::new_v4().simple()
        ));
        fs::create_dir_all(&dir).unwrap();
        let jar = dir.join("test.jar");
        let file = File::create(&jar).unwrap();
        let mut zip = zip::ZipWriter::new(file);
        let opts = zip::write::SimpleFileOptions::default();
        zip.start_file("fabric.mod.json", opts).unwrap();
        zip.write_all(
            br#"{"name":"Sample Mod","version":"1.2.3","authors":["Alice",{"name":"Bob"}],"icon":"assets/sample/icon.png"}"#,
        )
        .unwrap();
        zip.start_file("assets/sample/icon.png", opts).unwrap();
        zip.write_all(b"\x89PNG\r\n\x1a\nFAKE").unwrap();
        zip.finish().unwrap();

        let meta = read_mod_jar_metadata(&jar);
        assert_eq!(meta.name.as_deref(), Some("Sample Mod"));
        assert_eq!(meta.version.as_deref(), Some("1.2.3"));
        assert_eq!(meta.authors, vec!["Alice", "Bob"]);
        assert!(meta.icon_png.as_ref().is_some_and(|b| b.starts_with(b"\x89PNG")));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn treats_incompatible_modernfix_as_optional_skip() {
        let mut mf = ResolvedMod::pending("modernfix", "RAM & load-time optimizations");
        mf.status = ModStatus::Incompatible;
        assert!(is_optional_stack_mod_unavailable(&mf));

        mf.status = ModStatus::Error;
        assert!(!is_optional_stack_mod_unavailable(&mf));

        let mut mf_fork = ResolvedMod::pending("modernfix-mvus", "RAM & load-time optimizations");
        mf_fork.status = ModStatus::Incompatible;
        assert!(is_optional_stack_mod_unavailable(&mf_fork));

        let mut sodium = ResolvedMod::pending("sodium", "Rendering");
        sodium.status = ModStatus::Incompatible;
        assert!(!is_optional_stack_mod_unavailable(&sodium));
    }
}
