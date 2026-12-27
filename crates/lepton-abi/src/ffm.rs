//! Java Foreign Function & Memory (FFM) companion bridge contract definitions.
//!
//! These ABI definitions establish the versioned handshake and telemetry layout
//! shared between the Rust launcher/daemon and an optional Java 22+ FFM companion
//! mod/agent without requiring JNI boilerplate.

use serde::{Deserialize, Serialize};

/// Current ABI version for the Lepton FFM companion bridge.
pub const LEPTON_FFM_ABI_VERSION: u32 = 1;

/// Magic header identifying Lepton FFM binary/control frames.
pub const LEPTON_FFM_MAGIC: &[u8; 4] = b"LPTN";

/// Exported symbol names reserved for the native companion library.
pub mod symbols {
    pub const GET_ABI_VERSION: &str = "lepton_ffm_abi_version";
    pub const SUBMIT_TELEMETRY: &str = "lepton_ffm_submit_telemetry";
    pub const NOTIFY_SHUTDOWN: &str = "lepton_ffm_notify_shutdown";
}

/// C-ABI snapshot struct passed across the Java FFM boundary.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LeptonFfmMemoryFrame {
    pub abi_version: u32,
    pub process_pid: u32,
    pub heap_used_bytes: u64,
    pub heap_committed_bytes: u64,
    pub rss_bytes: u64,
    pub gc_pause_ms_last: u32,
    pub flags: u32,
}

/// High-level descriptor serialized into launch metadata for companion tooling.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FfmBridgeDescriptor {
    pub abi_version: u32,
    pub enabled: bool,
    pub control_pipe: Option<String>,
    pub expected_java_major: u32,
}

impl Default for FfmBridgeDescriptor {
    fn default() -> Self {
        Self {
            abi_version: LEPTON_FFM_ABI_VERSION,
            enabled: false,
            control_pipe: None,
            expected_java_major: 22,
        }
    }
}
