use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Authentication mode for the active player session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuthMode {
    Microsoft,
    DeveloperOffline,
}

/// Active player session passed into the Minecraft launch command.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccountSession {
    pub mode: AuthMode,
    pub username: String,
    pub uuid: Uuid,
    /// Minecraft access token (empty/sentinel for offline Developer Mode).
    pub access_token: String,
    /// Optional OAuth refresh token persisted securely for Microsoft accounts.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refresh_token: Option<String>,
    /// Optional UTC expiration timestamp (RFC 3339).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expires_at_rfc3339: Option<String>,
}

/// Mojang `version_manifest_v2.json` top-level structure.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VersionManifest {
    pub latest: LatestVersions,
    pub versions: Vec<VersionSummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LatestVersions {
    pub release: String,
    pub snapshot: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VersionSummary {
    pub id: String,
    #[serde(rename = "type")]
    pub version_type: String,
    pub url: String,
    pub time: String,
    #[serde(rename = "releaseTime")]
    pub release_time: String,
    #[serde(default)]
    pub sha1: Option<String>,
}

/// Mod loader family for a Prism-style instance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ModLoader {
    #[default]
    Fabric,
    LegacyFabric,
    Vanilla,
}

impl ModLoader {
    /// Human-readable loader label shown in UI badges.
    pub fn display_name(&self) -> &'static str {
        match self {
            ModLoader::Fabric => "Fabric",
            ModLoader::LegacyFabric => "Legacy Fabric",
            ModLoader::Vanilla => "Vanilla",
        }
    }

    /// Automatically selects the appropriate loader family for a Minecraft version:
    /// `>= 1.14` routes to Fabric; `< 1.14` (e.g., `1.8.9`, `1.12.2`) routes to Legacy Fabric.
    pub fn recommended_for_mc_version(mc_version: &str) -> Self {
        let mut parts = mc_version.trim().split('.');
        let Some(major) = parts.next().and_then(|p| p.parse::<u32>().ok()) else {
            return ModLoader::Fabric;
        };
        let minor = parts
            .next()
            .and_then(|p| {
                let digits: String = p.chars().take_while(|c| c.is_ascii_digit()).collect();
                digits.parse::<u32>().ok()
            })
            .unwrap_or(0);
        if major == 1 && minor < 14 {
            ModLoader::LegacyFabric
        } else {
            ModLoader::Fabric
        }
    }

    /// Modrinth loader filter tag when searching/resolving mods.
    pub fn modrinth_loader_tag(&self) -> Option<&'static str> {
        match self {
            ModLoader::Fabric | ModLoader::LegacyFabric => Some("fabric"),
            ModLoader::Vanilla => None,
        }
    }
}

/// Fabric Meta loader version entry.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FabricLoaderVersion {
    pub separator: String,
    pub build: u32,
    pub maven: String,
    pub version: String,
    pub stable: bool,
}

/// Static descriptor for a curated optimization mod.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModSpec {
    pub slug: String,
    pub purpose: String,
}

/// Lifecycle state of a curated mod inside an instance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModStatus {
    NotChecked,
    Resolved,
    Verified,
    Incompatible,
    Error,
}

fn default_true() -> bool {
    true
}

/// Resolved Modrinth artifact metadata with pinned checksums.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResolvedMod {
    pub slug: String,
    pub purpose: String,
    pub status: ModStatus,
    #[serde(default = "default_true")]
    pub enabled: bool,
    pub project_id: Option<String>,
    pub version_id: Option<String>,
    pub version_number: Option<String>,
    pub file_name: Option<String>,
    pub download_url: Option<String>,
    pub sha1: Option<String>,
    pub sha512: Option<String>,
    pub size_bytes: Option<u64>,
    pub message: Option<String>,
}

impl ResolvedMod {
    pub fn pending(slug: impl Into<String>, purpose: impl Into<String>) -> Self {
        Self {
            slug: slug.into(),
            purpose: purpose.into(),
            status: ModStatus::NotChecked,
            enabled: true,
            project_id: None,
            version_id: None,
            version_number: None,
            file_name: None,
            download_url: None,
            sha1: None,
            sha512: None,
            size_bytes: None,
            message: None,
        }
    }
}

/// Live Modrinth search result displayed in the 1-click Mod Browser.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModSearchHit {
    pub project_id: String,
    pub slug: String,
    pub title: String,
    pub description: String,
    pub author: String,
    pub downloads: u64,
    #[serde(default)]
    pub categories: Vec<String>,
    #[serde(default)]
    pub icon_url: Option<String>,
}

/// Local JAR entry discovered in `<game_dir>/mods/` (supports `.jar` and `.jar.disabled`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstalledModEntry {
    pub file_name: String,
    pub enabled: bool,
    pub size_bytes: u64,
    pub path: String,
}

/// Content type managed per instance (shared across uninstall, local import, and UI).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContentKind {
    Mod,
    Shader,
    ResourcePack,
}

impl ContentKind {
    pub fn title(&self) -> &'static str {
        match self {
            ContentKind::Mod => "Mod",
            ContentKind::Shader => "Shader",
            ContentKind::ResourcePack => "Resource Pack",
        }
    }

    pub fn plural_title(&self) -> &'static str {
        match self {
            ContentKind::Mod => "Mods",
            ContentKind::Shader => "Shaders",
            ContentKind::ResourcePack => "Resource Packs",
        }
    }

    pub fn subdir(&self) -> &'static str {
        match self {
            ContentKind::Mod => "mods",
            ContentKind::Shader => "shaderpacks",
            ContentKind::ResourcePack => "resourcepacks",
        }
    }

    pub fn allowed_extension(&self) -> &'static str {
        match self {
            ContentKind::Mod => "jar",
            ContentKind::Shader | ContentKind::ResourcePack => "zip",
        }
    }
}

/// Prism-style metadata persisted per instance (`instance.json`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstanceConfig {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(alias = "mc_version")]
    pub minecraft_version: String,
    #[serde(default)]
    pub loader: ModLoader,
    #[serde(default, alias = "fabric_loader_version")]
    pub loader_version: Option<String>,
    pub game_dir: String,
    #[serde(default)]
    pub mods: Vec<ResolvedMod>,
    #[serde(default)]
    pub last_played: Option<u64>,
    #[serde(default)]
    pub total_playtime: u64,
    /// Optional per-instance max heap override in MB (`-Xmx`), overriding the global RAM slider.
    #[serde(default)]
    pub max_heap_mb_override: Option<u64>,
    /// Whether optional shaderpacks are enabled for this instance (default `false`).
    #[serde(default)]
    pub allow_shaders: bool,
}

/// Host memory snapshot used for safe heap tuning and Danger Zone validation.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct SystemMemoryInfo {
    pub total_mb: u64,
    pub available_mb: u64,
}

/// Validated JVM memory/GC/runtime settings.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JvmSettings {
    pub java_executable: String,
    pub java_major_version: u32,
    pub min_heap_mb: u64,
    pub max_heap_mb: u64,
    pub gc_profile: GcProfile,
    pub args: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GcProfile {
    LowRamG1,
    Zgc,
    Custom,
}

/// Validation result for Danger Zone overrides.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct JvmValidationReport {
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
}

impl JvmValidationReport {
    pub fn is_valid(&self) -> bool {
        self.errors.is_empty()
    }
}

/// Full specification handed from `lepton-launcher` to `lepton-daemon`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LaunchSpec {
    pub instance_id: String,
    pub instance_name: String,
    pub mc_version: String,
    #[serde(default)]
    pub loader: ModLoader,
    pub fabric_loader_version: Option<String>,
    pub game_dir: String,
    pub logs_dir: String,
    pub java_executable: String,
    pub jvm_args: Vec<String>,
    pub main_class: String,
    pub game_args: Vec<String>,
    pub player_name: String,
    pub player_uuid: Uuid,
    pub auth_mode: AuthMode,
    #[serde(default)]
    pub discord_rpc_enabled: bool,
}

/// Structured summary written by `lepton-daemon` when the JVM exits.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CrashReportSummary {
    pub instance_name: String,
    pub mc_version: String,
    pub jvm_pid: u32,
    pub exit_code: Option<i32>,
    pub crashed: bool,
    pub started_at_unix_secs: u64,
    pub ended_at_unix_secs: u64,
    pub duration_secs: u64,
    pub report_path: Option<String>,
    pub tail_lines: Vec<String>,
}
