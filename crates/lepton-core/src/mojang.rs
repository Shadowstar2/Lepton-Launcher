use lepton_abi::{LeptonError, Result, VersionManifest};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use sha1::{Digest, Sha1};
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Semaphore;
use tokio::task::JoinSet;
use zip::ZipArchive;

use crate::paths::LeptonPaths;

const VERSION_MANIFEST_URL: &str =
    "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";
const RESOURCES_BASE_URL: &str = "https://resources.download.minecraft.net";
const MAX_DOWNLOAD_ATTEMPTS: usize = 3;
const ASSET_CONCURRENCY: usize = 16;
const LIBRARY_CONCURRENCY: usize = 8;

/// Full Mojang version metadata JSON (e.g., `1.21.4.json`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MojangVersionJson {
    pub id: String,
    #[serde(rename = "type")]
    pub version_type: String,
    #[serde(rename = "mainClass")]
    pub main_class: String,
    #[serde(default)]
    pub arguments: Option<MojangArguments>,
    #[serde(rename = "minecraftArguments", default)]
    pub minecraft_arguments: Option<String>,
    #[serde(rename = "assetIndex")]
    pub asset_index: AssetIndexRef,
    pub assets: String,
    pub downloads: VersionDownloads,
    pub libraries: Vec<MojangLibrary>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MojangArguments {
    #[serde(default)]
    pub game: Vec<ArgumentItem>,
    #[serde(default)]
    pub jvm: Vec<ArgumentItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ArgumentItem {
    Simple(String),
    Conditional {
        rules: Vec<MojangRule>,
        value: ArgumentValue,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ArgumentValue {
    Single(String),
    Multiple(Vec<String>),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AssetIndexRef {
    pub id: String,
    pub sha1: String,
    pub size: u64,
    #[serde(rename = "totalSize", default)]
    pub total_size: u64,
    pub url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AssetIndexJson {
    pub objects: HashMap<String, AssetObject>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AssetObject {
    pub hash: String,
    pub size: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VersionDownloads {
    pub client: LibraryArtifact,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MojangLibrary {
    pub name: String,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub downloads: Option<LibraryDownloads>,
    #[serde(default)]
    pub rules: Vec<MojangRule>,
    #[serde(default)]
    pub natives: Option<HashMap<String, String>>,
    #[serde(default)]
    pub extract: Option<ExtractSpec>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LibraryDownloads {
    #[serde(default)]
    pub artifact: Option<LibraryArtifact>,
    #[serde(default)]
    pub classifiers: HashMap<String, LibraryArtifact>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LibraryArtifact {
    #[serde(default)]
    pub path: Option<String>,
    pub sha1: Option<String>,
    #[serde(default)]
    pub size: Option<u64>,
    pub url: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ExtractSpec {
    #[serde(default)]
    pub exclude: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MojangRule {
    pub action: String,
    #[serde(default)]
    pub os: Option<OsRule>,
    #[serde(default)]
    pub features: Option<HashMap<String, bool>>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct OsRule {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub arch: Option<String>,
    #[serde(default)]
    pub version: Option<String>,
}

/// Normalized library entry ready for download & classpath/native assembly.
#[derive(Debug, Clone)]
pub struct ResolvedLibrary {
    pub dedup_key: String,
    pub maven_name: String,
    pub relative_path: String,
    pub url: String,
    pub sha1: Option<String>,
    pub is_native: bool,
    pub extract_excludes: Vec<String>,
}

/// Output of downloading all active libraries for a launch.
#[derive(Debug, Clone, Default)]
pub struct DownloadedLibraries {
    pub classpath_jars: Vec<PathBuf>,
    pub native_jars: Vec<(PathBuf, Vec<String>)>,
}

/// Returns the Mojang OS rule identifier for the current host platform.
pub fn current_mojang_os_name() -> &'static str {
    match std::env::consts::OS {
        "windows" => "windows",
        "macos" => "osx",
        _ => "linux",
    }
}

/// Returns the Mojang OS arch rule identifier for the current host platform.
pub fn current_mojang_os_arch() -> &'static str {
    match std::env::consts::ARCH {
        "x86" => "x86",
        "aarch64" => "arm64",
        _ => "x86_64",
    }
}

/// Evaluates a list of Mojang `rules` against an OS name/arch and disabled optional features.
///
/// Follows Mojang's standard semantics:
/// - Empty `rules` => allowed.
/// - Otherwise start `false`; each matching rule sets `allowed = (action == "allow")`.
/// - Optional feature rules (`is_demo_user`, `has_custom_resolution`, etc.) evaluate `false`.
pub fn evaluate_rules(rules: &[MojangRule], os_name: &str, os_arch: &str) -> bool {
    if rules.is_empty() {
        return true;
    }

    let mut allowed = false;
    for rule in rules {
        let mut matches = true;

        if let Some(ref os) = rule.os {
            if let Some(ref name) = os.name {
                if !name.eq_ignore_ascii_case(os_name) {
                    matches = false;
                }
            }
            if let Some(ref arch) = os.arch {
                if !arch_matches(arch, os_arch) {
                    matches = false;
                }
            }
        }

        if let Some(ref features) = rule.features {
            for expected in features.values() {
                // Standard interactive launches leave optional feature flags (demo, custom res, etc.) false.
                if *expected {
                    matches = false;
                }
            }
        }

        if matches {
            allowed = rule.action.eq_ignore_ascii_case("allow");
        }
    }

    allowed
}

fn arch_matches(rule_arch: &str, host_arch: &str) -> bool {
    let r = rule_arch.to_ascii_lowercase();
    let h = host_arch.to_ascii_lowercase();
    match (r.as_str(), h.as_str()) {
        ("x86", "x86") => true,
        ("x86_64" | "amd64" | "x64", "x86_64" | "amd64" | "x64") => true,
        ("arm64" | "aarch64", "arm64" | "aarch64") => true,
        _ => r == h,
    }
}

/// Converts a Maven coordinate (`group:artifact:version[:classifier][@ext]`) into a relative path.
pub fn maven_coord_to_rel_path(coord: &str) -> Result<String> {
    let (base, ext) = match coord.split_once('@') {
        Some((b, e)) => (b, e),
        None => (coord, "jar"),
    };
    let parts: Vec<&str> = base.split(':').collect();
    if parts.len() < 3 {
        return Err(LeptonError::Mojang(format!(
            "Invalid Maven coordinate: {coord}"
        )));
    }
    let group_path = parts[0].replace('.', "/");
    let artifact = parts[1];
    let version = parts[2];
    let filename = if parts.len() >= 4 && !parts[3].is_empty() {
        format!("{artifact}-{version}-{}.{ext}", parts[3])
    } else {
        format!("{artifact}-{version}.{ext}")
    };
    Ok(format!("{group_path}/{artifact}/{version}/{filename}"))
}

/// Returns the deduplication key for a Maven coordinate.
///
/// Main JARs key on `group:artifact`; classifier JARs (e.g., `natives-windows`)
/// key on `group:artifact:classifier` so native artifacts do not collide with main JARs.
pub fn maven_dedup_key(coord: &str) -> String {
    let base = coord.split('@').next().unwrap_or(coord);
    let parts: Vec<&str> = base.split(':').collect();
    if parts.len() >= 4 && !parts[3].is_empty() {
        format!("{}:{}:{}", parts[0], parts[1], parts[3])
    } else if parts.len() >= 2 {
        format!("{}:{}", parts[0], parts[1])
    } else {
        base.to_string()
    }
}

/// Normalizes a vanilla `MojangLibrary` into concrete download entries for the target OS/arch.
pub fn resolve_vanilla_library_entries(
    lib: &MojangLibrary,
    os_name: &str,
    os_arch: &str,
) -> Vec<ResolvedLibrary> {
    if !evaluate_rules(&lib.rules, os_name, os_arch) {
        return Vec::new();
    }

    let mut entries = Vec::new();
    let default_excludes = lib
        .extract
        .as_ref()
        .map(|e| e.exclude.clone())
        .unwrap_or_default();

    // Modern LWJGL 3 libraries embed native classifiers directly inside the library coordinate
    // (e.g., `org.lwjgl:lwjgl:3.3.3:natives-windows` or `natives-windows-arm64`).
    let coord_is_native = lib
        .name
        .split(':')
        .nth(3)
        .is_some_and(|c| c.starts_with("natives-"));

    if let Some(ref downloads) = lib.downloads {
        if let Some(ref artifact) = downloads.artifact {
            let rel_path = artifact
                .path
                .clone()
                .or_else(|| maven_coord_to_rel_path(&lib.name).ok());
            if let Some(relative_path) = rel_path {
                entries.push(ResolvedLibrary {
                    dedup_key: maven_dedup_key(&lib.name),
                    maven_name: lib.name.clone(),
                    relative_path,
                    url: artifact.url.clone(),
                    sha1: artifact.sha1.clone(),
                    is_native: coord_is_native,
                    extract_excludes: default_excludes.clone(),
                });
            }
        }

        // Legacy native classifier map (e.g., `natives: { "windows": "natives-windows" }`).
        if let Some(ref natives_map) = lib.natives {
            if let Some(classifier_tmpl) = natives_map.get(os_name) {
                let arch_bits = if os_arch == "x86" { "32" } else { "64" };
                let classifier = classifier_tmpl.replace("${arch}", arch_bits);
                if let Some(native_artifact) = downloads.classifiers.get(&classifier) {
                    let native_coord = format!("{}:{classifier}", lib.name);
                    let rel_path = native_artifact
                        .path
                        .clone()
                        .or_else(|| maven_coord_to_rel_path(&native_coord).ok());
                    if let Some(relative_path) = rel_path {
                        entries.push(ResolvedLibrary {
                            dedup_key: maven_dedup_key(&native_coord),
                            maven_name: native_coord,
                            relative_path,
                            url: native_artifact.url.clone(),
                            sha1: native_artifact.sha1.clone(),
                            is_native: true,
                            extract_excludes: default_excludes,
                        });
                    }
                }
            }
        }
    } else if let Ok(relative_path) = maven_coord_to_rel_path(&lib.name) {
        let base_url = lib
            .url
            .as_deref()
            .unwrap_or("https://libraries.minecraft.net/")
            .trim_end_matches('/');
        entries.push(ResolvedLibrary {
            dedup_key: maven_dedup_key(&lib.name),
            maven_name: lib.name.clone(),
            relative_path: relative_path.clone(),
            url: format!("{base_url}/{relative_path}"),
            sha1: None,
            is_native: coord_is_native,
            extract_excludes: default_excludes,
        });
    }

    entries
}

/// Checks whether a ZIP entry path should be excluded during native extraction.
pub fn should_exclude_native_entry(entry_name: &str, excludes: &[String]) -> bool {
    let normalized = entry_name.replace('\\', "/");
    if normalized.ends_with('/') {
        return true;
    }
    if normalized.starts_with("META-INF/") || normalized == "META-INF" {
        return true;
    }
    for prefix in excludes {
        let p = prefix.replace('\\', "/");
        if !p.is_empty() && normalized.starts_with(&p) {
            return true;
        }
    }
    false
}

/// Extracts native libraries from all native classifier JARs into `natives_dir`.
pub fn extract_natives(native_jars: &[(PathBuf, Vec<String>)], natives_dir: &Path) -> Result<usize> {
    fs::create_dir_all(natives_dir)?;
    let mut extracted_count = 0usize;
    let mut seen_files = HashSet::new();

    for (jar_path, excludes) in native_jars {
        if !jar_path.exists() {
            continue;
        }
        let file = File::open(jar_path)?;
        let mut archive = ZipArchive::new(file)
            .map_err(|e| LeptonError::Mojang(format!("Invalid native JAR {}: {e}", jar_path.display())))?;

        for idx in 0..archive.len() {
            let mut entry = archive
                .by_index(idx)
                .map_err(|e| LeptonError::Mojang(format!("ZIP read error: {e}")))?;
            let entry_name = entry.name().to_string();
            if should_exclude_native_entry(&entry_name, excludes) {
                continue;
            }
            let Some(enclosed) = entry.enclosed_name().map(|p| p.to_path_buf()) else {
                continue;
            };
            let dest = natives_dir.join(&enclosed);
            if !seen_files.insert(dest.clone()) {
                continue;
            }
            LeptonPaths::ensure_parent(&dest)?;
            let mut out = File::create(&dest)?;
            io::copy(&mut entry, &mut out)?;
            extracted_count += 1;
        }
    }

    Ok(extracted_count)
}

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

    /// Fetches and caches the typed vanilla version JSON for `mc_version`.
    pub async fn fetch_and_cache_version_json(
        &self,
        paths: &LeptonPaths,
        mc_version: &str,
    ) -> Result<MojangVersionJson> {
        let cached_path = paths.version_json_path(mc_version);
        if cached_path.exists() {
            if let Ok(raw) = fs::read_to_string(&cached_path) {
                if let Ok(parsed) = serde_json::from_str::<MojangVersionJson>(&raw) {
                    return Ok(parsed);
                }
            }
        }

        let manifest = self.fetch_version_manifest().await?;
        let summary = manifest
            .versions
            .iter()
            .find(|v| v.id == mc_version)
            .ok_or_else(|| {
                LeptonError::Mojang(format!(
                    "Minecraft version '{mc_version}' was not found in version_manifest_v2.json"
                ))
            })?;

        let raw_bytes = download_bytes_with_retry(&self.http, &summary.url, summary.sha1.as_deref()).await?;
        let parsed: MojangVersionJson = serde_json::from_slice(&raw_bytes)?;
        LeptonPaths::ensure_parent(&cached_path)?;
        fs::write(&cached_path, &raw_bytes)?;
        Ok(parsed)
    }

    /// Ensures the vanilla Minecraft client JAR is present and SHA-1 verified.
    pub async fn ensure_client_jar(
        &self,
        paths: &LeptonPaths,
        version: &MojangVersionJson,
    ) -> Result<PathBuf> {
        let dest = paths.version_jar_path(&version.id);
        let client_dl = &version.downloads.client;
        download_to_path_with_retry(
            &self.http,
            paths,
            &client_dl.url,
            client_dl.sha1.as_deref(),
            &dest,
        )
        .await?;
        Ok(dest)
    }

    /// Downloads all merged (vanilla + Fabric) libraries concurrently with SHA-1 verification.
    pub async fn download_libraries<F>(
        &self,
        paths: &LeptonPaths,
        libraries: &[ResolvedLibrary],
        on_progress: F,
    ) -> Result<DownloadedLibraries>
    where
        F: Fn(usize, usize) + Send + Sync + 'static,
    {
        let total = libraries.len();
        let done = Arc::new(AtomicUsize::new(0));
        let callback = Arc::new(on_progress);
        callback(0, total);

        let sem = Arc::new(Semaphore::new(LIBRARY_CONCURRENCY));
        let mut set = JoinSet::new();

        for lib in libraries.iter().cloned() {
            let http = self.http.clone();
            let paths = paths.clone();
            let sem = Arc::clone(&sem);
            let done = Arc::clone(&done);
            let cb = Arc::clone(&callback);

            set.spawn(async move {
                let _permit = sem
                    .acquire_owned()
                    .await
                    .map_err(|e| LeptonError::Mojang(format!("Semaphore closed: {e}")))?;
                let dest = paths.libraries_dir.join(&lib.relative_path);
                download_to_path_with_retry(&http, &paths, &lib.url, lib.sha1.as_deref(), &dest)
                    .await?;
                let completed = done.fetch_add(1, Ordering::Relaxed) + 1;
                cb(completed, total);
                Ok::<(ResolvedLibrary, PathBuf), LeptonError>((lib, dest))
            });
        }

        let mut output = DownloadedLibraries::default();
        while let Some(joined) = set.join_next().await {
            let (lib, path) = joined
                .map_err(|e| LeptonError::Mojang(format!("Library download task failed: {e}")))??;
            if lib.is_native {
                output.native_jars.push((path.clone(), lib.extract_excludes));
            }
            output.classpath_jars.push(path);
        }

        // Preserve deterministic classpath ordering matching the input merged slice.
        let path_set: HashMap<PathBuf, ()> = output
            .classpath_jars
            .iter()
            .map(|p| (p.clone(), ()))
            .collect();
        output.classpath_jars = libraries
            .iter()
            .map(|l| paths.libraries_dir.join(&l.relative_path))
            .filter(|p| path_set.contains_key(p))
            .collect();

        Ok(output)
    }

    /// Fetches and caches the Mojang asset index JSON for `version`.
    pub async fn fetch_and_cache_asset_index(
        &self,
        paths: &LeptonPaths,
        version: &MojangVersionJson,
    ) -> Result<AssetIndexJson> {
        let index_path = paths.asset_index_path(&version.asset_index.id);
        download_to_path_with_retry(
            &self.http,
            paths,
            &version.asset_index.url,
            Some(&version.asset_index.sha1),
            &index_path,
        )
        .await?;
        let raw = fs::read_to_string(&index_path)?;
        let parsed: AssetIndexJson = serde_json::from_str(&raw)?;
        Ok(parsed)
    }

    /// Downloads missing Minecraft asset objects concurrently with SHA-1 verification and retry/backoff.
    pub async fn download_asset_objects<F>(
        &self,
        paths: &LeptonPaths,
        index: &AssetIndexJson,
        on_progress: F,
    ) -> Result<()>
    where
        F: Fn(usize, usize) + Send + Sync + 'static,
    {
        // Deduplicate identical hashes (multiple logical names can point to the same object).
        let unique_hashes: Vec<String> = index
            .objects
            .values()
            .map(|obj| obj.hash.to_ascii_lowercase())
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();

        let total = unique_hashes.len();
        let mut missing = Vec::new();
        for hash in unique_hashes {
            let dest = paths.asset_object_path(&hash);
            if dest.exists() && file_sha1_matches(&dest, &hash) {
                continue;
            }
            missing.push(hash);
        }

        let already_done = total - missing.len();
        let done = Arc::new(AtomicUsize::new(already_done));
        let callback = Arc::new(on_progress);
        callback(already_done, total);

        if missing.is_empty() {
            return Ok(());
        }

        let sem = Arc::new(Semaphore::new(ASSET_CONCURRENCY));
        let mut set = JoinSet::new();

        for hash in missing {
            let http = self.http.clone();
            let dest = paths.asset_object_path(&hash);
            let sem = Arc::clone(&sem);
            let done = Arc::clone(&done);
            let cb = Arc::clone(&callback);

            set.spawn(async move {
                let _permit = sem
                    .acquire_owned()
                    .await
                    .map_err(|e| LeptonError::Mojang(format!("Semaphore closed: {e}")))?;
                let prefix = hash.get(0..2).unwrap_or("00");
                let url = format!("{RESOURCES_BASE_URL}/{prefix}/{hash}");
                let bytes = download_bytes_with_retry(&http, &url, Some(&hash)).await?;
                LeptonPaths::ensure_parent(&dest)?;
                fs::write(&dest, &bytes)?;
                let completed = done.fetch_add(1, Ordering::Relaxed) + 1;
                cb(completed, total);
                Ok::<(), LeptonError>(())
            });
        }

        while let Some(joined) = set.join_next().await {
            joined.map_err(|e| LeptonError::Mojang(format!("Asset download task failed: {e}")))??;
        }

        Ok(())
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
        download_to_path_with_retry(&self.http, paths, url, Some(expected_sha1), dest_path).await
    }
}

fn file_sha1_matches(path: &Path, expected_sha1: &str) -> bool {
    let Ok(bytes) = fs::read(path) else {
        return false;
    };
    sha1_hex(&bytes) == expected_sha1.to_ascii_lowercase()
}

async fn download_to_path_with_retry(
    http: &Client,
    paths: &LeptonPaths,
    url: &str,
    expected_sha1: Option<&str>,
    dest_path: &Path,
) -> Result<()> {
    if dest_path.exists() {
        if let Some(expected) = expected_sha1 {
            if file_sha1_matches(dest_path, expected) {
                return Ok(());
            }
        } else {
            return Ok(());
        }
    }

    if let Some(expected) = expected_sha1 {
        let normalized = expected.to_ascii_lowercase();
        let cache_path = paths.cached_artifact_path("sha1", &normalized);
        if cache_path.exists() && file_sha1_matches(&cache_path, &normalized) {
            LeptonPaths::ensure_parent(dest_path)?;
            fs::copy(&cache_path, dest_path)?;
            return Ok(());
        }
    }

    let bytes = download_bytes_with_retry(http, url, expected_sha1).await?;
    if let Some(expected) = expected_sha1 {
        let cache_path = paths.cached_artifact_path("sha1", &expected.to_ascii_lowercase());
        LeptonPaths::ensure_parent(&cache_path)?;
        fs::write(&cache_path, &bytes)?;
    }
    LeptonPaths::ensure_parent(dest_path)?;
    fs::write(dest_path, &bytes)?;
    Ok(())
}

async fn download_bytes_with_retry(
    http: &Client,
    url: &str,
    expected_sha1: Option<&str>,
) -> Result<Vec<u8>> {
    let mut last_err = None;
    for attempt in 0..MAX_DOWNLOAD_ATTEMPTS {
        if attempt > 0 {
            let backoff_ms = 400_u64 * (1_u64 << (attempt - 1));
            tokio::time::sleep(Duration::from_millis(backoff_ms)).await;
        }

        let resp = match http.get(url).send().await {
            Ok(r) => r,
            Err(e) => {
                last_err = Some(LeptonError::Http(format!("{url}: {e}")));
                continue;
            }
        };

        if !resp.status().is_success() {
            last_err = Some(LeptonError::Mojang(format!(
                "Download failed (HTTP {}) for {url}",
                resp.status()
            )));
            continue;
        }

        let bytes = match resp.bytes().await {
            Ok(b) => b.to_vec(),
            Err(e) => {
                last_err = Some(LeptonError::Http(format!("{url}: {e}")));
                continue;
            }
        };

        if let Some(expected) = expected_sha1 {
            let expected_lower = expected.to_ascii_lowercase();
            let actual = sha1_hex(&bytes);
            if actual != expected_lower {
                last_err = Some(LeptonError::HashMismatch {
                    artifact: url.to_string(),
                    expected: expected_lower,
                    actual,
                });
                continue;
            }
        }

        return Ok(bytes);
    }

    Err(last_err.unwrap_or_else(|| {
        LeptonError::Http(format!("Download failed after {MAX_DOWNLOAD_ATTEMPTS} attempts: {url}"))
    }))
}

pub fn sha1_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha1::new();
    hasher.update(bytes);
    hex::encode(hasher.finalize())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evaluates_os_and_feature_rules() {
        let win_only = vec![MojangRule {
            action: "allow".to_string(),
            os: Some(OsRule {
                name: Some("windows".to_string()),
                arch: None,
                version: None,
            }),
            features: None,
        }];
        assert!(evaluate_rules(&win_only, "windows", "x86_64"));
        assert!(!evaluate_rules(&win_only, "linux", "x86_64"));
        assert!(!evaluate_rules(&win_only, "osx", "arm64"));

        let allow_except_osx = vec![
            MojangRule {
                action: "allow".to_string(),
                os: None,
                features: None,
            },
            MojangRule {
                action: "disallow".to_string(),
                os: Some(OsRule {
                    name: Some("osx".to_string()),
                    arch: None,
                    version: None,
                }),
                features: None,
            },
        ];
        assert!(evaluate_rules(&allow_except_osx, "windows", "x86_64"));
        assert!(evaluate_rules(&allow_except_osx, "linux", "x86_64"));
        assert!(!evaluate_rules(&allow_except_osx, "osx", "arm64"));

        let mut demo_map = HashMap::new();
        demo_map.insert("is_demo_user".to_string(), true);
        let demo_rule = vec![MojangRule {
            action: "allow".to_string(),
            os: None,
            features: Some(demo_map),
        }];
        assert!(!evaluate_rules(&demo_rule, "windows", "x86_64"));
    }

    #[test]
    fn parses_maven_coords_with_and_without_classifier() {
        assert_eq!(
            maven_coord_to_rel_path("net.fabricmc:fabric-loader:0.16.9").unwrap(),
            "net/fabricmc/fabric-loader/0.16.9/fabric-loader-0.16.9.jar"
        );
        assert_eq!(
            maven_coord_to_rel_path("org.lwjgl:lwjgl:3.3.3:natives-windows").unwrap(),
            "org/lwjgl/lwjgl/3.3.3/lwjgl-3.3.3-natives-windows.jar"
        );
        assert_eq!(
            maven_dedup_key("org.ow2.asm:asm:9.7.1"),
            "org.ow2.asm:asm"
        );
        assert_eq!(
            maven_dedup_key("org.lwjgl:lwjgl:3.3.3:natives-windows"),
            "org.lwjgl:lwjgl:natives-windows"
        );
    }

    #[test]
    fn native_exclusion_skips_meta_inf_and_configured_prefixes() {
        let excludes = vec!["META-INF/".to_string(), "docs/".to_string()];
        assert!(should_exclude_native_entry("META-INF/MANIFEST.MF", &excludes));
        assert!(should_exclude_native_entry("docs/README.txt", &excludes));
        assert!(should_exclude_native_entry("x64/", &excludes));
        assert!(!should_exclude_native_entry("lwjgl.dll", &excludes));
    }
}
