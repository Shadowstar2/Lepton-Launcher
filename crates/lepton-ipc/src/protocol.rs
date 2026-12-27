use lepton_abi::{CrashReportSummary, LaunchSpec, LeptonError, Result};
use serde::{Deserialize, Serialize};
use std::io::{BufRead, Write};

/// Version of the newline-delimited JSON IPC protocol.
pub const PROTOCOL_VERSION: u32 = 1;

/// Envelope sent from `lepton-launcher` (or tooling) to `lepton-daemon`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IpcCommandEnvelope {
    pub version: u32,
    pub command: DaemonCommand,
}

impl IpcCommandEnvelope {
    pub fn new(command: DaemonCommand) -> Self {
        Self {
            version: PROTOCOL_VERSION,
            command,
        }
    }
}

/// Commands accepted by `lepton-daemon`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum DaemonCommand {
    /// Health check verifying daemon responsiveness.
    Ping,
    /// Query current supervision state.
    GetStatus,
    /// Spawn the Minecraft JVM using the supplied launch spec, supervise it,
    /// capture stdout/stderr crash logs, and exit once the JVM terminates.
    LaunchJvm { spec: LaunchSpec },
    /// Supervise an already-running Minecraft JVM PID.
    WatchPid {
        pid: u32,
        instance_name: String,
        mc_version: String,
        logs_dir: String,
    },
    /// Ask the daemon to gracefully stop the monitored JVM and exit.
    RequestShutdown,
}

/// Envelope emitted from `lepton-daemon` back to the caller.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IpcEventEnvelope {
    pub version: u32,
    pub event: DaemonEvent,
}

impl IpcEventEnvelope {
    pub fn new(event: DaemonEvent) -> Self {
        Self {
            version: PROTOCOL_VERSION,
            event,
        }
    }
}

/// Events emitted by `lepton-daemon`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum DaemonEvent {
    Ready { daemon_pid: u32 },
    Pong { daemon_pid: u32 },
    Status {
        daemon_pid: u32,
        watching_pid: Option<u32>,
    },
    JvmStarted {
        daemon_pid: u32,
        jvm_pid: u32,
        instance_name: String,
    },
    JvmExited {
        summary: CrashReportSummary,
    },
    CrashCaptured {
        report_path: String,
        exit_code: Option<i32>,
    },
    ShutdownComplete,
    Error {
        message: String,
    },
}

/// Returns the platform-appropriate local IPC endpoint name for a daemon instance.
pub fn default_ipc_endpoint(session_id: &str) -> String {
    #[cfg(windows)]
    {
        format!(r"\\.\pipe\lepton-daemon-{session_id}")
    }
    #[cfg(not(windows))]
    {
        format!("/tmp/lepton-daemon-{session_id}.sock")
    }
}

/// Writes a single newline-delimited JSON message and flushes immediately.
pub fn write_message<W: Write, T: Serialize>(writer: &mut W, msg: &T) -> Result<()> {
    let encoded = serde_json::to_string(msg)?;
    writer.write_all(encoded.as_bytes())?;
    writer.write_all(b"\n")?;
    writer.flush()?;
    Ok(())
}

/// Reads a single newline-delimited JSON message. Returns `Ok(None)` on clean EOF.
pub fn read_message<R: BufRead, T: for<'de> Deserialize<'de>>(reader: &mut R) -> Result<Option<T>> {
    let mut line = String::new();
    let bytes = reader.read_line(&mut line)?;
    if bytes == 0 {
        return Ok(None);
    }
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let parsed = serde_json::from_str(trimmed)
        .map_err(|e| LeptonError::Ipc(format!("Invalid IPC JSON frame: {e}")))?;
    Ok(Some(parsed))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn roundtrip_ping_frame() {
        let mut buf = Vec::new();
        let cmd = IpcCommandEnvelope::new(DaemonCommand::Ping);
        write_message(&mut buf, &cmd).unwrap();
        let mut cursor = Cursor::new(buf);
        let decoded: IpcCommandEnvelope = read_message(&mut cursor).unwrap().unwrap();
        assert_eq!(decoded.version, PROTOCOL_VERSION);
        assert!(matches!(decoded.command, DaemonCommand::Ping));
    }

    #[test]
    fn roundtrip_event_frame() {
        let mut buf = Vec::new();
        let evt = IpcEventEnvelope::new(DaemonEvent::Ready { daemon_pid: 4242 });
        write_message(&mut buf, &evt).unwrap();
        let mut cursor = Cursor::new(buf);
        let decoded: IpcEventEnvelope = read_message(&mut cursor).unwrap().unwrap();
        match decoded.event {
            DaemonEvent::Ready { daemon_pid } => assert_eq!(daemon_pid, 4242),
            other => panic!("unexpected event: {other:?}"),
        }
    }
}
