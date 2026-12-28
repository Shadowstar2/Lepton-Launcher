use lepton_abi::{LaunchSpec, LeptonError, Result};
use lepton_ipc::{
    read_message, write_message, DaemonCommand, DaemonEvent, IpcCommandEnvelope, IpcEventEnvelope,
};
use std::io::BufReader;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};

/// Attempts to terminate a running game JVM (and any child processes) by PID.
pub fn terminate_process(pid: u32) -> Result<()> {
    #[cfg(windows)]
    {
        let status = Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map_err(|e| LeptonError::Daemon(format!("Failed to run taskkill for PID {pid}: {e}")))?;
        if !status.success() {
            return Err(LeptonError::Daemon(format!(
                "Could not terminate PID {pid} (may already have exited)."
            )));
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let status = Command::new("kill")
            .args(["-TERM", &pid.to_string()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map_err(|e| LeptonError::Daemon(format!("Failed to run kill for PID {pid}: {e}")))?;
        if !status.success() {
            return Err(LeptonError::Daemon(format!(
                "Could not terminate PID {pid} (may already have exited)."
            )));
        }
        Ok(())
    }
}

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
    let cancel = AtomicBool::new(false);
    spawn_and_handoff_cancellable(spec, &cancel)
}

/// Cancellable variant of [`spawn_and_handoff`]. If `cancel` is triggered before
/// handoff completes, kills the daemon/JVM cleanly and returns a cancellation error.
pub fn spawn_and_handoff_cancellable(spec: LaunchSpec, cancel: &AtomicBool) -> Result<u32> {
    if cancel.load(Ordering::SeqCst) {
        return Err(LeptonError::Daemon("Launch canceled".to_string()));
    }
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

    if cancel.load(Ordering::SeqCst) {
        let _ = child.kill();
        let _ = child.wait();
        return Err(LeptonError::Daemon("Launch canceled".to_string()));
    }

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

    if cancel.load(Ordering::SeqCst) {
        let _ = child.kill();
        let _ = child.wait();
        return Err(LeptonError::Daemon("Launch canceled".to_string()));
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
        DaemonEvent::JvmStarted { jvm_pid, .. } => {
            if cancel.load(Ordering::SeqCst) {
                let _ = terminate_process(jvm_pid);
                return Err(LeptonError::Daemon("Launch canceled".to_string()));
            }
            Ok(jvm_pid)
        }
        DaemonEvent::Error { message } => Err(LeptonError::Daemon(message)),
        other => Err(LeptonError::Daemon(format!(
            "Unexpected daemon handoff response: {other:?}"
        ))),
    }
}
