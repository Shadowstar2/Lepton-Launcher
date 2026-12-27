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

/// Resolved Modrinth artifact metadata with pinned checksums.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResolvedMod {
    pub slug: String,
    pub purpose: String,
    pub status: ModStatus,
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

/// Metadata persisted per Fabric instance (`instance.json`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstanceConfig {
    pub id: String,
    pub name: String,
    pub mc_version: String,
    pub fabric_loader_version: Option<String>,
    pub game_dir: String,
    pub mods: Vec<ResolvedMod>,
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
