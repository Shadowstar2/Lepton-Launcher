//! Tiny headless supervisor daemon for Lepton Launcher.
//!
//! Designed to stay well under 5 MB RSS: zero async runtime, zero HTTP stack,
//! zero GUI dependencies. Receives a JSON-line IPC command over stdin (or CLI
//! `--watch-pid`), monitors the Minecraft JVM PID, captures crash logs to disk,
//! and exits cleanly when the game closes.

use discord_rich_presence::{activity, DiscordIpc, DiscordIpcClient};
use lepton_abi::{CrashReportSummary, LaunchSpec, DISCORD_APP_ID};
use lepton_ipc::{
    read_message, write_message, DaemonCommand, DaemonEvent, IpcCommandEnvelope, IpcEventEnvelope,
};
use std::collections::VecDeque;
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const MAX_TAIL_LINES: usize = 250;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if let Err(err) = run(&args) {
        let _ = write_message(
            &mut io::stdout().lock(),
            &IpcEventEnvelope::new(DaemonEvent::Error {
                message: err.to_string(),
            }),
        );
        eprintln!("lepton-daemon error: {err}");
        std::process::exit(1);
    }
}

fn run(args: &[String]) -> Result<(), String> {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!(
            "lepton-daemon {}\n\
             Usage:\n  \
             lepton-daemon --ipc-stdio\n  \
             lepton-daemon --watch-pid <PID> --logs-dir <DIR> [--instance <NAME>] [--mc-version <VER>]",
            env!("CARGO_PKG_VERSION")
        );
        return Ok(());
    }

    if let Some(pid) = arg_value(args, "--watch-pid") {
        let pid: u32 = pid
            .parse()
            .map_err(|_| format!("Invalid PID value: {pid}"))?;
        let logs_dir = arg_value(args, "--logs-dir")
            .unwrap_or_else(|| "logs".to_string());
        let instance = arg_value(args, "--instance")
            .unwrap_or_else(|| "Default".to_string());
        let mc_version = arg_value(args, "--mc-version")
            .unwrap_or_else(|| "unknown".to_string());
        let summary = watch_existing_pid(pid, &instance, &mc_version, Path::new(&logs_dir), false)?;
        let _ = write_exit_summary(Path::new(&logs_dir), &summary);
        return Ok(());
    }

    // Default mode: stdio newline-delimited JSON IPC loop.
    run_ipc_stdio()
}

fn arg_value(args: &[String], flag: &str) -> Option<String> {
    let idx = args.iter().position(|a| a == flag)?;
    args.get(idx + 1).cloned()
}

fn run_ipc_stdio() -> Result<(), String> {
    let daemon_pid = std::process::id();
    let stdout = io::stdout();
    let mut out = stdout.lock();
    write_message(&mut out, &IpcEventEnvelope::new(DaemonEvent::Ready { daemon_pid }))
        .map_err(|e| e.to_string())?;
    drop(out);

    let stdin = io::stdin();
    let mut reader = BufReader::new(stdin.lock());

    while let Some(envelope) =
        read_message::<_, IpcCommandEnvelope>(&mut reader).map_err(|e| e.to_string())?
    {
        match envelope.command {
            DaemonCommand::Ping => {
                emit(&DaemonEvent::Pong { daemon_pid });
            }
            DaemonCommand::GetStatus => {
                emit(&DaemonEvent::Status {
                    daemon_pid,
                    watching_pid: None,
                });
            }
            DaemonCommand::RequestShutdown => {
                emit(&DaemonEvent::ShutdownComplete);
                return Ok(());
            }
            DaemonCommand::LaunchJvm { spec } => {
                // Close stdin IPC dependency before long-running JVM wait so parent GUI
                // can exit immediately without breaking our supervision loop.
                drop(reader);
                let summary = launch_and_supervise(&spec, daemon_pid)?;
                if let Some(ref report) = summary.report_path {
                    emit(&DaemonEvent::CrashCaptured {
                        report_path: report.clone(),
                        exit_code: summary.exit_code,
                    });
                }
                emit(&DaemonEvent::JvmExited { summary });
                return Ok(());
            }
            DaemonCommand::WatchPid {
                pid,
                instance_name,
                mc_version,
                logs_dir,
            } => {
                drop(reader);
                emit(&DaemonEvent::JvmStarted {
                    daemon_pid,
                    jvm_pid: pid,
                    instance_name: instance_name.clone(),
                });
                let summary = watch_existing_pid(
                    pid,
                    &instance_name,
                    &mc_version,
                    Path::new(&logs_dir),
                    true,
                )?;
                if let Some(ref report) = summary.report_path {
                    emit(&DaemonEvent::CrashCaptured {
                        report_path: report.clone(),
                        exit_code: summary.exit_code,
                    });
                }
                emit(&DaemonEvent::JvmExited { summary });
                return Ok(());
            }
        }
    }

    Ok(())
}

fn emit(event: &DaemonEvent) {
    let stdout = io::stdout();
    let mut lock = stdout.lock();
    // Parent GUI is allowed to exit immediately after JvmStarted; ignore broken pipe.
    let _ = write_message(&mut lock, &IpcEventEnvelope::new(event.clone()));
}

fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn launch_and_supervise(spec: &LaunchSpec, daemon_pid: u32) -> Result<CrashReportSummary, String> {
    let logs_dir = PathBuf::from(&spec.logs_dir);
    fs::create_dir_all(&logs_dir).map_err(|e| format!("Failed to create logs dir: {e}"))?;
    fs::create_dir_all(&spec.game_dir).map_err(|e| format!("Failed to create game dir: {e}"))?;

    let started_at = now_unix_secs();
    let session_log_path = logs_dir.join("latest-session.log");
    let mut log_file = File::create(&session_log_path)
        .map_err(|e| format!("Failed to create session log: {e}"))?;
    let heap_summary: Vec<&str> = spec
        .jvm_args
        .iter()
        .filter(|a| a.starts_with("-Xms") || a.starts_with("-Xmx"))
        .map(String::as_str)
        .collect();
    let _ = writeln!(
        log_file,
        "[LEPTON] Launching '{}' | java={} | heap={}",
        spec.instance_name,
        spec.java_executable,
        if heap_summary.is_empty() {
            "(default)".to_string()
        } else {
            heap_summary.join(" ")
        }
    );
    let log_writer = Arc::new(Mutex::new(log_file));
    let tail_buf = Arc::new(Mutex::new(VecDeque::<String>::with_capacity(MAX_TAIL_LINES)));

    let mut cmd = Command::new(&spec.java_executable);
    cmd.current_dir(&spec.game_dir)
        .args(&spec.jvm_args)
        .arg(&spec.main_class)
        .args(&spec.game_args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed to spawn JVM ({}): {e}", spec.java_executable))?;

    let jvm_pid = child.id();
    emit(&DaemonEvent::JvmStarted {
        daemon_pid,
        jvm_pid,
        instance_name: spec.instance_name.clone(),
    });

    // Optional silent Discord Rich Presence thread while the JVM is active.
    let rpc_stop = Arc::new(AtomicBool::new(false));
    let rpc_thread = if spec.discord_rpc_enabled {
        let stop = Arc::clone(&rpc_stop);
        let details = format!(
            "Playing Minecraft {} {}",
            spec.mc_version,
            spec.loader.display_name()
        );
        let start_ts = (started_at as i64).saturating_mul(1000);
        Some(thread::spawn(move || {
            run_playing_presence(stop, &details, start_ts);
        }))
    } else {
        None
    };

    let stdout_thread = child.stdout.take().map(|pipe| {
        let log_writer = Arc::clone(&log_writer);
        let tail_buf = Arc::clone(&tail_buf);
        thread::spawn(move || pump_stream(pipe, "[OUT]", log_writer, tail_buf))
    });

    let stderr_thread = child.stderr.take().map(|pipe| {
        let log_writer = Arc::clone(&log_writer);
        let tail_buf = Arc::clone(&tail_buf);
        thread::spawn(move || pump_stream(pipe, "[ERR]", log_writer, tail_buf))
    });

    let status = child
        .wait()
        .map_err(|e| format!("Failed waiting for JVM PID {jvm_pid}: {e}"))?;
    let ended_at = now_unix_secs();

    rpc_stop.store(true, Ordering::SeqCst);
    if let Some(h) = rpc_thread {
        let _ = h.join();
    }

    if let Some(h) = stdout_thread {
        let _ = h.join();
    }
    if let Some(h) = stderr_thread {
        let _ = h.join();
    }

    let exit_code = status.code();
    let crashed = !status.success();
    let tail_lines: Vec<String> = tail_buf
        .lock()
        .map(|b| b.iter().cloned().collect())
        .unwrap_or_default();

    let report_path = if crashed {
        write_crash_report(
            &logs_dir,
            &spec.instance_name,
            &spec.mc_version,
            jvm_pid,
            exit_code,
            started_at,
            ended_at,
            &tail_lines,
        )
        .ok()
        .map(|p| p.display().to_string())
    } else {
        None
    };

    let summary = CrashReportSummary {
        instance_name: spec.instance_name.clone(),
        mc_version: spec.mc_version.clone(),
        jvm_pid,
        exit_code,
        crashed,
        started_at_unix_secs: started_at,
        ended_at_unix_secs: ended_at,
        duration_secs: ended_at.saturating_sub(started_at),
        report_path,
        tail_lines,
    };
    let _ = write_exit_summary(&logs_dir, &summary);
    Ok(summary)
}

fn run_playing_presence(stop: Arc<AtomicBool>, details: &str, started_at: i64) {
    let mut client = DiscordIpcClient::new(DISCORD_APP_ID);
    let mut connected = false;
    let mut next_retry = Instant::now();

    while !stop.load(Ordering::SeqCst) {
        if !connected && Instant::now() >= next_retry {
            if client.connect().is_ok() {
                let payload = activity::Activity::new()
                    .details(details)
                    .state("Lepton Launcher")
                    .timestamps(activity::Timestamps::new().start(started_at))
                    .assets(
                        activity::Assets::new()
                            .large_image("lepton_logo")
                            .large_text("Lepton Launcher"),
                    );
                if client.set_activity(payload).is_ok() {
                    connected = true;
                } else {
                    let _ = client.close();
                    next_retry = Instant::now() + Duration::from_secs(10);
                }
            } else {
                next_retry = Instant::now() + Duration::from_secs(10);
            }
        }
        thread::sleep(Duration::from_millis(250));
    }

    if connected {
        let _ = client.clear_activity();
        let _ = client.close();
    }
}

fn pump_stream<R: io::Read>(
    stream: R,
    prefix: &str,
    log_file: Arc<Mutex<File>>,
    tail: Arc<Mutex<VecDeque<String>>>,
) {
    let reader = BufReader::new(stream);
    for line in reader.lines().map_while(Result::ok) {
        let formatted = format!("{prefix} {line}");
        if let Ok(mut f) = log_file.lock() {
            let _ = writeln!(f, "{formatted}");
        }
        if let Ok(mut buf) = tail.lock() {
            if buf.len() >= MAX_TAIL_LINES {
                buf.pop_front();
            }
            buf.push_back(formatted);
        }
    }
}

fn watch_existing_pid(
    pid: u32,
    instance_name: &str,
    mc_version: &str,
    logs_dir: &Path,
    emit_ready_hint: bool,
) -> Result<CrashReportSummary, String> {
    fs::create_dir_all(logs_dir).map_err(|e| format!("Failed to create logs dir: {e}"))?;
    let started_at = now_unix_secs();
    let _ = emit_ready_hint;
    let exit_code = wait_for_pid_exit(pid);
    let ended_at = now_unix_secs();
    let crashed = matches!(exit_code, Some(c) if c != 0);
    let report_path = if crashed {
        write_crash_report(
            logs_dir,
            instance_name,
            mc_version,
            pid,
            exit_code,
            started_at,
            ended_at,
            &["Monitored existing PID without attached stdout/stderr pipes.".to_string()],
        )
        .ok()
        .map(|p| p.display().to_string())
    } else {
        None
    };

    let summary = CrashReportSummary {
        instance_name: instance_name.to_string(),
        mc_version: mc_version.to_string(),
        jvm_pid: pid,
        exit_code,
        crashed,
        started_at_unix_secs: started_at,
        ended_at_unix_secs: ended_at,
        duration_secs: ended_at.saturating_sub(started_at),
        report_path,
        tail_lines: Vec::new(),
    };
    let _ = write_exit_summary(logs_dir, &summary);
    Ok(summary)
}

#[cfg(windows)]
fn wait_for_pid_exit(pid: u32) -> Option<i32> {
    use windows_sys::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
    use windows_sys::Win32::System::Threading::{
        GetExitCodeProcess, OpenProcess, WaitForSingleObject, INFINITE,
        PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
    };

    unsafe {
        let handle = OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return None;
        }
        let wait_res = WaitForSingleObject(handle, INFINITE);
        let mut exit_code: u32 = 0;
        let got_code = if wait_res == WAIT_OBJECT_0 {
            GetExitCodeProcess(handle, &mut exit_code) != 0
        } else {
            false
        };
        CloseHandle(handle);
        if got_code {
            Some(exit_code as i32)
        } else {
            None
        }
    }
}

#[cfg(not(windows))]
fn wait_for_pid_exit(pid: u32) -> Option<i32> {
    // Minimal zero-dependency polling fallback on Unix platforms.
    loop {
        let alive = Command::new("kill")
            .args(["-0", &pid.to_string()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if !alive {
            return None;
        }
        thread::sleep(Duration::from_millis(500));
    }
}

#[allow(clippy::too_many_arguments)]
fn write_crash_report(
    logs_dir: &Path,
    instance_name: &str,
    mc_version: &str,
    jvm_pid: u32,
    exit_code: Option<i32>,
    started_at: u64,
    ended_at: u64,
    tail_lines: &[String],
) -> io::Result<PathBuf> {
    let crash_dir = logs_dir.join("crash-reports");
    fs::create_dir_all(&crash_dir)?;
    let path = crash_dir.join(format!("crash-report-{ended_at}-pid{jvm_pid}.log"));
    let mut f = File::create(&path)?;
    writeln!(f, "=== Lepton Launcher Crash Report ===")?;
    writeln!(f, "Instance: {instance_name}")?;
    writeln!(f, "Minecraft Version: {mc_version}")?;
    writeln!(f, "JVM PID: {jvm_pid}")?;
    writeln!(f, "Exit Code: {:?}", exit_code)?;
    writeln!(f, "Started (unix): {started_at}")?;
    writeln!(f, "Ended (unix): {ended_at}")?;
    writeln!(f, "Duration (secs): {}", ended_at.saturating_sub(started_at))?;
    writeln!(f, "------------------------------------")?;
    for line in tail_lines {
        writeln!(f, "{line}")?;
    }
    Ok(path)
}

fn write_exit_summary(logs_dir: &Path, summary: &CrashReportSummary) -> io::Result<()> {
    let path = logs_dir.join("latest-exit.json");
    let json = serde_json::to_string_pretty(summary).map_err(io::Error::other)?;
    fs::write(path, json)
}
