//! Silent, non-blocking Discord Rich Presence worker for `lepton-launcher`.

use discord_rich_presence::{activity, DiscordIpc, DiscordIpcClient};
use lepton_abi::DISCORD_APP_ID;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// Handle owning the optional background Discord IPC thread.
/// Dropping or calling [`stop`] clears presence and closes IPC cleanly.
pub struct DiscordRpcHandle {
    stop_flag: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
}

impl DiscordRpcHandle {
    /// Starts silently advertising `"In Launcher"` / `"Browsing instances"`.
    pub fn start_in_launcher() -> Self {
        let stop_flag = Arc::new(AtomicBool::new(false));
        let worker_stop = Arc::clone(&stop_flag);
        let join = thread::spawn(move || run_launcher_presence(worker_stop));
        Self {
            stop_flag,
            join: Some(join),
        }
    }

    /// Signals the worker to clear presence, close IPC, and exits cleanly.
    pub fn stop(mut self) {
        self.shutdown();
    }

    fn shutdown(&mut self) {
        self.stop_flag.store(true, Ordering::SeqCst);
        if let Some(handle) = self.join.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for DiscordRpcHandle {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn run_launcher_presence(stop: Arc<AtomicBool>) {
    let mut client = DiscordIpcClient::new(DISCORD_APP_ID);
    let mut connected = false;
    let mut next_retry = Instant::now();

    while !stop.load(Ordering::SeqCst) {
        if !connected && Instant::now() >= next_retry {
            if client.connect().is_ok() {
                let payload = activity::Activity::new()
                    .details("In Launcher")
                    .state("Browsing instances")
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
