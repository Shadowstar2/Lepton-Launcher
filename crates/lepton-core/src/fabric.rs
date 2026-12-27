use lepton_abi::{FabricLoaderVersion, LeptonError, ModLoader, Result};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

use crate::mojang::{
    maven_coord_to_rel_path, maven_dedup_key, resolve_vanilla_library_entries, MojangArguments,
    MojangLibrary, ResolvedLibrary,
};
use crate::paths::LeptonPaths;

pub const FABRIC_META_BASE: &str = "https://meta.fabricmc.net/v2";
pub const LEGACY_FABRIC_META_BASE: &str = "https://meta.legacyfabric.net/v2";
const FABRIC_MAVEN_DEFAULT: &str = "https://maven.fabricmc.net";
const LEGACY_FABRIC_MAVEN_DEFAULT: &str = "https://maven.legacyfabric.net";

/// Returns the appropriate Fabric Meta API base URL for `loader`.
pub fn meta_base_for_loader(loader: ModLoader) -> &'static str {
    match loader {
        ModLoader::LegacyFabric => LEGACY_FABRIC_META_BASE,
        _ => FABRIC_META_BASE,
    }
}

/// Returns the default Maven base URL for `loader`.
pub fn maven_base_for_loader(loader: ModLoader) -> &'static str {
    match loader {
        ModLoader::LegacyFabric => LEGACY_FABRIC_MAVEN_DEFAULT,
        _ => FABRIC_MAVEN_DEFAULT,
    }
}

/// Typed representation of Fabric / Legacy Fabric Meta's `/profile/json` response.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FabricProfileJson {
    pub id: String,
    #[serde(rename = "inheritsFrom")]
    pub inherits_from: String,
    #[serde(rename = "mainClass")]
    pub main_class: String,
    #[serde(default)]
    pub arguments: Option<MojangArguments>,
    #[serde(rename = "minecraftArguments", default)]
    pub minecraft_arguments: Option<String>,
    #[serde(default)]
    pub libraries: Vec<FabricLibrary>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FabricLibrary {
    pub name: String,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub sha1: Option<String>,
    #[serde(default)]
    pub size: Option<u64>,
}

/// Client for resolving Fabric and Legacy Fabric loader versions and launch profiles.
#[derive(Clone)]
pub struct FabricClient {
    http: Client,
}

#[derive(Debug, Deserialize)]
struct LoaderEntry {
    loader: FabricLoaderVersion,
}

impl FabricClient {
    pub fn new(http: Client) -> Self {
        Self { http }
    }

    /// Lists available Fabric loaders for a modern Minecraft version (`>= 1.14`).
    pub async fn list_loaders(&self, mc_version: &str) -> Result<Vec<FabricLoaderVersion>> {
        self.list_loaders_for(mc_version, ModLoader::Fabric).await
    }

    /// Lists available loader versions for `Fabric` or `LegacyFabric`.
    pub async fn list_loaders_for(
        &self,
        mc_version: &str,
        loader: ModLoader,
    ) -> Result<Vec<FabricLoaderVersion>> {
        let base = meta_base_for_loader(loader);
        let url = format!("{base}/versions/loader/{mc_version}");
        let resp = self
            .http
            .get(&url)
            .send()
            .await
            .map_err(|e| LeptonError::Http(e.to_string()))?;
        if !resp.status().is_success() {
            return Err(LeptonError::Fabric(format!(
                "{} loader query failed ({}) for Minecraft {mc_version}",
                loader.display_name(),
                resp.status()
            )));
        }
        let entries: Vec<LoaderEntry> = resp
            .json()
            .await
            .map_err(|e| LeptonError::Http(e.to_string()))?;
        Ok(entries.into_iter().map(|e| e.loader).collect())
    }

    /// Resolves the latest stable Fabric loader version for `mc_version`.
    pub async fn resolve_latest_stable(&self, mc_version: &str) -> Result<FabricLoaderVersion> {
        self.resolve_latest_stable_for(mc_version, ModLoader::Fabric)
            .await
    }

    /// Resolves the latest stable loader build for `Fabric` or `LegacyFabric`.
    pub async fn resolve_latest_stable_for(
        &self,
        mc_version: &str,
        loader: ModLoader,
    ) -> Result<FabricLoaderVersion> {
        let loaders = self.list_loaders_for(mc_version, loader).await?;
        loaders
            .iter()
            .find(|l| l.stable)
            .cloned()
            .or_else(|| loaders.into_iter().next())
            .ok_or_else(|| {
                LeptonError::Fabric(format!(
                    "No {} loader builds found for Minecraft {mc_version}",
                    loader.display_name()
                ))
            })
    }

    /// Fetches the raw Fabric launcher profile JSON.
    pub async fn fetch_profile_json(
        &self,
        mc_version: &str,
        loader_version: &str,
    ) -> Result<serde_json::Value> {
        self.fetch_profile_json_for(mc_version, loader_version, ModLoader::Fabric)
            .await
    }

    /// Fetches the raw Fabric or Legacy Fabric launcher profile JSON.
    pub async fn fetch_profile_json_for(
        &self,
        mc_version: &str,
        loader_version: &str,
        loader: ModLoader,
    ) -> Result<serde_json::Value> {
        let base = meta_base_for_loader(loader);
        let url = format!("{base}/versions/loader/{mc_version}/{loader_version}/profile/json");
        let resp = self
            .http
            .get(&url)
            .send()
            .await
            .map_err(|e| LeptonError::Http(e.to_string()))?;
        if !resp.status().is_success() {
            return Err(LeptonError::Fabric(format!(
                "{} profile JSON query failed ({}) for {mc_version}/{loader_version}",
                loader.display_name(),
                resp.status()
            )));
        }
        resp.json::<serde_json::Value>()
            .await
            .map_err(|e| LeptonError::Http(e.to_string()))
    }

    /// Fetches and caches the typed Fabric launcher profile JSON on disk.
    pub async fn fetch_and_cache_profile(
        &self,
        paths: &LeptonPaths,
        mc_version: &str,
        loader_version: &str,
    ) -> Result<FabricProfileJson> {
        self.fetch_and_cache_profile_for(paths, mc_version, loader_version, ModLoader::Fabric)
            .await
    }

    /// Fetches and caches the typed Fabric or Legacy Fabric profile JSON on disk.
    pub async fn fetch_and_cache_profile_for(
        &self,
        paths: &LeptonPaths,
        mc_version: &str,
        loader_version: &str,
        loader: ModLoader,
    ) -> Result<FabricProfileJson> {
        let cached = paths.loader_profile_path(mc_version, loader_version, loader);
        if cached.exists() {
            if let Ok(raw) = fs::read_to_string(&cached) {
                if let Ok(parsed) = serde_json::from_str::<FabricProfileJson>(&raw) {
                    return Ok(parsed);
                }
            }
        }

        let value = self
            .fetch_profile_json_for(mc_version, loader_version, loader)
            .await?;
        let parsed: FabricProfileJson = serde_json::from_value(value.clone())?;
        LeptonPaths::ensure_parent(&cached)?;
        fs::write(&cached, serde_json::to_string_pretty(&value)?)?;
        Ok(parsed)
    }
}

/// Merges vanilla and Fabric/Legacy Fabric libraries, deduplicating by Maven key
/// so loader library versions take precedence over vanilla versions.
pub fn merge_and_dedup_libraries(
    vanilla_libs: &[MojangLibrary],
    fabric_libs: &[FabricLibrary],
    os_name: &str,
    os_arch: &str,
) -> Vec<ResolvedLibrary> {
    merge_and_dedup_libraries_for(
        vanilla_libs,
        fabric_libs,
        os_name,
        os_arch,
        ModLoader::Fabric,
    )
}

pub fn merge_and_dedup_libraries_for(
    vanilla_libs: &[MojangLibrary],
    fabric_libs: &[FabricLibrary],
    os_name: &str,
    os_arch: &str,
    loader: ModLoader,
) -> Vec<ResolvedLibrary> {
    let mut order: Vec<String> = Vec::new();
    let mut map: HashMap<String, ResolvedLibrary> = HashMap::new();

    for lib in vanilla_libs {
        for resolved in resolve_vanilla_library_entries(lib, os_name, os_arch) {
            if !map.contains_key(&resolved.dedup_key) {
                order.push(resolved.dedup_key.clone());
            }
            map.insert(resolved.dedup_key.clone(), resolved);
        }
    }

    let default_maven = maven_base_for_loader(loader);
    for flib in fabric_libs {
        let Ok(rel_path) = maven_coord_to_rel_path(&flib.name) else {
            continue;
        };
        let key = maven_dedup_key(&flib.name);
        let base_url = flib
            .url
            .as_deref()
            .unwrap_or(default_maven)
            .trim_end_matches('/');
        let resolved = ResolvedLibrary {
            dedup_key: key.clone(),
            maven_name: flib.name.clone(),
            relative_path: rel_path.clone(),
            url: format!("{base_url}/{rel_path}"),
            sha1: flib.sha1.clone(),
            is_native: false,
            extract_excludes: Vec::new(),
        };
        if !map.contains_key(&key) {
            order.push(key.clone());
        }
        map.insert(key, resolved);
    }

    order.into_iter().filter_map(|k| map.remove(&k)).collect()
}

/// Builds an OS-specific Java classpath string (`;` on Windows, `:` on Unix).
pub fn build_classpath(jar_paths: &[PathBuf]) -> String {
    let sep = if cfg!(windows) { ";" } else { ":" };
    jar_paths
        .iter()
        .map(|p| p.display().to_string())
        .collect::<Vec<_>>()
        .join(sep)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mojang::{LibraryArtifact, LibraryDownloads};

    #[test]
    fn routes_legacy_fabric_for_pre_1_14_and_fabric_for_modern() {
        assert_eq!(
            ModLoader::recommended_for_mc_version("1.8.9"),
            ModLoader::LegacyFabric
        );
        assert_eq!(
            ModLoader::recommended_for_mc_version("1.12.2"),
            ModLoader::LegacyFabric
        );
        assert_eq!(
            ModLoader::recommended_for_mc_version("1.13.2"),
            ModLoader::LegacyFabric
        );
        assert_eq!(
            ModLoader::recommended_for_mc_version("1.14"),
            ModLoader::Fabric
        );
        assert_eq!(
            ModLoader::recommended_for_mc_version("1.21.4"),
            ModLoader::Fabric
        );
        assert_eq!(
            meta_base_for_loader(ModLoader::LegacyFabric),
            LEGACY_FABRIC_META_BASE
        );
        assert_eq!(meta_base_for_loader(ModLoader::Fabric), FABRIC_META_BASE);
    }

    #[test]
    fn fabric_libraries_override_vanilla_by_group_artifact() {
        let vanilla = vec![
            MojangLibrary {
                name: "org.ow2.asm:asm:9.6".to_string(),
                url: None,
                downloads: Some(LibraryDownloads {
                    artifact: Some(LibraryArtifact {
                        path: Some("org/ow2/asm/asm/9.6/asm-9.6.jar".to_string()),
                        sha1: None,
                        size: None,
                        url: "https://libraries.minecraft.net/org/ow2/asm/asm/9.6/asm-9.6.jar"
                            .to_string(),
                    }),
                    classifiers: HashMap::new(),
                }),
                rules: Vec::new(),
                natives: None,
                extract: None,
            },
            MojangLibrary {
                name: "com.mojang:brigadier:1.3.10".to_string(),
                url: None,
                downloads: Some(LibraryDownloads {
                    artifact: Some(LibraryArtifact {
                        path: Some("com/mojang/brigadier/1.3.10/brigadier-1.3.10.jar".to_string()),
                        sha1: None,
                        size: None,
                        url: "https://libraries.minecraft.net/com/mojang/brigadier/1.3.10/brigadier-1.3.10.jar".to_string(),
                    }),
                    classifiers: HashMap::new(),
                }),
                rules: Vec::new(),
                natives: None,
                extract: None,
            },
        ];

        let fabric = vec![
            FabricLibrary {
                name: "org.ow2.asm:asm:9.7.1".to_string(),
                url: Some("https://maven.fabricmc.net/".to_string()),
                sha1: None,
                size: None,
            },
            FabricLibrary {
                name: "net.fabricmc:fabric-loader:0.16.9".to_string(),
                url: Some("https://maven.fabricmc.net/".to_string()),
                sha1: None,
                size: None,
            },
        ];

        let merged = merge_and_dedup_libraries(&vanilla, &fabric, "windows", "x86_64");
        assert_eq!(merged.len(), 3);
        let asm = merged
            .iter()
            .find(|l| l.dedup_key == "org.ow2.asm:asm")
            .unwrap();
        assert_eq!(asm.maven_name, "org.ow2.asm:asm:9.7.1");
        assert!(asm.url.starts_with("https://maven.fabricmc.net/"));
    }

    #[test]
    fn classpath_uses_platform_separator() {
        let jars = vec![PathBuf::from("a.jar"), PathBuf::from("b.jar")];
        let cp = build_classpath(&jars);
        let expected_sep = if cfg!(windows) { ";" } else { ":" };
        assert_eq!(cp, format!("a.jar{expected_sep}b.jar"));
    }
}
