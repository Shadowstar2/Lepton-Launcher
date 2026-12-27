use thiserror::Error;

pub type Result<T> = std::result::Result<T, LeptonError>;

/// Unified error enum shared across Lepton Launcher crates.
#[derive(Debug, Error)]
pub enum LeptonError {
    #[error(
        "Mojang AppID allowlist review is still pending (HTTP 403 from login_with_xbox). \
         Use Developer Mode in the bottom-right corner to test offline launches while approval completes."
    )]
    MojangAllowlistPending,

    #[error("Authentication failed: {0}")]
    Auth(String),

    #[error("Xbox Live / XSTS error ({code}): {message}")]
    Xsts { code: u64, message: String },

    #[error("OAuth device flow timed out or was cancelled: {0}")]
    DeviceFlowExpired(String),

    #[error("HTTP request failed: {0}")]
    Http(String),

    #[error("Hash verification failed for {artifact}: expected {expected}, got {actual}")]
    HashMismatch {
        artifact: String,
        expected: String,
        actual: String,
    },

    #[error("Modrinth API error: {0}")]
    Modrinth(String),

    #[error("Fabric metadata error: {0}")]
    Fabric(String),

    #[error("Mojang metadata error: {0}")]
    Mojang(String),

    #[error("Invalid JVM configuration: {0}")]
    InvalidJvmConfig(String),

    #[error("Java runtime error: {0}")]
    JavaNotFound(String),

    #[error("IPC error: {0}")]
    Ipc(String),

    #[error("Daemon error: {0}")]
    Daemon(String),

    #[error("Serialization error: {0}")]
    Serialization(#[from] serde_json::Error),

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}
