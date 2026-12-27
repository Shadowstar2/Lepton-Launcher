use std::sync::mpsc::{self, Receiver, Sender};

use eframe::egui::{self, Color32, RichText, ViewportCommand};
use lepton_abi::{
    resolve_msa_client_id, AccountSession, AuthMode, InstanceConfig, LauncherConfig, LeptonError,
    ModStatus, ResolvedMod, SystemMemoryInfo, DAEMON_MEMORY_BUDGET_MB, TOTAL_MEMORY_BUDGET_MB,
};
use lepton_core::auth::{offline_session, offline_uuid, AuthClient, DeviceCodeResponse};
use lepton_core::fabric::FabricClient;
use lepton_core::handoff::spawn_and_handoff;
use lepton_core::instance::{
    load_config, load_or_create_default_instance, prepare_full_boot_spec, save_config,
    save_instance,
};
use lepton_core::jvm::{
    build_jvm_settings, detect_system_memory, probe_java_version, recommended_heap_mb,
    resolve_java_executable, validate_danger_zone,
};
use lepton_core::modrinth::ModrinthClient;
use lepton_core::paths::LeptonPaths;
use lepton_core::token_store::PlatformTokenStore;
use tokio::runtime::Runtime;

use crate::theme;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActiveTab {
    Home,
    Settings,
}

enum WorkerEvent {
    DeviceCodeReady(DeviceCodeResponse),
    AuthSucceeded(AccountSession),
    AuthAllowlistPending(String),
    AuthFailed(String),
    FabricResolved {
        loader_version: String,
    },
    FabricFailed(String),
    ModsUpdated {
        mods: Vec<ResolvedMod>,
        synced: bool,
    },
    LaunchProgress {
        label: String,
        fraction: f32,
    },
    InstanceUpdated(InstanceConfig),
    LaunchHandedOff {
        jvm_pid: u32,
    },
    LaunchFailed(String),
}

pub struct LeptonApp {
    rt: Runtime,
    http: reqwest::Client,
    paths: LeptonPaths,
    config: LauncherConfig,
    instance: InstanceConfig,
    session: Option<AccountSession>,
    token_store: PlatformTokenStore,
    system_mem: SystemMemoryInfo,
    detected_java_major: Option<u32>,
    active_tab: ActiveTab,

    // Async messaging
    tx: Sender<WorkerEvent>,
    rx: Receiver<WorkerEvent>,

    // UI state
    busy_label: Option<String>,
    launch_progress: Option<(String, f32)>,
    launch_error: Option<String>,
    status_line: String,
    allowlist_notice: Option<String>,
    auth_error: Option<String>,
    device_code_prompt: Option<DeviceCodeResponse>,
    mc_version_input: String,
    min_heap_input: String,
    max_heap_input: String,
    danger_zone_open: bool,
}

impl LeptonApp {
    pub fn new() -> Self {
        let rt = Runtime::new().expect("Failed to initialize Tokio runtime");
        let http = reqwest::Client::builder()
            .user_agent(concat!("LeptonLauncher/", env!("CARGO_PKG_VERSION")))
            .build()
            .expect("Failed to construct HTTP client");

        let paths = LeptonPaths::discover().expect("Failed to discover OS application directories");
        let _ = paths.ensure_dirs();
        let config = load_config(&paths);
        let instance = load_or_create_default_instance(&paths, &config.default_mc_version)
            .unwrap_or_else(|_| lepton_core::instance::default_instance(&paths, &config.default_mc_version));
        let token_store = PlatformTokenStore::new(&paths.token_file);
        let stored_session = token_store.load().ok().flatten();
        let session = if config.developer_mode {
            offline_session(&config.developer_username).ok()
        } else {
            stored_session
        };

        let system_mem = detect_system_memory();
        let java_exec = resolve_java_executable(&config.danger_zone);
        let detected_java_major = probe_java_version(&java_exec);

        let (default_min, default_max) = recommended_heap_mb(system_mem.total_mb);
        let min_heap_input = config
            .danger_zone
            .min_heap_mb_override
            .unwrap_or(default_min)
            .to_string();
        let max_heap_input = config
            .danger_zone
            .max_heap_mb_override
            .unwrap_or(default_max)
            .to_string();

        let (tx, rx) = mpsc::channel();
        let mc_version_input = instance.mc_version.clone();

        Self {
            rt,
            http,
            paths,
            config,
            instance,
            session,
            token_store,
            system_mem,
            detected_java_major,
            active_tab: ActiveTab::Home,
            tx,
            rx,
            busy_label: None,
            launch_progress: None,
            launch_error: None,
            status_line: format!(
                "Ready · Budget < {TOTAL_MEMORY_BUDGET_MB} MB total · Daemon < {DAEMON_MEMORY_BUDGET_MB} MB RSS"
            ),
            allowlist_notice: None,
            auth_error: None,
            device_code_prompt: None,
            mc_version_input,
            min_heap_input,
            max_heap_input,
            danger_zone_open: false,
        }
    }

    fn drain_events(&mut self, ctx: &egui::Context) {
        while let Ok(evt) = self.rx.try_recv() {
            match evt {
                WorkerEvent::DeviceCodeReady(dc) => {
                    self.status_line = "Waiting for Microsoft browser verification...".to_string();
                    self.device_code_prompt = Some(dc);
                    self.allowlist_notice = None;
                    self.auth_error = None;
                }
                WorkerEvent::AuthSucceeded(session) => {
                    let _ = self.token_store.save(&session);
                    self.status_line = format!("Signed in as {}", session.username);
                    self.session = Some(session);
                    self.device_code_prompt = None;
                    self.allowlist_notice = None;
                    self.auth_error = None;
                    self.busy_label = None;
                }
                WorkerEvent::AuthAllowlistPending(msg) => {
                    self.allowlist_notice = Some(msg);
                    self.auth_error = None;
                    self.device_code_prompt = None;
                    self.busy_label = None;
                    self.status_line = "Mojang AppID review pending (HTTP 403) — Developer Mode available".to_string();
                }
                WorkerEvent::AuthFailed(err) => {
                    self.auth_error = Some(err.clone());
                    self.device_code_prompt = None;
                    self.busy_label = None;
                    self.status_line = format!("Authentication failed: {err}");
                }
                WorkerEvent::FabricResolved { loader_version } => {
                    self.instance.fabric_loader_version = Some(loader_version.clone());
                    let _ = save_instance(&self.paths, &self.instance);
                    self.busy_label = None;
                    self.status_line = format!(
                        "Resolved Fabric loader {loader_version} for MC {}",
                        self.instance.mc_version
                    );
                }
                WorkerEvent::FabricFailed(err) => {
                    self.busy_label = None;
                    self.status_line = format!("Fabric error: {err}");
                }
                WorkerEvent::ModsUpdated { mods, synced } => {
                    let count = mods
                        .iter()
                        .filter(|m| {
                            if synced {
                                m.status == ModStatus::Verified
                            } else {
                                matches!(m.status, ModStatus::Resolved | ModStatus::Verified)
                            }
                        })
                        .count();
                    let total = mods.len();
                    self.instance.mods = mods;
                    let _ = save_instance(&self.paths, &self.instance);
                    self.busy_label = None;
                    self.status_line = if synced {
                        format!("Synced & SHA-verified {count}/{total} optimization mods")
                    } else {
                        format!("Resolved {count}/{total} curated optimization mods from Modrinth")
                    };
                }
                WorkerEvent::LaunchProgress { label, fraction } => {
                    self.launch_progress = Some((label.clone(), fraction));
                    self.busy_label = Some(label.clone());
                    self.status_line = label;
                }
                WorkerEvent::InstanceUpdated(updated) => {
                    self.instance = updated;
                }
                WorkerEvent::LaunchHandedOff { jvm_pid } => {
                    self.busy_label = None;
                    self.launch_progress = Some((format!("Running (PID {jvm_pid})"), 1.0));
                    self.launch_error = None;
                    self.status_line = format!(
                        "Game launched (PID {jvm_pid}). Handed off to lepton-daemon."
                    );
                    if self.config.close_on_launch {
                        // Zero-overhead exit: terminate GUI process completely after handoff.
                        ctx.send_viewport_cmd(ViewportCommand::Close);
                    }
                }
                WorkerEvent::LaunchFailed(err) => {
                    self.busy_label = None;
                    self.launch_progress = None;
                    self.launch_error = Some(err.clone());
                    self.status_line = format!("Launch failed: {err}");
                }
            }
        }
    }

    fn start_microsoft_login(&mut self, ctx: egui::Context) {
        self.busy_label = Some("Starting Microsoft OAuth...".to_string());
        self.auth_error = None;
        self.allowlist_notice = None;
        let auth = AuthClient::new(self.http.clone());
        let tx = self.tx.clone();

        self.rt.spawn(async move {
            let dc = match auth.start_device_code_flow().await {
                Ok(dc) => dc,
                Err(e) => {
                    let _ = tx.send(WorkerEvent::AuthFailed(e.to_string()));
                    ctx.request_repaint();
                    return;
                }
            };
            let _ = tx.send(WorkerEvent::DeviceCodeReady(dc.clone()));
            ctx.request_repaint();

            let msa_token = match auth.poll_device_code_token(&dc).await {
                Ok(t) => t,
                Err(e) => {
                    let _ = tx.send(WorkerEvent::AuthFailed(e.to_string()));
                    ctx.request_repaint();
                    return;
                }
            };

            match auth.complete_microsoft_chain(&msa_token).await {
                Ok(session) => {
                    let _ = tx.send(WorkerEvent::AuthSucceeded(session));
                }
                Err(LeptonError::MojangAllowlistPending) => {
                    let _ = tx.send(WorkerEvent::AuthAllowlistPending(
                        LeptonError::MojangAllowlistPending.to_string(),
                    ));
                }
                Err(e) => {
                    let _ = tx.send(WorkerEvent::AuthFailed(e.to_string()));
                }
            }
            ctx.request_repaint();
        });
    }

    fn resolve_fabric_loader(&mut self, ctx: egui::Context) {
        self.busy_label = Some("Resolving Fabric loader...".to_string());
        let fabric = FabricClient::new(self.http.clone());
        let mc_version = self.instance.mc_version.clone();
        let tx = self.tx.clone();

        self.rt.spawn(async move {
            match fabric.resolve_latest_stable(&mc_version).await {
                Ok(loader) => {
                    let _ = tx.send(WorkerEvent::FabricResolved {
                        loader_version: loader.version,
                    });
                }
                Err(e) => {
                    let _ = tx.send(WorkerEvent::FabricFailed(e.to_string()));
                }
            }
            ctx.request_repaint();
        });
    }

    fn run_modrinth_action(&mut self, ctx: egui::Context, download_and_verify: bool) {
        self.busy_label = Some(if download_and_verify {
            "Syncing & SHA-verifying optimization mods...".to_string()
        } else {
            "Resolving Modrinth optimization stack...".to_string()
        });
        let client = ModrinthClient::new(self.http.clone());
        let paths = self.paths.clone();
        let game_dir = std::path::PathBuf::from(&self.instance.game_dir);
        let mc_version = self.instance.mc_version.clone();
        let tx = self.tx.clone();

        self.rt.spawn(async move {
            let mods = if download_and_verify {
                client.sync_curated_stack(&paths, &game_dir, &mc_version).await
            } else {
                client.resolve_curated_stack(&mc_version).await
            };
            let _ = tx.send(WorkerEvent::ModsUpdated {
                mods,
                synced: download_and_verify,
            });
            ctx.request_repaint();
        });
    }

    fn trigger_launch(&mut self, ctx: egui::Context) {
        let Some(session) = self.session.clone() else {
            let msg = "Sign in with Microsoft or enable Developer Mode in the bottom-right corner."
                .to_string();
            self.launch_error = Some(msg.clone());
            self.status_line = msg;
            return;
        };

        let validation = validate_danger_zone(&self.config.danger_zone, self.system_mem.total_mb);
        if !validation.is_valid() {
            let msg = format!("Blocked by JVM validation: {}", validation.errors.join(" | "));
            self.launch_error = Some(msg.clone());
            self.status_line = msg;
            self.active_tab = ActiveTab::Settings;
            self.danger_zone_open = true;
            return;
        }

        self.launch_error = None;
        self.launch_progress = Some(("Resolving manifest...".to_string(), 0.02));
        self.busy_label = Some("Resolving manifest...".to_string());

        let http = self.http.clone();
        let paths = self.paths.clone();
        let mut instance = self.instance.clone();
        let danger_zone = self.config.danger_zone.clone();
        let tx = self.tx.clone();

        self.rt.spawn(async move {
            let progress_tx = tx.clone();
            let progress_ctx = ctx.clone();
            let spec_res = prepare_full_boot_spec(
                &http,
                &paths,
                &mut instance,
                &session,
                &danger_zone,
                move |stage| {
                    let _ = progress_tx.send(WorkerEvent::LaunchProgress {
                        label: stage.label(),
                        fraction: stage.fraction(),
                    });
                    progress_ctx.request_repaint();
                },
            )
            .await;

            let _ = tx.send(WorkerEvent::InstanceUpdated(instance));
            let spec = match spec_res {
                Ok(s) => s,
                Err(e) => {
                    let _ = tx.send(WorkerEvent::LaunchFailed(e.to_string()));
                    ctx.request_repaint();
                    return;
                }
            };

            let handoff_res = tokio::task::spawn_blocking(move || spawn_and_handoff(spec)).await;
            match handoff_res {
                Ok(Ok(jvm_pid)) => {
                    let _ = tx.send(WorkerEvent::LaunchHandedOff { jvm_pid });
                }
                Ok(Err(e)) => {
                    let _ = tx.send(WorkerEvent::LaunchFailed(e.to_string()));
                }
                Err(e) => {
                    let _ = tx.send(WorkerEvent::LaunchFailed(format!(
                        "Daemon handoff task panicked: {e}"
                    )));
                }
            }
            ctx.request_repaint();
        });
    }

    fn apply_mc_version(&mut self) {
        let trimmed = self.mc_version_input.trim();
        if trimmed.is_empty() || trimmed == self.instance.mc_version {
            return;
        }
        self.config.default_mc_version = trimmed.to_string();
        let _ = save_config(&self.paths, &self.config);
        if let Ok(inst) = load_or_create_default_instance(&self.paths, trimmed) {
            self.instance = inst;
            self.status_line = format!("Switched active instance to Minecraft {trimmed}");
        }
    }

    fn refresh_developer_session(&mut self) {
        if self.config.developer_mode {
            match offline_session(&self.config.developer_username) {
                Ok(sess) => {
                    self.session = Some(sess);
                    self.auth_error = None;
                }
                Err(e) => {
                    self.auth_error = Some(e.to_string());
                }
            }
        } else {
            self.session = self.token_store.load().ok().flatten();
        }
        let _ = save_config(&self.paths, &self.config);
    }

    fn render_header(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("header_panel")
            .exact_height(52.0)
            .frame(
                egui::Frame::new()
                    .fill(Color32::from_rgb(18, 21, 28))
                    .stroke(egui::Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
                    .inner_margin(egui::Margin::symmetric(18, 10)),
            )
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.label(
                        RichText::new("LEPTON")
                            .size(16.0)
                            .strong()
                            .color(theme::ACCENT),
                    );
                    ui.label(
                        RichText::new(concat!("v", env!("CARGO_PKG_VERSION")))
                            .size(11.0)
                            .color(theme::TEXT_MUTED),
                    );

                    ui.add_space(24.0);

                    if ui
                        .selectable_label(self.active_tab == ActiveTab::Home, "Home")
                        .clicked()
                    {
                        self.active_tab = ActiveTab::Home;
                    }
                    if ui
                        .selectable_label(self.active_tab == ActiveTab::Settings, "Settings")
                        .clicked()
                    {
                        self.active_tab = ActiveTab::Settings;
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let (_, rec_max) = recommended_heap_mb(self.system_mem.total_mb);
                        let active_max = if self.config.danger_zone.acknowledged {
                            self.config
                                .danger_zone
                                .max_heap_mb_override
                                .unwrap_or(rec_max)
                        } else {
                            rec_max
                        };
                        let badge_color = if active_max <= 768 {
                            theme::OK_GREEN
                        } else {
                            theme::WARN_AMBER
                        };
                        ui.label(
                            RichText::new(format!(
                                "Heap {active_max} MB · Target < {TOTAL_MEMORY_BUDGET_MB} MB"
                            ))
                            .size(11.5)
                            .color(badge_color),
                        );
                    });
                });
            });
    }

    fn render_footer(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("footer_panel")
            .frame(
                egui::Frame::new()
                    .fill(Color32::from_rgb(18, 21, 28))
                    .stroke(egui::Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
                    .inner_margin(egui::Margin::symmetric(16, 8)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if let Some(ref busy) = self.busy_label {
                        ui.spinner();
                        ui.label(RichText::new(busy).size(12.0).color(theme::ACCENT));
                    } else {
                        ui.label(
                            RichText::new(&self.status_line)
                                .size(11.5)
                                .color(theme::TEXT_MUTED),
                        );
                    }

                    // Corner Developer Mode toggle anchored to bottom-right.
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let mut dev_mode = self.config.developer_mode;
                        let toggle_label = if dev_mode {
                            RichText::new("Developer Mode: ON")
                                .size(11.5)
                                .color(theme::WARN_AMBER)
                        } else {
                            RichText::new("Developer Mode")
                                .size(11.5)
                                .color(theme::TEXT_MUTED)
                        };
                        if ui.checkbox(&mut dev_mode, toggle_label).changed() {
                            self.config.developer_mode = dev_mode;
                            self.refresh_developer_session();
                        }
                    });
                });

                if self.config.developer_mode {
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Offline Dev Username:")
                                .size(11.5)
                                .color(theme::WARN_AMBER),
                        );
                        let resp = ui.add(
                            egui::TextEdit::singleline(&mut self.config.developer_username)
                                .desired_width(150.0)
                                .char_limit(16),
                        );
                        if resp.changed() {
                            self.refresh_developer_session();
                        }
                        let preview_name = self.config.developer_username.trim();
                        if !preview_name.is_empty() {
                            let uuid = offline_uuid(preview_name);
                            ui.label(
                                RichText::new(format!("UUID v3: {uuid}"))
                                    .size(11.0)
                                    .monospace()
                                    .color(theme::TEXT_MUTED),
                            );
                        }
                    });
                }
            });
    }

    fn render_home(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let busy = self.busy_label.is_some();

        // Account & Auth card
        theme::card_frame().show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(RichText::new("Account").size(13.0).strong());
                    match &self.session {
                        Some(s) => {
                            let mode_label = match s.mode {
                                AuthMode::Microsoft => ("Microsoft", theme::OK_GREEN),
                                AuthMode::DeveloperOffline => {
                                    ("Offline / Developer", theme::WARN_AMBER)
                                }
                            };
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(&s.username).size(15.0).strong());
                                ui.label(
                                    RichText::new(format!("• {}", mode_label.0))
                                        .size(12.0)
                                        .color(mode_label.1),
                                );
                            });
                            ui.label(
                                RichText::new(format!("UUID {}", s.uuid))
                                    .size(11.0)
                                    .monospace()
                                    .color(theme::TEXT_MUTED),
                            );
                        }
                        None => {
                            ui.label(
                                RichText::new("Not signed in")
                                    .size(13.0)
                                    .color(theme::TEXT_MUTED),
                            );
                        }
                    }
                });

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add_enabled(!busy && !self.config.developer_mode, egui::Button::new("Sign in with Microsoft"))
                        .clicked()
                    {
                        self.start_microsoft_login(ctx.clone());
                    }
                    if self.session.as_ref().is_some_and(|s| s.mode == AuthMode::Microsoft)
                        && ui.button("Sign out").clicked()
                    {
                        let _ = self.token_store.clear();
                        self.session = None;
                        self.status_line = "Signed out.".to_string();
                    }
                });
            });

            if let Some(ref dc) = self.device_code_prompt {
                ui.add_space(10.0);
                ui.separator();
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Enter code in browser:")
                            .size(12.0)
                            .color(theme::TEXT_MUTED),
                    );
                    ui.label(
                        RichText::new(&dc.user_code)
                            .size(16.0)
                            .strong()
                            .monospace()
                            .color(theme::ACCENT),
                    );
                    if ui.button("Copy Code").clicked() {
                        ui.ctx().copy_text(dc.user_code.clone());
                    }
                    if ui.button("Open Verification Page").clicked() {
                        let _ = open::that(&dc.verification_uri);
                    }
                });
                ui.label(
                    RichText::new(&dc.verification_uri)
                        .size(11.0)
                        .color(theme::TEXT_MUTED),
                );
            }

            if let Some(ref notice) = self.allowlist_notice {
                ui.add_space(8.0);
                egui::Frame::new()
                    .fill(Color32::from_rgb(44, 36, 18))
                    .stroke(egui::Stroke::new(1.0_f32, theme::WARN_AMBER))
                    .corner_radius(egui::CornerRadius::same(6))
                    .inner_margin(egui::Margin::same(10))
                    .show(ui, |ui| {
                        ui.label(RichText::new(notice).size(12.0).color(theme::WARN_AMBER));
                    });
            }

            if let Some(ref err) = self.auth_error {
                ui.add_space(8.0);
                ui.label(RichText::new(err).size(12.0).color(theme::ERR_RED));
            }
        });

        ui.add_space(12.0);

        // Instance & Play card
        theme::card_frame().show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(RichText::new(&self.instance.name).size(17.0).strong());
                    let fabric_text = self
                        .instance
                        .fabric_loader_version
                        .as_deref()
                        .unwrap_or("not resolved yet");
                    ui.label(
                        RichText::new(format!(
                            "Minecraft {}  •  Fabric Loader: {}",
                            self.instance.mc_version, fabric_text
                        ))
                        .size(12.0)
                        .color(theme::TEXT_MUTED),
                    );
                });

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let play_btn = egui::Button::new(
                        RichText::new("  PLAY  ")
                            .size(14.0)
                            .strong()
                            .color(Color32::from_rgb(10, 14, 20)),
                    )
                    .fill(theme::ACCENT)
                    .min_size(egui::vec2(120.0, 36.0));
                    if ui.add_enabled(!busy, play_btn).clicked() {
                        self.trigger_launch(ctx.clone());
                    }
                });
            });

            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("MC Version:").size(12.0).color(theme::TEXT_MUTED));
                ui.add(
                    egui::TextEdit::singleline(&mut self.mc_version_input).desired_width(90.0),
                );
                if ui.button("Apply").clicked() {
                    self.apply_mc_version();
                }
                if ui
                    .add_enabled(!busy, egui::Button::new("Resolve Fabric Loader"))
                    .clicked()
                {
                    self.resolve_fabric_loader(ctx.clone());
                }
            });

            if let Some((ref label, fraction)) = self.launch_progress {
                ui.add_space(10.0);
                let bar = egui::ProgressBar::new(fraction)
                    .text(label.clone())
                    .desired_width(ui.available_width())
                    .animate(busy);
                ui.add(bar);
            }

            let mut dismiss_error = false;
            if let Some(ref err) = self.launch_error {
                ui.add_space(8.0);
                egui::Frame::new()
                    .fill(theme::DANGER_BG)
                    .stroke(egui::Stroke::new(1.0_f32, theme::ERR_RED))
                    .corner_radius(egui::CornerRadius::same(6))
                    .inner_margin(egui::Margin::same(10))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!("✖ {err}"))
                                    .size(12.0)
                                    .color(theme::ERR_RED),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui.small_button("Dismiss").clicked() {
                                        dismiss_error = true;
                                    }
                                },
                            );
                        });
                    });
            }
            if dismiss_error {
                self.launch_error = None;
            }
        });

        ui.add_space(12.0);

        // Curated Modrinth Optimization Stack card
        theme::card_frame().show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Curated Fabric Optimization Stack (Modrinth)")
                        .size(13.5)
                        .strong(),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add_enabled(!busy, egui::Button::new("Sync & Verify Mods"))
                        .clicked()
                    {
                        self.run_modrinth_action(ctx.clone(), true);
                    }
                    if ui
                        .add_enabled(!busy, egui::Button::new("Resolve Latest"))
                        .clicked()
                    {
                        self.run_modrinth_action(ctx.clone(), false);
                    }
                });
            });

            ui.add_space(6.0);
            egui::Grid::new("mod_stack_grid")
                .num_columns(4)
                .spacing([18.0, 6.0])
                .striped(true)
                .show(ui, |ui| {
                    ui.label(RichText::new("Mod").size(11.5).color(theme::TEXT_MUTED));
                    ui.label(RichText::new("Purpose").size(11.5).color(theme::TEXT_MUTED));
                    ui.label(RichText::new("Version / Hash").size(11.5).color(theme::TEXT_MUTED));
                    ui.label(RichText::new("Status").size(11.5).color(theme::TEXT_MUTED));
                    ui.end_row();

                    for m in &self.instance.mods {
                        ui.label(RichText::new(&m.slug).strong().size(12.5));
                        ui.label(RichText::new(&m.purpose).size(12.0).color(theme::TEXT_MUTED));
                        let ver_hash = match (&m.version_number, &m.sha1) {
                            (Some(v), Some(h)) => format!("{v} ({})", &h[..h.len().min(8)]),
                            (Some(v), None) => v.clone(),
                            _ => "—".to_string(),
                        };
                        ui.label(RichText::new(ver_hash).monospace().size(11.5));
                        let (label, color) = match m.status {
                            ModStatus::NotChecked => ("Pending", theme::TEXT_MUTED),
                            ModStatus::Resolved => ("Resolved", theme::ACCENT),
                            ModStatus::Verified => ("Verified", theme::OK_GREEN),
                            ModStatus::Incompatible => ("No Build", theme::WARN_AMBER),
                            ModStatus::Error => ("Error", theme::ERR_RED),
                        };
                        ui.label(RichText::new(label).size(12.0).color(color));
                        ui.end_row();
                    }
                });
        });
    }

    fn render_settings(&mut self, ui: &mut egui::Ui) {
        // System & Paths summary card
        theme::card_frame().show(ui, |ui| {
            ui.label(RichText::new("Runtime & Safe Defaults").size(14.0).strong());
            ui.add_space(6.0);

            let (rec_min, rec_max) = recommended_heap_mb(self.system_mem.total_mb);
            let java_label = self
                .detected_java_major
                .map(|v| format!("Java {v}"))
                .unwrap_or_else(|| "Not detected on PATH".to_string());

            egui::Grid::new("settings_info_grid")
                .num_columns(2)
                .spacing([18.0, 6.0])
                .show(ui, |ui| {
                    ui.label(RichText::new("System Memory").color(theme::TEXT_MUTED));
                    ui.label(format!(
                        "{} MB total ({} MB available)",
                        self.system_mem.total_mb, self.system_mem.available_mb
                    ));
                    ui.end_row();

                    ui.label(RichText::new("Recommended Heap").color(theme::TEXT_MUTED));
                    ui.label(format!(
                        "-Xms{rec_min}M -Xmx{rec_max}M (keeps stack < {TOTAL_MEMORY_BUDGET_MB} MB)"
                    ));
                    ui.end_row();

                    ui.label(RichText::new("Detected Java").color(theme::TEXT_MUTED));
                    ui.label(java_label);
                    ui.end_row();

                    ui.label(RichText::new("Entra Client ID").color(theme::TEXT_MUTED));
                    ui.label(RichText::new(resolve_msa_client_id()).monospace().size(11.5));
                    ui.end_row();

                    ui.label(RichText::new("Global Artifact Cache").color(theme::TEXT_MUTED));
                    ui.label(
                        RichText::new(self.paths.artifact_cache_dir.display().to_string())
                            .monospace()
                            .size(11.0),
                    );
                    ui.end_row();

                    ui.label(RichText::new("Logs & Crash Reports").color(theme::TEXT_MUTED));
                    ui.label(
                        RichText::new(self.paths.logs_dir.display().to_string())
                            .monospace()
                            .size(11.0),
                    );
                    ui.end_row();
                });

            ui.add_space(8.0);
            if ui
                .checkbox(
                    &mut self.config.close_on_launch,
                    "Exit GUI completely on launch (recommended zero-overhead daemon handoff)",
                )
                .changed()
            {
                let _ = save_config(&self.paths, &self.config);
            }
        });

        ui.add_space(14.0);

        // Guardrailed Danger Zone
        theme::danger_frame().show(ui, |ui| {
            egui::CollapsingHeader::new(
                RichText::new("Danger Zone — JVM & RAM Overrides")
                    .size(13.5)
                    .strong()
                    .color(theme::ERR_RED),
            )
            .default_open(self.danger_zone_open)
            .show(ui, |ui| {
                self.danger_zone_open = true;
                ui.label(
                    RichText::new(
                        "Warning: Overriding Lepton's safe defaults can exceed the 1 GB memory budget, \
                         trigger OS swapping/OOM kills, or prevent Minecraft from booting.",
                    )
                    .size(12.0)
                    .color(theme::WARN_AMBER),
                );
                ui.add_space(6.0);

                if ui
                    .checkbox(
                        &mut self.config.danger_zone.acknowledged,
                        "I understand the risks and want to unlock custom JVM & RAM overrides.",
                    )
                    .changed()
                {
                    let _ = save_config(&self.paths, &self.config);
                }

                let unlocked = self.config.danger_zone.acknowledged;
                ui.add_space(8.0);

                ui.add_enabled_ui(unlocked, |ui| {
                    egui::Grid::new("danger_zone_grid")
                        .num_columns(2)
                        .spacing([14.0, 8.0])
                        .show(ui, |ui| {
                            ui.label("Min Heap (-Xms MB)");
                            if ui
                                .add(
                                    egui::TextEdit::singleline(&mut self.min_heap_input)
                                        .desired_width(110.0),
                                )
                                .changed()
                            {
                                self.config.danger_zone.min_heap_mb_override =
                                    self.min_heap_input.trim().parse::<u64>().ok();
                                let _ = save_config(&self.paths, &self.config);
                            }
                            ui.end_row();

                            ui.label("Max Heap (-Xmx MB)");
                            if ui
                                .add(
                                    egui::TextEdit::singleline(&mut self.max_heap_input)
                                        .desired_width(110.0),
                                )
                                .changed()
                            {
                                self.config.danger_zone.max_heap_mb_override =
                                    self.max_heap_input.trim().parse::<u64>().ok();
                                let _ = save_config(&self.paths, &self.config);
                            }
                            ui.end_row();

                            ui.label("Custom JVM Flags");
                            if ui
                                .add(
                                    egui::TextEdit::singleline(
                                        &mut self.config.danger_zone.custom_jvm_flags,
                                    )
                                    .hint_text("-XX:+UseG1GC -Dfml.ignoreInvalidMinecraftCertificates=true")
                                    .desired_width(380.0),
                                )
                                .changed()
                            {
                                let _ = save_config(&self.paths, &self.config);
                            }
                            ui.end_row();

                            ui.label("Custom Java Path");
                            let java_resp = ui.add(
                                egui::TextEdit::singleline(
                                    &mut self.config.danger_zone.custom_java_path,
                                )
                                .hint_text("Leave blank to use detected Java / JAVA_HOME")
                                .desired_width(380.0),
                            );
                            if java_resp.changed() {
                                let _ = save_config(&self.paths, &self.config);
                            }
                            if java_resp.lost_focus() {
                                let exec = resolve_java_executable(&self.config.danger_zone);
                                self.detected_java_major = probe_java_version(&exec);
                            }
                            ui.end_row();
                        });

                    ui.add_space(6.0);
                    if ui
                        .checkbox(
                            &mut self.config.danger_zone.disable_safety_flags,
                            "Disable Lepton's curated low-RAM GC & safety flags",
                        )
                        .changed()
                    {
                        let _ = save_config(&self.paths, &self.config);
                    }

                    ui.add_space(4.0);
                    if ui.button("Reset Danger Zone to Safe Defaults").clicked() {
                        let (rec_min, rec_max) = recommended_heap_mb(self.system_mem.total_mb);
                        self.config.danger_zone = Default::default();
                        self.min_heap_input = rec_min.to_string();
                        self.max_heap_input = rec_max.to_string();
                        let _ = save_config(&self.paths, &self.config);
                    }
                });

                // Live validation feedback
                let report = validate_danger_zone(&self.config.danger_zone, self.system_mem.total_mb);
                if !report.errors.is_empty() || !report.warnings.is_empty() {
                    ui.add_space(8.0);
                    for err in &report.errors {
                        ui.label(RichText::new(format!("✖ {err}")).size(12.0).color(theme::ERR_RED));
                    }
                    for warn in &report.warnings {
                        ui.label(
                            RichText::new(format!("⚠ {warn}"))
                                .size(12.0)
                                .color(theme::WARN_AMBER),
                        );
                    }
                } else if let Ok(preview) = build_jvm_settings(
                    &self.config.danger_zone,
                    self.detected_java_major.unwrap_or(21),
                    self.system_mem.total_mb,
                ) {
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new(format!("Effective args: {}", preview.args.join(" ")))
                            .size(11.0)
                            .monospace()
                            .color(theme::TEXT_MUTED),
                    );
                }
            });
        });
    }
}

impl eframe::App for LeptonApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.drain_events(ctx);
        self.render_header(ctx);
        self.render_footer(ctx);

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(theme::BG_CANVAS).inner_margin(egui::Margin::same(18)))
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| match self.active_tab {
                    ActiveTab::Home => self.render_home(ui, ctx),
                    ActiveTab::Settings => self.render_settings(ui),
                });
            });
    }
}
