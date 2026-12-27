use lepton_abi::{LaunchSpec, LeptonError, Result};
use lepton_ipc::{
    read_message, write_message, DaemonCommand, DaemonEvent, IpcCommandEnvelope, IpcEventEnvelope,
};
use std::io::BufReader;
use std::path::PathBuf;
use std::process::{Command, Stdio};

/// Locates the sibling `lepton-daemon` executable next to `lepton-launcher`,
/// falling back to `PATH`.
pub fn locate_daemon_binary() -> PathBuf {
    let exe_name = if cfg!(windows) {
        "lepton-daemon.exe"
    } else {
        "lepton-daemon"
    };
    if let Ok(current) = std::env::current_exe() {
        if let Some(dir) = current.parent() {
            let candidate = dir.join(exe_name);
            if candidate.exists() {
                return candidate;
            }
        }
    }
    PathBuf::from(exe_name)
}

/// Spawns `lepton-daemon`, performs the stdio JSON handshake, sends `LaunchJvm`,
/// waits for `JvmStarted`, and disconnects cleanly so the GUI process can exit
/// with zero resident overhead.
pub fn spawn_and_handoff(spec: LaunchSpec) -> Result<u32> {
    let daemon_path = locate_daemon_binary();
    let mut cmd = Command::new(&daemon_path);
    cmd.arg("--ipc-stdio")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());

    let mut child = cmd.spawn().map_err(|e| {
        LeptonError::Daemon(format!(
            "Could not launch lepton-daemon at '{}': {e}",
            daemon_path.display()
        ))
    })?;

    let mut stdin = child
        .stdin
        .take()
        .ok_or_else(|| LeptonError::Daemon("Failed to open stdin pipe to daemon".to_string()))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| LeptonError::Daemon("Failed to open stdout pipe to daemon".to_string()))?;
    let mut reader = BufReader::new(stdout);

    // Wait for daemon Ready frame.
    let ready: IpcEventEnvelope = read_message(&mut reader)?
        .ok_or_else(|| LeptonError::Daemon("Daemon exited before sending Ready".to_string()))?;
    if !matches!(ready.event, DaemonEvent::Ready { .. }) {
        return Err(LeptonError::Daemon(format!(
            "Unexpected initial daemon event: {:?}",
            ready.event
        )));
    }

    // Send LaunchJvm command.
    write_message(
        &mut stdin,
        &IpcCommandEnvelope::new(DaemonCommand::LaunchJvm { spec }),
    )?;
    // Close stdin immediately; daemon transitions into independent supervision.
    drop(stdin);

    // Wait for JvmStarted or Error so the GUI only exits after confirming handoff.
    let reply: IpcEventEnvelope = read_message(&mut reader)?
        .ok_or_else(|| LeptonError::Daemon("Daemon closed stdout before JvmStarted".to_string()))?;
    match reply.event {
        DaemonEvent::JvmStarted { jvm_pid, .. } => Ok(jvm_pid),
        DaemonEvent::Error { message } => Err(LeptonError::Daemon(message)),
        other => Err(LeptonError::Daemon(format!(
            "Unexpected daemon handoff response: {other:?}"
        ))),
    }
}
