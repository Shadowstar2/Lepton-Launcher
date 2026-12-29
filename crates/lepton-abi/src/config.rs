use serde::{Deserialize, Serialize};

/// Default Azure Entra ID public client ID for Lepton Launcher (no client secret).
pub const DEFAULT_MSA_CLIENT_ID: &str = "1ddd72bd-4e17-44cc-b5e2-c7e4a56c70e6";

/// Discord Application ID for optional Rich Presence over local IPC.
pub const DISCORD_APP_ID: &str = "1587558153313329275";

/// Registered public client redirect URI for optional loopback PKCE flow.
pub const MSA_REDIRECT_URI: &str = "http://localhost";

/// Environment variable that overrides the default Microsoft OAuth client ID.
pub const ENV_MSA_CLIENT_ID: &str = "LEPTON_MSA_CLIENT_ID";

/// OAuth 2.0 scopes required for Xbox Live / Minecraft authentication.
pub const MSA_OAUTH_SCOPES: &str = "XboxLive.signin offline_access";

/// Target combined resident memory budget (launcher + game stack) in megabytes.
pub const TOTAL_MEMORY_BUDGET_MB: u64 = 1024;

/// Target maximum resident memory for the headless daemon in megabytes.
pub const DAEMON_MEMORY_BUDGET_MB: u64 = 5;

/// Default Minecraft version selected for new Fabric instances.
pub const DEFAULT_MC_VERSION: &str = "1.21.4";

/// Curated Fabric optimization mod slugs resolved from Modrinth (7 mods incl. `fabric-api`).
/// For Legacy Fabric (`< 1.14`), `fabric-api` is replaced with `legacy-fabric-api`.
pub const CURATED_OPTIMIZATION_MOD_SLUGS: &[(&str, &str)] = &[
    ("fabric-api", "Core Fabric API hooks & mod compatibility"),
    ("sodium", "Rendering pipeline optimization"),
    ("lithium", "Game logic, physics & tick optimization"),
    ("ferrite-core", "Memory usage reduction"),
    ("modernfix", "RAM & load-time optimizations"),
    ("immediatelyfast", "UI & immediate-mode rendering optimization"),
    ("entityculling", "Hidden entity rendering culling"),
];

/// Modrinth slug for the Legacy Fabric API (`< 1.14`, e.g., `1.8.9`).
pub const LEGACY_FABRIC_API_SLUG: &str = "legacy-fabric-api";

/// Resolves the active Microsoft OAuth client ID from `LEPTON_MSA_CLIENT_ID`
/// or falls back to `DEFAULT_MSA_CLIENT_ID`.
pub fn resolve_msa_client_id() -> String {
    std::env::var(ENV_MSA_CLIENT_ID)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| DEFAULT_MSA_CLIENT_ID.to_string())
}

/// Top-level launcher configuration persisted to disk.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LauncherConfig {
    pub default_mc_version: String,
    pub developer_mode: bool,
    pub developer_username: String,
    /// Saved offline account usernames managed in the `Accounts` tab (gated behind Offline Mode).
    #[serde(default)]
    pub offline_accounts: Vec<String>,
    /// Optional global max heap (MB) configured via the Settings RAM slider.
    /// When `None`, Lepton Launcher uses the soft `< 1 GB` auto-tuned default.
    #[serde(default)]
    pub global_ram_mb: Option<u64>,
    pub danger_zone: DangerZoneConfig,
    pub close_on_launch: bool,
    /// Optional Discord Rich Presence over local IPC (default `true`).
    #[serde(default = "default_true")]
    pub discord_rpc_enabled: bool,
    /// Automatically check GitHub Releases for newer versions on startup (default `true`).
    #[serde(default = "default_true")]
    pub check_for_updates: bool,
    /// Optional release tag skipped by the user (e.g., `"v1.1.0"`).
    #[serde(default)]
    pub skipped_update_version: Option<String>,
}

fn default_true() -> bool {
    true
}

impl Default for LauncherConfig {
    fn default() -> Self {
        Self {
            default_mc_version: DEFAULT_MC_VERSION.to_string(),
            developer_mode: false,
            developer_username: "LeptonDev".to_string(),
            offline_accounts: Vec::new(),
            global_ram_mb: None,
            danger_zone: DangerZoneConfig::default(),
            close_on_launch: true,
            discord_rpc_enabled: true,
            check_for_updates: true,
            skipped_update_version: None,
        }
    }
}

/// Advanced JVM & RAM overrides hidden behind the guardrailed Danger Zone.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DangerZoneConfig {
    /// Whether the user has explicitly acknowledged the Danger Zone warning.
    pub acknowledged: bool,
    /// Optional explicit max heap override in MB (`-Xmx`).
    pub max_heap_mb_override: Option<u64>,
    /// Optional explicit min heap override in MB (`-Xms`).
    pub min_heap_mb_override: Option<u64>,
    /// Additional/custom JVM flags entered by the user (space-separated).
    pub custom_jvm_flags: String,
    /// When true, omits Lepton's curated GC/safety JVM flags.
    pub disable_safety_flags: bool,
    /// Optional custom path to a `java` executable.
    pub custom_java_path: String,
}
