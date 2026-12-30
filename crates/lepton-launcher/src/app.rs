use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

const MAX_CACHED_MOD_ICONS: usize = 64;
const MOD_ICON_SIZE: u32 = 48;
const SEARCH_DEBOUNCE_MS: u64 = 300;

use eframe::egui::{self, Color32, RichText, TextureHandle, TextureOptions, ViewportCommand};
use lepton_abi::{
    resolve_msa_client_id, AccountSession, AuthMode, ContentKind, InstalledModEntry,
    InstanceConfig, LauncherConfig, LeptonError, ModLoader, ModSearchHit, SystemMemoryInfo,
    VersionSummary, DAEMON_MEMORY_BUDGET_MB, TOTAL_MEMORY_BUDGET_MB,
};
use lepton_core::auth::{
    offline_session, offline_uuid, AuthClient, DeviceCodeResponse, PkceChallenge,
    PkceLoopbackListener,
};
use lepton_core::handoff::{spawn_and_handoff_cancellable, terminate_process};
use lepton_core::instance::{
    create_instance, delete_instance, list_instances, load_config,
    load_or_create_default_instance, prepare_full_boot_spec, save_config, save_instance,
};
use lepton_core::jvm::{
    apply_global_ram_slider, build_jvm_settings_with_overrides, detect_system_memory,
    probe_java_version, ram_advisory_warnings, recommended_heap_mb, reset_global_ram_to_default,
    resolve_effective_heap, resolve_java_executable, validate_danger_zone, RAM_SLIDER_MAX_MB,
    RAM_SLIDER_MIN_MB, RAM_SLIDER_STEP_MB,
};
use lepton_core::local_import::{import_local_content_detailed, LocalImportSummary};
use lepton_core::modrinth::{
    delete_installed_mod, delete_installed_resource_pack, delete_installed_shader,
    filename_matches_slug, is_optional_stack_mod_unavailable, list_installed_mods,
    list_installed_resource_packs, list_installed_shaders, match_installed_file,
    parse_mod_display_info, read_mod_jar_metadata, toggle_mod_enabled,
    toggle_resource_pack_enabled, toggle_shader_enabled, InstallOutcome, ModrinthClient,
};
use lepton_core::mojang::MojangClient;
use lepton_core::paths::LeptonPaths;
use lepton_core::skins::{
    add_saved_skin, fetch_active_skin, list_saved_skins, remove_saved_skin, saved_skin_path,
    set_skin_variant, upload_skin, ActiveSkinInfo, SavedSkinEntry, SkinVariant,
};
use lepton_core::token_store::PlatformTokenStore;
use lepton_core::updater::{check_for_updates, UpdateCheckOutcome, UpdateInfo};
use tokio::runtime::Runtime;

use crate::discord_rpc::DiscordRpcHandle;
use crate::theme;
use crate::APP_ICON_PNG;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActivePage {
    Instances,
    Mods,
    Shaders,
    ResourcePacks,
    Skins,
    Accounts,
    Settings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ModsSubTab {
    Installed,
    Browse,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum LaunchState {
    Idle,
    Launching { instance_id: String },
    Running { instance_id: String, jvm_pid: u32 },
}

enum InstanceAction {
    None,
    Play,
    CancelLaunch,
    Stop(u32),
}

struct ConfirmUninstall {
    kind: ContentKind,
    display_name: String,
    filename: String,
    game_dir: PathBuf,
    #[allow(dead_code)]
    project_id: Option<String>,
}

struct SavedSkinPreview {
    raw_rgba: Vec<u8>,
    width: u32,
    height: u32,
    sheet_tex: TextureHandle,
    front_tex: Option<TextureHandle>,
}

struct CachedInstalledModMeta {
    name: Option<String>,
    version: Option<String>,
    authors: Vec<String>,
    icon: Option<TextureHandle>,
}

enum WorkerEvent {
    DeviceCodeReady(DeviceCodeResponse),
    AuthSucceeded(AccountSession),
    AuthAllowlistPending(String),
    AuthFailed(String),
    ManifestLoaded(Vec<VersionSummary>),
    ManifestFailed(String),
    SearchResults(Vec<ModSearchHit>),
    SearchFailed(String),
    ShaderSearchResults(Vec<ModSearchHit>),
    ShaderSearchFailed(String),
    ShaderInstalled {
        slug: String,
        message: String,
    },
    ShaderInstallFailed(String),
    ResourcePackSearchResults(Vec<ModSearchHit>),
    ResourcePackSearchFailed(String),
    ResourcePackInstalled {
        slug: String,
        message: String,
    },
    ResourcePackInstallFailed(String),
    LocalImportFinished {
        kind: ContentKind,
        summary: Result<LocalImportSummary, String>,
    },
    SkinFilePicked(PathBuf),
    SkinLoaded {
        info: Option<ActiveSkinInfo>,
        preview_rgba: Option<(Vec<u8>, u32, u32)>,
    },
    SkinUploaded {
        info: ActiveSkinInfo,
    },
    SkinError(String),
    ModIconLoaded {
        url: String,
        rgba: Vec<u8>,
        width: u32,
        height: u32,
    },
    ModIconFailed(String),
    ModInstalled {
        instance_id: String,
        slug: String,
        outcome: InstallOutcome,
        message: String,
    },
    ModInstallFailed(String),
    StackSynced {
        count: usize,
        total: usize,
        failures: Vec<String>,
        skipped: Vec<String>,
    },
    LaunchProgress {
        instance_id: String,
        label: String,
        fraction: f32,
    },
    InstanceUpdated(InstanceConfig),
    LaunchHandedOff {
        instance_id: String,
        jvm_pid: u32,
    },
    LaunchCanceled {
        instance_id: String,
    },
    LaunchFailed {
        instance_id: String,
        error: String,
    },
    UpdateCheckFinished {
        outcome: UpdateCheckOutcome,
        manual: bool,
    },
}

struct NewInstanceDraft {
    open: bool,
    name: String,
    icon: String,
    mc_version: String,
    version_search: String,
    show_releases: bool,
    show_snapshots: bool,
    loader_override: Option<ModLoader>,
    auto_opt_stack: bool,
}

impl Default for NewInstanceDraft {
    fn default() -> Self {
        Self {
            open: false,
            name: String::new(),
            icon: "lepton".to_string(),
            mc_version: "1.21.4".to_string(),
            version_search: String::new(),
            show_releases: true,
            show_snapshots: false,
            loader_override: None,
            auto_opt_stack: true,
        }
    }
}

pub struct LeptonApp {
    rt: Runtime,
    http: reqwest::Client,
    paths: LeptonPaths,
    config: LauncherConfig,
    instances: Vec<InstanceConfig>,
    selected_instance_id: String,
    session: Option<AccountSession>,
    token_store: PlatformTokenStore,
    system_mem: SystemMemoryInfo,
    detected_java_major: Option<u32>,
    logo_texture: Option<TextureHandle>,
    grass_icon_texture: TextureHandle,

    // Navigation & view state
    active_page: ActivePage,
    mods_tab: ModsSubTab,
    instance_filter: String,
    confirm_delete_id: Option<String>,
    managing_instance_id: Option<String>,
    manage_name_draft: String,
    confirm_delete_instance: Option<(String, String)>,
    new_instance: NewInstanceDraft,

    // Version manifest cache
    manifest_versions: Vec<VersionSummary>,
    manifest_loading: bool,

    // Mod Browser & Installed Mods state
    installed_mods: Vec<InstalledModEntry>,
    installed_mod_meta: HashMap<String, CachedInstalledModMeta>,
    mod_search_query: String,
    mod_search_results: Vec<ModSearchHit>,
    mod_search_loading: bool,
    mod_search_error: Option<String>,
    mod_search_loaded_for: Option<String>,
    mod_search_dirty: bool,
    mod_search_last_input: Option<Instant>,
    focus_mod_search: bool,
    installing_slugs: HashSet<String>,
    confirm_uninstall: Option<ConfirmUninstall>,
    confirm_remove_skin: Option<(String, String)>,
    mod_icons: HashMap<String, Option<TextureHandle>>,
    mod_icon_order: VecDeque<String>,
    mod_icons_pending: HashSet<String>,
    mod_notice: Option<(String, Color32)>,

    // Shaders state
    installed_shaders: Vec<InstalledModEntry>,
    shader_search_query: String,
    shader_search_results: Vec<ModSearchHit>,
    shader_search_loading: bool,
    shader_search_error: Option<String>,
    shader_search_loaded_for: Option<String>,
    shader_search_dirty: bool,
    shader_search_last_input: Option<Instant>,
    installing_shader_slugs: HashSet<String>,

    // Resource Packs state
    rp_tab: ModsSubTab,
    installed_resource_packs: Vec<InstalledModEntry>,
    rp_search_query: String,
    rp_search_results: Vec<ModSearchHit>,
    rp_search_loading: bool,
    rp_search_error: Option<String>,
    rp_search_loaded_for: Option<String>,
    rp_search_dirty: bool,
    rp_search_last_input: Option<Instant>,
    installing_rp_slugs: HashSet<String>,

    // Async messaging
    tx: Sender<WorkerEvent>,
    rx: Receiver<WorkerEvent>,

    // Status & auth state
    busy_label: Option<String>,
    launch_state: LaunchState,
    launch_cancel_flag: Option<Arc<AtomicBool>>,
    launch_task: Option<tokio::task::JoinHandle<()>>,
    launch_progress: Option<(String, f32)>,
    launch_error: Option<String>,
    status_line: String,
    allowlist_notice: Option<String>,
    auth_error: Option<String>,
    auth_status: Option<String>,
    auth_task: Option<tokio::task::JoinHandle<()>>,
    auth_cancel_flag: Option<Arc<AtomicBool>>,
    pkce_authorize_url: Option<String>,
    device_code_prompt: Option<DeviceCodeResponse>,
    saved_msa_session: Option<AccountSession>,
    offline_account_draft: String,
    offline_account_error: Option<String>,

    // Danger Zone inputs
    min_heap_input: String,
    max_heap_input: String,
    danger_zone_open: bool,

    // Optional Discord Rich Presence handle
    discord_rpc: Option<DiscordRpcHandle>,

    // Automatic update checker state
    available_update: Option<UpdateInfo>,
    update_checking: bool,
    update_status: Option<(String, Color32)>,

    // Skin management state
    active_skin_variant: SkinVariant,
    saved_skins: Vec<SavedSkinEntry>,
    selected_skin_id: Option<String>,
    saved_skin_previews: HashMap<String, SavedSkinPreview>,
    skin_raw_rgba: Option<(Vec<u8>, u32, u32)>,
    skin_preview_texture: Option<TextureHandle>,
    skin_character_texture: Option<TextureHandle>,
    skin_busy: bool,
    skin_status: Option<(String, Color32)>,
}

impl LeptonApp {
    pub fn new(ctx: &egui::Context) -> Self {
        let rt = Runtime::new().expect("Failed to initialize Tokio runtime");
        let http = reqwest::Client::builder()
            .user_agent(concat!("LeptonLauncher/", env!("CARGO_PKG_VERSION")))
            .build()
            .expect("Failed to construct HTTP client");

        let paths = LeptonPaths::discover().expect("Failed to discover OS application directories");
        let migration = paths.migrate_legacy_local_data();
        let _ = paths.ensure_dirs();
        let config = load_config(&paths);
        let mut instances = list_instances(&paths).unwrap_or_default();
        if instances.is_empty() {
            let default_inst =
                load_or_create_default_instance(&paths, &config.default_mc_version)
                    .unwrap_or_else(|_| {
                        lepton_core::instance::default_instance(&paths, &config.default_mc_version)
                    });
            instances.push(default_inst);
        }
        let selected_instance_id = instances[0].id.clone();
        let installed_mods =
            list_installed_mods(std::path::Path::new(&instances[0].game_dir)).unwrap_or_default();
        let installed_shaders =
            list_installed_shaders(std::path::Path::new(&instances[0].game_dir))
                .unwrap_or_default();
        let installed_resource_packs =
            list_installed_resource_packs(std::path::Path::new(&instances[0].game_dir))
                .unwrap_or_default();

        let token_store = PlatformTokenStore::new(&paths.token_file);
        let stored_session = token_store.load().ok().flatten();
        let saved_msa_session = stored_session
            .clone()
            .filter(|s| s.mode == AuthMode::Microsoft);
        let session = if config.developer_mode {
            offline_session(&config.developer_username).ok()
        } else {
            saved_msa_session.clone()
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

        let saved_skins = list_saved_skins(&paths.skins_dir()).unwrap_or_default();
        let selected_skin_id = saved_skins.first().map(|s| s.id.clone());
        let active_skin_variant = saved_skins
            .first()
            .map(|s| s.variant)
            .unwrap_or(SkinVariant::Classic);
        let mut saved_skin_previews = HashMap::new();
        for entry in &saved_skins {
            if let Some(preview) = load_saved_skin_preview(ctx, &paths.skins_dir(), entry) {
                saved_skin_previews.insert(entry.id.clone(), preview);
            }
        }
        let (skin_raw_rgba, skin_preview_texture, skin_character_texture) = selected_skin_id
            .as_ref()
            .and_then(|id| saved_skin_previews.get(id))
            .map(|p| {
                (
                    Some((p.raw_rgba.clone(), p.width, p.height)),
                    Some(p.sheet_tex.clone()),
                    p.front_tex.clone(),
                )
            })
            .unwrap_or((None, None, None));

        let discord_rpc = if config.discord_rpc_enabled {
            Some(DiscordRpcHandle::start_in_launcher())
        } else {
            None
        };

        let logo_texture = load_logo_texture(ctx);
        let grass_icon_texture = load_grass_block_texture(ctx);
        let (tx, rx) = mpsc::channel();

        let update_checking = config.check_for_updates;
        if update_checking {
            let http_clone = http.clone();
            let tx_clone = tx.clone();
            let ctx_clone = ctx.clone();
            let skipped = config.skipped_update_version.clone();
            rt.spawn(async move {
                let outcome = check_for_updates(
                    &http_clone,
                    env!("CARGO_PKG_VERSION"),
                    skipped.as_deref(),
                    false,
                )
                .await;
                let _ = tx_clone.send(WorkerEvent::UpdateCheckFinished {
                    outcome,
                    manual: false,
                });
                ctx_clone.request_repaint();
            });
        }

        Self {
            rt,
            http,
            paths,
            config,
            instances,
            selected_instance_id,
            session,
            token_store,
            system_mem,
            detected_java_major,
            logo_texture,
            grass_icon_texture,
            active_page: ActivePage::Instances,
            mods_tab: ModsSubTab::Installed,
            instance_filter: String::new(),
            confirm_delete_id: None,
            managing_instance_id: None,
            manage_name_draft: String::new(),
            confirm_delete_instance: None,
            new_instance: NewInstanceDraft::default(),
            manifest_versions: Vec::new(),
            manifest_loading: false,
            installed_mods,
            installed_mod_meta: HashMap::new(),
            mod_search_query: String::new(),
            mod_search_results: Vec::new(),
            mod_search_loading: false,
            mod_search_error: None,
            mod_search_loaded_for: None,
            mod_search_dirty: false,
            mod_search_last_input: None,
            focus_mod_search: false,
            installing_slugs: HashSet::new(),
            confirm_uninstall: None,
            confirm_remove_skin: None,
            mod_icons: HashMap::new(),
            mod_icon_order: VecDeque::new(),
            mod_icons_pending: HashSet::new(),
            mod_notice: None,
            installed_shaders,
            shader_search_query: String::new(),
            shader_search_results: Vec::new(),
            shader_search_loading: false,
            shader_search_error: None,
            shader_search_loaded_for: None,
            shader_search_dirty: false,
            shader_search_last_input: None,
            installing_shader_slugs: HashSet::new(),
            rp_tab: ModsSubTab::Installed,
            installed_resource_packs,
            rp_search_query: String::new(),
            rp_search_results: Vec::new(),
            rp_search_loading: false,
            rp_search_error: None,
            rp_search_loaded_for: None,
            rp_search_dirty: false,
            rp_search_last_input: None,
            installing_rp_slugs: HashSet::new(),
            tx,
            rx,
            busy_label: None,
            launch_state: LaunchState::Idle,
            launch_cancel_flag: None,
            launch_task: None,
            launch_progress: None,
            launch_error: None,
            status_line: if let Some(warn) = migration.warning {
                warn
            } else if migration.copied_files > 0 {
                format!(
                    "Migrated {} file(s) from Local AppData to Roaming AppData.",
                    migration.copied_files
                )
            } else {
                format!(
                    "Ready · Budget < {TOTAL_MEMORY_BUDGET_MB} MB total · Daemon < {DAEMON_MEMORY_BUDGET_MB} MB RSS"
                )
            },
            allowlist_notice: None,
            auth_error: None,
            auth_status: None,
            auth_task: None,
            auth_cancel_flag: None,
            pkce_authorize_url: None,
            device_code_prompt: None,
            saved_msa_session,
            offline_account_draft: String::new(),
            offline_account_error: None,
            min_heap_input,
            max_heap_input,
            danger_zone_open: false,
            discord_rpc,
            available_update: None,
            update_checking,
            update_status: None,
            active_skin_variant,
            saved_skins,
            selected_skin_id,
            saved_skin_previews,
            skin_raw_rgba,
            skin_preview_texture,
            skin_character_texture,
            skin_busy: false,
            skin_status: None,
        }
    }

    fn active_instance(&self) -> Option<&InstanceConfig> {
        self.instances
            .iter()
            .find(|i| i.id == self.selected_instance_id)
            .or_else(|| self.instances.first())
    }

    fn select_instance(&mut self, id: String) {
        self.selected_instance_id = id;
        self.mod_search_loaded_for = None;
        self.shader_search_loaded_for = None;
        self.rp_search_loaded_for = None;
        self.reload_installed_mods();
    }

    fn reload_installed_mods(&mut self) {
        let dir = self.active_instance().map(|inst| PathBuf::from(&inst.game_dir));
        if let Some(dir) = dir {
            self.installed_mods = list_installed_mods(&dir).unwrap_or_default();
            self.installed_shaders = list_installed_shaders(&dir).unwrap_or_default();
            self.installed_resource_packs =
                list_installed_resource_packs(&dir).unwrap_or_default();
        } else {
            self.installed_mods.clear();
            self.installed_shaders.clear();
            self.installed_resource_packs.clear();
        }
    }

    fn drain_events(&mut self, ctx: &egui::Context) {
        while let Ok(evt) = self.rx.try_recv() {
            match evt {
                WorkerEvent::DeviceCodeReady(dc) => {
                    self.status_line = "Waiting for Microsoft browser verification...".to_string();
                    self.auth_status =
                        Some("Waiting for Microsoft browser verification...".to_string());
                    self.device_code_prompt = Some(dc);
                    self.allowlist_notice = None;
                    self.auth_error = None;
                }
                WorkerEvent::AuthSucceeded(session) => {
                    let _ = self.token_store.save(&session);
                    self.status_line = format!("Signed in as {}", session.username);
                    self.saved_msa_session = Some(session.clone());
                    self.config.developer_mode = false;
                    let _ = save_config(&self.paths, &self.config);
                    self.session = Some(session);
                    self.device_code_prompt = None;
                    self.pkce_authorize_url = None;
                    self.allowlist_notice = None;
                    self.auth_error = None;
                    self.auth_status = None;
                    self.auth_task = None;
                    self.auth_cancel_flag = None;
                    self.busy_label = None;
                }
                WorkerEvent::AuthAllowlistPending(msg) => {
                    self.allowlist_notice = Some(msg);
                    self.auth_error = None;
                    self.auth_status = None;
                    self.auth_task = None;
                    self.auth_cancel_flag = None;
                    self.pkce_authorize_url = None;
                    self.device_code_prompt = None;
                    self.busy_label = None;
                    self.status_line =
                        "Mojang AppID review pending (HTTP 403) — Offline Mode available"
                            .to_string();
                }
                WorkerEvent::AuthFailed(err) => {
                    let was_canceled = self
                        .auth_cancel_flag
                        .as_ref()
                        .is_some_and(|f| f.load(Ordering::SeqCst));
                    if was_canceled {
                        continue;
                    }
                    self.auth_error = Some(err.clone());
                    self.auth_status = None;
                    self.auth_task = None;
                    self.auth_cancel_flag = None;
                    self.pkce_authorize_url = None;
                    self.device_code_prompt = None;
                    self.busy_label = None;
                    self.status_line = format!("Authentication failed: {err}");
                }
                WorkerEvent::ManifestLoaded(versions) => {
                    self.manifest_versions = versions;
                    self.manifest_loading = false;
                }
                WorkerEvent::ManifestFailed(err) => {
                    self.manifest_loading = false;
                    self.status_line = format!("Version manifest error: {err}");
                }
                WorkerEvent::SearchResults(hits) => {
                    self.mod_search_results = hits;
                    self.mod_search_loading = false;
                    self.mod_search_error = None;
                }
                WorkerEvent::SearchFailed(err) => {
                    self.mod_search_loading = false;
                    self.mod_search_error = Some(err);
                }
                WorkerEvent::ShaderSearchResults(hits) => {
                    self.shader_search_results = hits;
                    self.shader_search_loading = false;
                    self.shader_search_error = None;
                }
                WorkerEvent::ShaderSearchFailed(err) => {
                    self.shader_search_loading = false;
                    self.shader_search_error = Some(err);
                }
                WorkerEvent::ShaderInstalled { slug, message } => {
                    self.installing_shader_slugs.remove(&slug);
                    self.reload_installed_mods();
                    self.mod_notice = Some((message, theme::OK_GREEN));
                    self.status_line = format!("Installed shaderpack: {slug}");
                }
                WorkerEvent::ShaderInstallFailed(err) => {
                    self.installing_shader_slugs.clear();
                    self.mod_notice = Some((err.clone(), theme::ERR_RED));
                    self.status_line = format!("Shader install failed: {err}");
                }
                WorkerEvent::ResourcePackSearchResults(hits) => {
                    self.rp_search_results = hits;
                    self.rp_search_loading = false;
                    self.rp_search_error = None;
                }
                WorkerEvent::ResourcePackSearchFailed(err) => {
                    self.rp_search_loading = false;
                    self.rp_search_error = Some(err);
                }
                WorkerEvent::ResourcePackInstalled { slug, message } => {
                    self.installing_rp_slugs.remove(&slug);
                    self.reload_installed_mods();
                    self.mod_notice = Some((message, theme::OK_GREEN));
                    self.status_line = format!("Installed resource pack: {slug}");
                }
                WorkerEvent::ResourcePackInstallFailed(err) => {
                    self.installing_rp_slugs.clear();
                    self.mod_notice = Some((err.clone(), theme::ERR_RED));
                    self.status_line = format!("Resource pack install failed: {err}");
                }
                WorkerEvent::LocalImportFinished { kind, summary } => {
                    self.apply_import_result(kind, summary);
                }
                WorkerEvent::SkinFilePicked(path) => {
                    match add_saved_skin(&self.paths.skins_dir(), &path, self.active_skin_variant) {
                        Ok(entry) => {
                            if let Some(preview) =
                                load_saved_skin_preview(ctx, &self.paths.skins_dir(), &entry)
                            {
                                self.saved_skin_previews.insert(entry.id.clone(), preview);
                            }
                            let added_name = entry.name.clone();
                            let added_id = entry.id.clone();
                            self.saved_skins.insert(0, entry);
                            self.select_saved_skin(added_id);
                            self.skin_status = Some((
                                format!("Added '{added_name}' to your library."),
                                theme::OK_GREEN,
                            ));
                            self.status_line = format!("Added skin '{added_name}'");
                        }
                        Err(e) => {
                            self.skin_status = Some((e.to_string(), theme::ERR_RED));
                            self.status_line = format!("Failed to add skin: {e}");
                        }
                    }
                }
                WorkerEvent::SkinLoaded { info, preview_rgba } => {
                    self.skin_busy = false;
                    if let Some(skin) = &info {
                        self.active_skin_variant = skin.variant;
                    }
                    if let Some((rgba, w, h)) = preview_rgba {
                        self.skin_raw_rgba = Some((rgba, w, h));
                        self.rebuild_skin_textures(ctx);
                    }
                    if let Some(skin) = info {
                        self.skin_status = Some((
                            format!("Active skin: {}", skin.variant.display_name()),
                            theme::OK_GREEN,
                        ));
                    } else {
                        self.skin_status = Some((
                            "No active skin returned by Mojang.".to_string(),
                            theme::TEXT_MUTED,
                        ));
                    }
                }
                WorkerEvent::SkinUploaded { info } => {
                    self.skin_busy = false;
                    self.active_skin_variant = info.variant;
                    self.skin_status = Some((
                        format!("Skin applied! ({})", info.variant.display_name()),
                        theme::OK_GREEN,
                    ));
                    self.status_line = "Skin applied!".to_string();
                }
                WorkerEvent::SkinError(err) => {
                    self.skin_busy = false;
                    self.skin_status = Some((err.clone(), theme::ERR_RED));
                    self.status_line = format!("Skin error: {err}");
                }
                WorkerEvent::UpdateCheckFinished { outcome, manual } => {
                    self.update_checking = false;
                    match outcome {
                        UpdateCheckOutcome::UpdateAvailable(info) => {
                            if manual {
                                self.update_status = Some((
                                    format!("Update available: v{}", info.latest_version),
                                    theme::ACCENT_CYAN,
                                ));
                            }
                            self.available_update = Some(info);
                        }
                        UpdateCheckOutcome::UpToDate { current_version } => {
                            if manual {
                                self.update_status = Some((
                                    format!("You're up to date (v{current_version})."),
                                    theme::OK_GREEN,
                                ));
                            }
                        }
                        UpdateCheckOutcome::Skipped { .. } => {
                            // Startup checks stay silent for skipped versions.
                        }
                        UpdateCheckOutcome::Failed(err) => {
                            if manual {
                                self.update_status = Some((
                                    format!("Could not check for updates: {err}"),
                                    theme::WARN_AMBER,
                                ));
                            }
                        }
                    }
                }
                WorkerEvent::ModIconLoaded {
                    url,
                    rgba,
                    width,
                    height,
                } => {
                    self.mod_icons_pending.remove(&url);
                    let color_image = egui::ColorImage::from_rgba_unmultiplied(
                        [width as usize, height as usize],
                        &rgba,
                    );
                    let tex = ctx.load_texture(
                        format!("mod_icon_{url}"),
                        color_image,
                        TextureOptions::LINEAR,
                    );
                    self.cache_mod_icon(url, Some(tex));
                }
                WorkerEvent::ModIconFailed(url) => {
                    self.mod_icons_pending.remove(&url);
                    self.cache_mod_icon(url, None);
                }
                WorkerEvent::ModInstalled {
                    instance_id,
                    slug,
                    outcome,
                    message,
                } => {
                    self.installing_slugs.remove(&slug);
                    if let Some(inst) = self.instances.iter_mut().find(|i| i.id == instance_id) {
                        for entry in std::iter::once(outcome.primary)
                            .chain(outcome.installed_dependencies.into_iter())
                        {
                            if let Some(existing) = inst.mods.iter_mut().find(|m| {
                                (m.project_id.is_some() && m.project_id == entry.project_id)
                                    || m.slug.eq_ignore_ascii_case(&entry.slug)
                            }) {
                                *existing = entry;
                            } else {
                                inst.mods.push(entry);
                            }
                        }
                        let _ = save_instance(&self.paths, inst);
                    }
                    self.reload_installed_mods();
                    self.mod_notice = Some((message, theme::OK_GREEN));
                    self.status_line = format!("Installed mod: {slug}");
                }
                WorkerEvent::ModInstallFailed(err) => {
                    self.installing_slugs.clear();
                    self.mod_notice = Some((err.clone(), theme::ERR_RED));
                    self.status_line = format!("Mod install failed: {err}");
                }
                WorkerEvent::StackSynced {
                    count,
                    total,
                    failures,
                    skipped,
                } => {
                    self.busy_label = None;
                    self.reload_installed_mods();
                    if failures.is_empty() && skipped.is_empty() {
                        let msg = format!(
                            "Optimization stack synced: {count}/{total} verified & cached"
                        );
                        self.mod_notice = Some((msg.clone(), theme::OK_GREEN));
                        self.status_line = msg;
                    } else if failures.is_empty() {
                        let note = skipped.join(", ");
                        let msg = format!(
                            "Optimization stack synced: {count}/{total} installed ({note} skipped — no compatible build yet)"
                        );
                        self.mod_notice = Some((msg.clone(), theme::TEXT_MUTED));
                        self.status_line = msg;
                    } else {
                        let detail = failures.join(" | ");
                        let msg = format!(
                            "Synced {count}/{total} mods — failed: {detail}"
                        );
                        self.mod_notice = Some((msg.clone(), theme::WARN_AMBER));
                        self.status_line = msg;
                    }
                }
                WorkerEvent::LaunchProgress {
                    instance_id,
                    label,
                    fraction,
                } => {
                    if matches!(
                        &self.launch_state,
                        LaunchState::Launching { instance_id: active } if active == &instance_id
                    ) {
                        self.launch_progress = Some((label.clone(), fraction));
                        self.busy_label = Some(label.clone());
                        self.status_line = label;
                    }
                }
                WorkerEvent::InstanceUpdated(updated) => {
                    if let Some(slot) = self.instances.iter_mut().find(|i| i.id == updated.id) {
                        *slot = updated;
                    }
                    self.reload_installed_mods();
                }
                WorkerEvent::LaunchHandedOff {
                    instance_id,
                    jvm_pid,
                } => {
                    let matches_active = matches!(
                        &self.launch_state,
                        LaunchState::Launching { instance_id: active } if active == &instance_id
                    );
                    if !matches_active {
                        let _ = terminate_process(jvm_pid);
                        continue;
                    }
                    self.busy_label = None;
                    self.launch_cancel_flag = None;
                    self.launch_task = None;
                    self.launch_state = LaunchState::Running {
                        instance_id,
                        jvm_pid,
                    };
                    // Yield Rich Presence to lepton-daemon's "Playing Minecraft..." thread.
                    if let Some(rpc) = self.discord_rpc.take() {
                        rpc.stop();
                    }
                    self.launch_progress = Some((format!("Running (PID {jvm_pid})"), 1.0));
                    self.launch_error = None;
                    self.status_line = format!(
                        "Game launched (PID {jvm_pid}). Handed off to lepton-daemon."
                    );
                    if self.config.close_on_launch {
                        ctx.send_viewport_cmd(ViewportCommand::Close);
                    }
                }
                WorkerEvent::LaunchCanceled { instance_id } => {
                    if matches!(
                        &self.launch_state,
                        LaunchState::Launching { instance_id: active } if active == &instance_id
                    ) {
                        self.busy_label = None;
                        self.launch_cancel_flag = None;
                        self.launch_task = None;
                        self.launch_state = LaunchState::Idle;
                        self.launch_progress = None;
                        self.status_line = "Launch canceled".to_string();
                    }
                }
                WorkerEvent::LaunchFailed { instance_id, error } => {
                    if matches!(
                        &self.launch_state,
                        LaunchState::Launching { instance_id: active } if active == &instance_id
                    ) {
                        self.busy_label = None;
                        self.launch_cancel_flag = None;
                        self.launch_task = None;
                        self.launch_state = LaunchState::Idle;
                        self.launch_progress = None;
                        self.launch_error = Some(error.clone());
                        self.status_line = format!("Launch failed: {error}");
                    }
                }
            }
        }
    }

    fn fetch_manifest_if_needed(&mut self, ctx: egui::Context) {
        if !self.manifest_versions.is_empty() || self.manifest_loading {
            return;
        }
        self.manifest_loading = true;
        let mojang = MojangClient::new(self.http.clone());
        let tx = self.tx.clone();
        self.rt.spawn(async move {
            match mojang.fetch_version_manifest().await {
                Ok(m) => {
                    let _ = tx.send(WorkerEvent::ManifestLoaded(m.versions));
                }
                Err(e) => {
                    let _ = tx.send(WorkerEvent::ManifestFailed(e.to_string()));
                }
            }
            ctx.request_repaint();
        });
    }

    fn spawn_update_check(&mut self, ctx: &egui::Context, manual: bool) {
        if self.update_checking {
            return;
        }
        self.update_checking = true;
        if manual {
            self.update_status = Some(("Checking for updates...".to_string(), theme::TEXT_MUTED));
        }
        let http = self.http.clone();
        let tx = self.tx.clone();
        let ctx_clone = ctx.clone();
        let skipped = self.config.skipped_update_version.clone();
        self.rt.spawn(async move {
            let outcome = check_for_updates(
                &http,
                env!("CARGO_PKG_VERSION"),
                skipped.as_deref(),
                manual,
            )
            .await;
            let _ = tx.send(WorkerEvent::UpdateCheckFinished { outcome, manual });
            ctx_clone.request_repaint();
        });
    }

    fn cache_mod_icon(&mut self, url: String, tex: Option<TextureHandle>) {
        if !self.mod_icons.contains_key(&url) {
            if self.mod_icon_order.len() >= MAX_CACHED_MOD_ICONS {
                if let Some(evicted) = self.mod_icon_order.pop_front() {
                    self.mod_icons.remove(&evicted);
                }
            }
            self.mod_icon_order.push_back(url.clone());
        }
        self.mod_icons.insert(url, tex);
    }

    fn request_mod_icon(&mut self, ctx: egui::Context, url: &str) {
        if self.mod_icons.contains_key(url) || self.mod_icons_pending.contains(url) {
            return;
        }
        self.mod_icons_pending.insert(url.to_string());
        let http = self.http.clone();
        let tx = self.tx.clone();
        let url_owned = url.to_string();

        self.rt.spawn(async move {
            let result = async {
                let resp = http.get(&url_owned).send().await.ok()?;
                if !resp.status().is_success() {
                    return None;
                }
                let bytes = resp.bytes().await.ok()?;
                // Decode PNG/JPEG/WebP and resize to 48x48 on the worker thread to keep RAM tiny.
                let decoded = tokio::task::spawn_blocking(move || {
                    let img = image::load_from_memory(&bytes).ok()?;
                    let thumb = img
                        .resize_exact(
                            MOD_ICON_SIZE,
                            MOD_ICON_SIZE,
                            image::imageops::FilterType::Triangle,
                        )
                        .into_rgba8();
                    let (w, h) = thumb.dimensions();
                    Some((thumb.into_raw(), w, h))
                })
                .await
                .ok()??;
                Some(decoded)
            }
            .await;

            match result {
                Some((rgba, width, height)) => {
                    let _ = tx.send(WorkerEvent::ModIconLoaded {
                        url: url_owned,
                        rgba,
                        width,
                        height,
                    });
                }
                None => {
                    let _ = tx.send(WorkerEvent::ModIconFailed(url_owned));
                }
            }
            ctx.request_repaint();
        });
    }

    fn apply_import_result(
        &mut self,
        kind: ContentKind,
        result: Result<LocalImportSummary, String>,
    ) {
        self.reload_installed_mods();
        match result {
            Ok(summary) => {
                let mut parts = Vec::new();
                if !summary.imported.is_empty() {
                    if summary.imported.len() == 1 {
                        parts.push(format!("Imported {}", summary.imported[0]));
                    } else {
                        parts.push(format!(
                            "Imported {} {}",
                            summary.imported.len(),
                            kind.plural_title().to_lowercase()
                        ));
                    }
                }
                if !summary.skipped_duplicates.is_empty() {
                    parts.push(format!(
                        "Skipped duplicate(s): {}",
                        summary.skipped_duplicates.join(", ")
                    ));
                }
                if !summary.rejected.is_empty() {
                    parts.push(summary.rejected.join(" | "));
                }
                let message = if parts.is_empty() {
                    "No files imported.".to_string()
                } else {
                    parts.join(" · ")
                };
                let color = if !summary.rejected.is_empty() && summary.imported.is_empty() {
                    theme::ERR_RED
                } else if !summary.rejected.is_empty() || !summary.skipped_duplicates.is_empty() {
                    theme::WARN_AMBER
                } else {
                    theme::OK_GREEN
                };
                self.mod_notice = Some((message.clone(), color));
                self.status_line = message;
            }
            Err(err) => {
                self.mod_notice = Some((err.clone(), theme::ERR_RED));
                self.status_line = format!("Import failed: {err}");
            }
        }
    }

    fn select_saved_skin(&mut self, id: String) {
        if let Some(entry) = self.saved_skins.iter().find(|s| s.id == id).cloned() {
            self.selected_skin_id = Some(entry.id.clone());
            self.active_skin_variant = entry.variant;
            if let Some(preview) = self.saved_skin_previews.get(&entry.id) {
                self.skin_raw_rgba =
                    Some((preview.raw_rgba.clone(), preview.width, preview.height));
                self.skin_preview_texture = Some(preview.sheet_tex.clone());
                self.skin_character_texture = preview.front_tex.clone();
            } else {
                self.skin_raw_rgba = None;
                self.skin_preview_texture = None;
                self.skin_character_texture = None;
            }
            self.skin_status = None;
        }
    }

    fn update_selected_skin_variant(&mut self, ctx: &egui::Context, variant: SkinVariant) {
        self.active_skin_variant = variant;
        if let Some(sel_id) = self.selected_skin_id.clone() {
            if let Ok(updated) = set_skin_variant(&self.paths.skins_dir(), &sel_id, variant) {
                if let Some(slot) = self.saved_skins.iter_mut().find(|s| s.id == sel_id) {
                    *slot = updated;
                }
            }
            if let Some(preview) = self.saved_skin_previews.get_mut(&sel_id) {
                preview.front_tex =
                    build_skin_front_preview(&preview.raw_rgba, preview.width, preview.height, variant)
                        .map(|img| {
                            ctx.load_texture(
                                format!("lepton_skin_front_{sel_id}"),
                                img,
                                TextureOptions::NEAREST,
                            )
                        });
                self.skin_character_texture = preview.front_tex.clone();
                return;
            }
        }
        self.rebuild_skin_textures(ctx);
    }

    fn rebuild_skin_textures(&mut self, ctx: &egui::Context) {
        let Some((ref rgba, w, h)) = self.skin_raw_rgba else {
            self.skin_preview_texture = None;
            self.skin_character_texture = None;
            return;
        };
        let sheet = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], rgba);
        self.skin_preview_texture =
            Some(ctx.load_texture("lepton_skin_preview", sheet, TextureOptions::NEAREST));
        self.skin_character_texture =
            build_skin_front_preview(rgba, w, h, self.active_skin_variant).map(|img| {
                ctx.load_texture("lepton_skin_character", img, TextureOptions::NEAREST)
            });
    }

    fn pick_skin_file(&mut self, ctx: egui::Context) {
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let picked = rfd::FileDialog::new()
                .set_title("Choose Minecraft Skin (.png)")
                .add_filter("PNG Skin (*.png)", &["png"])
                .pick_file();
            if let Some(path) = picked {
                let _ = tx.send(WorkerEvent::SkinFilePicked(path));
                ctx.request_repaint();
            }
        });
    }

    fn refresh_active_skin(&mut self, ctx: egui::Context) {
        let Some(session) = self.session.clone() else {
            self.skin_status = Some((
                "Sign in with a Microsoft account to fetch your active skin.".to_string(),
                theme::WARN_AMBER,
            ));
            return;
        };
        self.skin_busy = true;
        let http = self.http.clone();
        let tx = self.tx.clone();
        self.rt.spawn(async move {
            match fetch_active_skin(&http, &session).await {
                Ok(info) => {
                    let preview_rgba = if let Some(ref skin) = info {
                        if let Ok(resp) = http.get(&skin.url).send().await {
                            if let Ok(bytes) = resp.bytes().await {
                                tokio::task::spawn_blocking(move || {
                                    let img = image::load_from_memory(&bytes).ok()?;
                                    let rgba = img.into_rgba8();
                                    let (w, h) = rgba.dimensions();
                                    Some((rgba.into_raw(), w, h))
                                })
                                .await
                                .ok()
                                .flatten()
                            } else {
                                None
                            }
                        } else {
                            None
                        }
                    } else {
                        None
                    };
                    let _ = tx.send(WorkerEvent::SkinLoaded { info, preview_rgba });
                }
                Err(e) => {
                    let _ = tx.send(WorkerEvent::SkinError(e.to_string()));
                }
            }
            ctx.request_repaint();
        });
    }

    fn trigger_skin_upload(&mut self, ctx: egui::Context) {
        let Some(session) = self.session.clone() else {
            self.skin_status = Some((
                "Sign in with a Microsoft account to apply skins.".to_string(),
                theme::ERR_RED,
            ));
            return;
        };
        let Some(entry) = self
            .selected_skin_id
            .as_ref()
            .and_then(|id| self.saved_skins.iter().find(|s| s.id == *id))
            .cloned()
        else {
            self.skin_status = Some((
                "Add and select a skin from your library first.".to_string(),
                theme::WARN_AMBER,
            ));
            return;
        };
        let path = saved_skin_path(&self.paths.skins_dir(), &entry);
        self.skin_busy = true;
        self.skin_status = Some((
            format!("Applying '{}' to Mojang...", entry.name),
            theme::ACCENT_CYAN,
        ));
        let variant = entry.variant;
        let http = self.http.clone();
        let tx = self.tx.clone();
        self.rt.spawn(async move {
            match upload_skin(&http, &session, &path, variant).await {
                Ok(info) => {
                    let _ = tx.send(WorkerEvent::SkinUploaded { info });
                }
                Err(e) => {
                    let _ = tx.send(WorkerEvent::SkinError(e.to_string()));
                }
            }
            ctx.request_repaint();
        });
    }

    fn open_local_import_dialog(&mut self, ctx: egui::Context, kind: ContentKind) {
        let Some(inst) = self.active_instance().cloned() else {
            return;
        };
        let game_dir = PathBuf::from(&inst.game_dir);
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let ext = kind.allowed_extension();
            let filter_label = format!("{} (*.{ext})", kind.plural_title());
            let picked = rfd::FileDialog::new()
                .set_title(format!("Import {}", kind.plural_title()))
                .add_filter(&filter_label, &[ext])
                .pick_files();
            if let Some(paths) = picked {
                if !paths.is_empty() {
                    let res = import_local_content_detailed(&game_dir, kind, &paths, false)
                        .map_err(|e| e.to_string());
                    let _ = tx.send(WorkerEvent::LocalImportFinished { kind, summary: res });
                    ctx.request_repaint();
                }
            }
        });
    }

    fn active_drop_target_kind(&self) -> Option<ContentKind> {
        let inst = self.active_instance()?;
        match self.active_page {
            ActivePage::Mods => Some(ContentKind::Mod),
            ActivePage::Shaders if inst.allow_shaders => Some(ContentKind::Shader),
            ActivePage::ResourcePacks => Some(ContentKind::ResourcePack),
            _ => None,
        }
    }

    fn handle_drag_and_drop(&mut self, ctx: &egui::Context) {
        let Some(kind) = self.active_drop_target_kind() else {
            return;
        };
        let hovering = ctx.input(|i| !i.raw.hovered_files.is_empty());
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect()
        });

        if hovering {
            let screen = ctx.screen_rect();
            let overlay_rect = screen.shrink(16.0);
            egui::Area::new(egui::Id::new("lepton_drop_overlay"))
                .order(egui::Order::Foreground)
                .interactable(false)
                .fixed_pos(overlay_rect.min)
                .show(ctx, |ui| {
                    let (rect, _) =
                        ui.allocate_exact_size(overlay_rect.size(), egui::Sense::hover());
                    ui.painter().rect_filled(
                        rect,
                        egui::CornerRadius::same(theme::RADIUS_CARD),
                        Color32::from_rgba_unmultiplied(15, 23, 36, 205),
                    );
                    // Subtle dashed #38BDF8 border around the drop zone.
                    let stroke = egui::Stroke::new(2.0_f32, theme::ACCENT_CYAN);
                    let dash = 12.0_f32;
                    let gap = 8.0_f32;
                    let mut x = rect.left() + 12.0;
                    while x < rect.right() - 12.0 {
                        let x2 = (x + dash).min(rect.right() - 12.0);
                        ui.painter().line_segment(
                            [egui::pos2(x, rect.top() + 2.0), egui::pos2(x2, rect.top() + 2.0)],
                            stroke,
                        );
                        ui.painter().line_segment(
                            [
                                egui::pos2(x, rect.bottom() - 2.0),
                                egui::pos2(x2, rect.bottom() - 2.0),
                            ],
                            stroke,
                        );
                        x += dash + gap;
                    }
                    let mut y = rect.top() + 12.0;
                    while y < rect.bottom() - 12.0 {
                        let y2 = (y + dash).min(rect.bottom() - 12.0);
                        ui.painter().line_segment(
                            [egui::pos2(rect.left() + 2.0, y), egui::pos2(rect.left() + 2.0, y2)],
                            stroke,
                        );
                        ui.painter().line_segment(
                            [
                                egui::pos2(rect.right() - 2.0, y),
                                egui::pos2(rect.right() - 2.0, y2),
                            ],
                            stroke,
                        );
                        y += dash + gap;
                    }
                    ui.painter().text(
                        rect.center() - egui::vec2(0.0, 10.0),
                        egui::Align2::CENTER_CENTER,
                        format!(
                            "Drop .{} files to import into {}",
                            kind.allowed_extension(),
                            kind.plural_title()
                        ),
                        egui::FontId::proportional(19.0),
                        theme::TEXT_BRIGHT,
                    );
                    ui.painter().text(
                        rect.center() + egui::vec2(0.0, 18.0),
                        egui::Align2::CENTER_CENTER,
                        format!("Copies into active instance's {}/ folder", kind.subdir()),
                        egui::FontId::proportional(12.5),
                        theme::ACCENT_CYAN,
                    );
                });
        }

        if !dropped.is_empty() {
            if let Some(inst) = self.active_instance().cloned() {
                let game_dir = PathBuf::from(&inst.game_dir);
                let result = import_local_content_detailed(&game_dir, kind, &dropped, false)
                    .map_err(|e| e.to_string());
                self.apply_import_result(kind, result);
            }
        }
    }

    fn run_resource_pack_search(&mut self, ctx: egui::Context) {
        let Some(inst) = self.active_instance().cloned() else {
            return;
        };
        self.rp_search_loading = true;
        self.rp_search_error = None;
        self.rp_search_loaded_for = Some(format!(
            "{}:{}:{}",
            inst.id, inst.minecraft_version, self.rp_search_query
        ));
        let query = self.rp_search_query.clone();
        let client = ModrinthClient::new(self.http.clone());
        let tx = self.tx.clone();
        self.rt.spawn(async move {
            match client
                .search_resource_packs(&query, &inst.minecraft_version, 20)
                .await
            {
                Ok(hits) => {
                    let _ = tx.send(WorkerEvent::ResourcePackSearchResults(hits));
                }
                Err(e) => {
                    let _ = tx.send(WorkerEvent::ResourcePackSearchFailed(e.to_string()));
                }
            }
            ctx.request_repaint();
        });
    }

    fn install_resource_pack_from_browser(&mut self, ctx: egui::Context, hit: &ModSearchHit) {
        let Some(inst) = self.active_instance().cloned() else {
            return;
        };
        if self.installing_rp_slugs.contains(&hit.slug) {
            return;
        }
        self.installing_rp_slugs.insert(hit.slug.clone());
        let client = ModrinthClient::new(self.http.clone());
        let paths = self.paths.clone();
        let game_dir = PathBuf::from(&inst.game_dir);
        let slug = hit.slug.clone();
        let title = hit.title.clone();
        let mc_version = inst.minecraft_version.clone();
        let tx = self.tx.clone();

        self.rt.spawn(async move {
            match client
                .install_resource_pack(&paths, &game_dir, &slug, &title, &mc_version)
                .await
            {
                Ok(resolved) => {
                    let msg = format!(
                        "Installed {title} ({})",
                        resolved.version_number.unwrap_or_else(|| "latest".into())
                    );
                    let _ = tx.send(WorkerEvent::ResourcePackInstalled { slug, message: msg });
                }
                Err(e) => {
                    let _ = tx.send(WorkerEvent::ResourcePackInstallFailed(format!(
                        "{title}: {e}"
                    )));
                }
            }
            ctx.request_repaint();
        });
    }

    fn run_shader_search(&mut self, ctx: egui::Context) {
        let Some(inst) = self.active_instance().cloned() else {
            return;
        };
        self.shader_search_loading = true;
        self.shader_search_error = None;
        self.shader_search_loaded_for = Some(format!(
            "{}:{}:{}",
            inst.id, inst.minecraft_version, self.shader_search_query
        ));
        let query = self.shader_search_query.clone();
        let client = ModrinthClient::new(self.http.clone());
        let tx = self.tx.clone();
        self.rt.spawn(async move {
            match client
                .search_shaders(&query, &inst.minecraft_version, 20)
                .await
            {
                Ok(hits) => {
                    let _ = tx.send(WorkerEvent::ShaderSearchResults(hits));
                }
                Err(e) => {
                    let _ = tx.send(WorkerEvent::ShaderSearchFailed(e.to_string()));
                }
            }
            ctx.request_repaint();
        });
    }

    fn install_shader_from_browser(&mut self, ctx: egui::Context, hit: &ModSearchHit) {
        let Some(inst) = self.active_instance().cloned() else {
            return;
        };
        if self.installing_shader_slugs.contains(&hit.slug) {
            return;
        }
        self.installing_shader_slugs.insert(hit.slug.clone());
        let client = ModrinthClient::new(self.http.clone());
        let paths = self.paths.clone();
        let game_dir = PathBuf::from(&inst.game_dir);
        let slug = hit.slug.clone();
        let title = hit.title.clone();
        let mc_version = inst.minecraft_version.clone();
        let loader = inst.loader;
        let tx = self.tx.clone();

        self.rt.spawn(async move {
            match client
                .install_shader(&paths, &game_dir, &slug, &title, &mc_version, loader)
                .await
            {
                Ok(outcome) => {
                    let msg = if let Some(iris) = outcome.installed_iris {
                        let mut extras = vec!["Iris Shaders".to_string()];
                        for d in iris.installed_dependencies {
                            extras.push(d.purpose);
                        }
                        format!("Installed {title} (+ {})", extras.join(", "))
                    } else {
                        format!(
                            "Installed {title} ({})",
                            outcome
                                .shader
                                .version_number
                                .unwrap_or_else(|| "latest".into())
                        )
                    };
                    let _ = tx.send(WorkerEvent::ShaderInstalled { slug, message: msg });
                }
                Err(e) => {
                    let _ = tx.send(WorkerEvent::ShaderInstallFailed(format!("{title}: {e}")));
                }
            }
            ctx.request_repaint();
        });
    }

    fn run_mod_search(&mut self, ctx: egui::Context) {
        let Some(inst) = self.active_instance().cloned() else {
            return;
        };
        self.mod_search_loading = true;
        self.mod_search_error = None;
        self.mod_search_loaded_for = Some(format!(
            "{}:{}:{}",
            inst.id, inst.minecraft_version, self.mod_search_query
        ));
        let query = self.mod_search_query.clone();
        let client = ModrinthClient::new(self.http.clone());
        let tx = self.tx.clone();
        self.rt.spawn(async move {
            match client
                .search_mods(&query, &inst.minecraft_version, inst.loader, 20)
                .await
            {
                Ok(hits) => {
                    let _ = tx.send(WorkerEvent::SearchResults(hits));
                }
                Err(e) => {
                    let _ = tx.send(WorkerEvent::SearchFailed(e.to_string()));
                }
            }
            ctx.request_repaint();
        });
    }

    fn install_mod_from_browser(&mut self, ctx: egui::Context, hit: &ModSearchHit) {
        let Some(inst) = self.active_instance().cloned() else {
            return;
        };
        if self.installing_slugs.contains(&hit.slug) {
            return;
        }
        self.installing_slugs.insert(hit.slug.clone());
        let client = ModrinthClient::new(self.http.clone());
        let paths = self.paths.clone();
        let game_dir = PathBuf::from(&inst.game_dir);
        let known_ids: HashSet<String> = HashSet::new();
        let instance_id = inst.id.clone();
        let slug = hit.slug.clone();
        let project_id = hit.project_id.clone();
        let title = hit.title.clone();
        let mc_version = inst.minecraft_version.clone();
        let tx = self.tx.clone();

        self.rt.spawn(async move {
            // Query by Modrinth project_id so renamed/plugin-typed projects (e.g. Simple Voice Chat 9eGKb6K1) resolve reliably.
            let target_id = if project_id.trim().is_empty() {
                slug.as_str()
            } else {
                project_id.as_str()
            };
            match client
                .install_project_with_deps(
                    &paths,
                    &game_dir,
                    target_id,
                    &title,
                    &mc_version,
                    &known_ids,
                )
                .await
            {
                Ok(mut outcome) => {
                    // Preserve canonical Modrinth slug on primary entry for clean manifest tracking.
                    if outcome.primary.slug == project_id {
                        outcome.primary.slug = slug.clone();
                    }
                    let msg = if outcome.installed_dependencies.is_empty() {
                        format!(
                            "Installed {title} ({})",
                            outcome
                                .primary
                                .version_number
                                .clone()
                                .unwrap_or_else(|| "latest".into())
                        )
                    } else {
                        let dep_names: Vec<String> = outcome
                            .installed_dependencies
                            .iter()
                            .map(|d| d.purpose.clone())
                            .collect();
                        format!("Installed {title} (+ {})", dep_names.join(", "))
                    };
                    let _ = tx.send(WorkerEvent::ModInstalled {
                        instance_id,
                        slug,
                        outcome,
                        message: msg,
                    });
                }
                Err(e) => {
                    let _ = tx.send(WorkerEvent::ModInstallFailed(format!("{title}: {e}")));
                }
            }
            ctx.request_repaint();
        });
    }

    fn install_optimization_stack(&mut self, ctx: egui::Context) {
        let Some(mut inst) = self.active_instance().cloned() else {
            return;
        };
        if inst.loader == ModLoader::Vanilla {
            self.mod_notice = Some((
                "Vanilla instances do not load Fabric mods.".to_string(),
                theme::WARN_AMBER,
            ));
            return;
        }
        self.busy_label = Some("Installing optimization stack...".to_string());
        let client = ModrinthClient::new(self.http.clone());
        let paths = self.paths.clone();
        let tx = self.tx.clone();
        self.rt.spawn(async move {
            let game_dir = PathBuf::from(&inst.game_dir);
            let mods = client
                .sync_curated_stack_for(&paths, &game_dir, &inst.minecraft_version, inst.loader)
                .await;
            let count = mods
                .iter()
                .filter(|m| m.status == lepton_abi::ModStatus::Verified)
                .count();
            let skipped: Vec<String> = mods
                .iter()
                .filter(|m| is_optional_stack_mod_unavailable(m))
                .map(|m| m.slug.clone())
                .collect();
            let failures: Vec<String> = mods
                .iter()
                .filter(|m| {
                    m.status != lepton_abi::ModStatus::Verified
                        && !is_optional_stack_mod_unavailable(m)
                })
                .map(|m| {
                    format!(
                        "{}: {}",
                        m.slug,
                        m.message.as_deref().unwrap_or("unresolved")
                    )
                })
                .collect();
            let total = mods.len().saturating_sub(skipped.len());
            inst.mods = mods;
            let _ = save_instance(&paths, &inst);
            let _ = tx.send(WorkerEvent::InstanceUpdated(inst));
            let _ = tx.send(WorkerEvent::StackSynced {
                count,
                total,
                failures,
                skipped,
            });
            ctx.request_repaint();
        });
    }

    fn cancel_microsoft_login(&mut self) {
        if let Some(flag) = self.auth_cancel_flag.take() {
            flag.store(true, Ordering::SeqCst);
        }
        if let Some(handle) = self.auth_task.take() {
            handle.abort();
        }
        self.pkce_authorize_url = None;
        self.device_code_prompt = None;
        self.busy_label = None;
        self.auth_error = None;
        self.auth_status = Some("Sign-in canceled.".to_string());
        self.status_line = "Sign-in canceled".to_string();
    }

    fn start_microsoft_pkce_login(&mut self, ctx: egui::Context) {
        if let Some(prev_flag) = self.auth_cancel_flag.take() {
            prev_flag.store(true, Ordering::SeqCst);
        }
        if let Some(prev) = self.auth_task.take() {
            prev.abort();
        }
        self.auth_error = None;
        self.allowlist_notice = None;
        self.device_code_prompt = None;
        self.active_page = ActivePage::Accounts;

        let listener = match PkceLoopbackListener::bind() {
            Ok(l) => l,
            Err(e) => {
                self.auth_error = Some(format!(
                    "{e} You can click \"Use Device Code instead\" below."
                ));
                self.status_line = format!("Browser sign-in unavailable: {e}");
                return;
            }
        };

        let auth = AuthClient::new(self.http.clone());
        let pkce = PkceChallenge::generate();
        let redirect_uri = listener.redirect_uri().to_string();
        let authorize_url = pkce.build_authorize_url_with_redirect(auth.client_id(), &redirect_uri);
        let cancel_flag = Arc::new(AtomicBool::new(false));
        let task_cancel = Arc::clone(&cancel_flag);
        let expected_state = pkce.state.clone();
        let verifier = pkce.verifier.clone();
        let tx = self.tx.clone();

        if let Err(e) = open::that(&authorize_url) {
            self.auth_status = Some(format!(
                "Could not auto-open browser ({e}) — click Re-open Browser."
            ));
        } else {
            self.auth_status = Some("Waiting for browser sign-in…".to_string());
        }
        self.busy_label = Some("Waiting for browser sign-in…".to_string());
        self.status_line = "Waiting for Microsoft browser sign-in…".to_string();
        self.pkce_authorize_url = Some(authorize_url);
        self.auth_cancel_flag = Some(cancel_flag);

        let handle = self.rt.spawn(async move {
            let wait_cancel = Arc::clone(&task_cancel);
            let cb_res = tokio::task::spawn_blocking(move || {
                listener.wait_for_callback(
                    &expected_state,
                    &wait_cancel,
                    Duration::from_secs(300),
                )
            })
            .await;

            if task_cancel.load(Ordering::SeqCst) {
                return;
            }

            let code = match cb_res {
                Ok(Ok(c)) => c,
                Ok(Err(e)) => {
                    let _ = tx.send(WorkerEvent::AuthFailed(e.to_string()));
                    ctx.request_repaint();
                    return;
                }
                Err(e) => {
                    let _ = tx.send(WorkerEvent::AuthFailed(format!(
                        "Loopback task panicked: {e}"
                    )));
                    ctx.request_repaint();
                    return;
                }
            };

            let msa_token = match auth
                .exchange_pkce_code_with_redirect(&code, &verifier, &redirect_uri)
                .await
            {
                Ok(t) => t,
                Err(e) => {
                    if !task_cancel.load(Ordering::SeqCst) {
                        let _ = tx.send(WorkerEvent::AuthFailed(e.to_string()));
                        ctx.request_repaint();
                    }
                    return;
                }
            };

            if task_cancel.load(Ordering::SeqCst) {
                return;
            }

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
        self.auth_task = Some(handle);
    }

    fn start_microsoft_login(&mut self, ctx: egui::Context) {
        if let Some(prev_flag) = self.auth_cancel_flag.take() {
            prev_flag.store(true, Ordering::SeqCst);
        }
        if let Some(prev) = self.auth_task.take() {
            prev.abort();
        }
        let cancel_flag = Arc::new(AtomicBool::new(false));
        let task_cancel = Arc::clone(&cancel_flag);
        self.auth_cancel_flag = Some(cancel_flag);
        self.pkce_authorize_url = None;
        self.busy_label = Some("Starting Microsoft OAuth...".to_string());
        self.auth_error = None;
        self.allowlist_notice = None;
        self.auth_status = Some("Requesting Microsoft device code...".to_string());
        self.device_code_prompt = None;
        self.active_page = ActivePage::Accounts;
        let auth = AuthClient::new(self.http.clone());
        let tx = self.tx.clone();

        let handle = self.rt.spawn(async move {
            let dc = match auth.start_device_code_flow().await {
                Ok(dc) => dc,
                Err(e) => {
                    if !task_cancel.load(Ordering::SeqCst) {
                        let _ = tx.send(WorkerEvent::AuthFailed(e.to_string()));
                        ctx.request_repaint();
                    }
                    return;
                }
            };
            if task_cancel.load(Ordering::SeqCst) {
                return;
            }
            let _ = tx.send(WorkerEvent::DeviceCodeReady(dc.clone()));
            ctx.request_repaint();

            let msa_token = match auth.poll_device_code_token(&dc).await {
                Ok(t) => t,
                Err(e) => {
                    if !task_cancel.load(Ordering::SeqCst) {
                        let _ = tx.send(WorkerEvent::AuthFailed(e.to_string()));
                        ctx.request_repaint();
                    }
                    return;
                }
            };
            if task_cancel.load(Ordering::SeqCst) {
                return;
            }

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
        self.auth_task = Some(handle);
    }

    fn cancel_launch(&mut self) {
        if let Some(flag) = self.launch_cancel_flag.take() {
            flag.store(true, Ordering::SeqCst);
        }
        if let Some(handle) = self.launch_task.take() {
            handle.abort();
        }
        self.launch_state = LaunchState::Idle;
        self.busy_label = None;
        self.launch_progress = None;
        self.launch_error = None;
        self.status_line = "Launch canceled".to_string();
    }

    fn stop_running_instance(&mut self, jvm_pid: u32) {
        match terminate_process(jvm_pid) {
            Ok(()) => {
                self.status_line = format!("Stopped game process (PID {jvm_pid})");
            }
            Err(e) => {
                self.status_line = format!("Game exited or could not stop PID {jvm_pid}: {e}");
            }
        }
        self.launch_state = LaunchState::Idle;
        self.launch_progress = None;
        if self.config.discord_rpc_enabled && self.discord_rpc.is_none() {
            self.discord_rpc = Some(DiscordRpcHandle::start_in_launcher());
        }
    }

    fn instance_action_button(
        &self,
        ui: &mut egui::Ui,
        instance_id: &str,
        min_size: egui::Vec2,
    ) -> InstanceAction {
        let is_launching_this = matches!(
            &self.launch_state,
            LaunchState::Launching { instance_id: id } if id == instance_id
        );
        let running_this_pid = match &self.launch_state {
            LaunchState::Running {
                instance_id: id,
                jvm_pid,
            } if id == instance_id => Some(*jvm_pid),
            _ => None,
        };
        let other_active = match &self.launch_state {
            LaunchState::Idle => false,
            LaunchState::Launching { instance_id: id }
            | LaunchState::Running {
                instance_id: id, ..
            } => id != instance_id,
        };

        if is_launching_this {
            if theme::danger_action_button(ui, "Cancel Launch", min_size)
                .on_hover_text("Abort the active launch")
                .clicked()
            {
                return InstanceAction::CancelLaunch;
            }
            return InstanceAction::None;
        }

        if let Some(pid) = running_this_pid {
            if theme::danger_action_button(ui, "■  Stop", min_size)
                .on_hover_text(format!("Running (PID {pid}) — click to stop"))
                .clicked()
            {
                return InstanceAction::Stop(pid);
            }
            return InstanceAction::None;
        }

        let play_enabled = !other_active && self.busy_label.is_none();
        let resp = theme::primary_button(ui, "▶  PLAY", min_size, play_enabled);
        if resp
            .on_disabled_hover_text("Another launch or task is currently in progress.")
            .clicked()
        {
            return InstanceAction::Play;
        }
        InstanceAction::None
    }

    fn trigger_launch_instance(&mut self, ctx: egui::Context, instance_id: String) {
        if !matches!(self.launch_state, LaunchState::Idle) {
            return;
        }
        let Some(mut instance) = self.instances.iter().find(|i| i.id == instance_id).cloned()
        else {
            return;
        };
        self.selected_instance_id = instance.id.clone();

        let Some(session) = self.session.clone() else {
            let msg =
                "Sign in with Microsoft or enable Offline Mode in the bottom-left sidebar."
                    .to_string();
            self.launch_error = Some(msg.clone());
            self.status_line = msg;
            return;
        };

        let validation = validate_danger_zone(&self.config.danger_zone, self.system_mem.total_mb);
        if !validation.is_valid() {
            let msg = format!(
                "Blocked by JVM validation: {}",
                validation.errors.join(" | ")
            );
            self.launch_error = Some(msg.clone());
            self.status_line = msg;
            self.active_page = ActivePage::Settings;
            self.danger_zone_open = true;
            return;
        }

        let cancel_flag = Arc::new(AtomicBool::new(false));
        self.launch_state = LaunchState::Launching {
            instance_id: instance.id.clone(),
        };
        self.launch_cancel_flag = Some(Arc::clone(&cancel_flag));
        self.launch_error = None;
        self.launch_progress = Some(("Resolving manifest...".to_string(), 0.03));
        self.busy_label = Some("Resolving manifest...".to_string());

        let http = self.http.clone();
        let paths = self.paths.clone();
        let global_ram_mb = self.config.global_ram_mb;
        let discord_rpc_enabled = self.config.discord_rpc_enabled;
        let danger_zone = self.config.danger_zone.clone();
        let tx = self.tx.clone();
        let task_instance_id = instance.id.clone();

        let handle = self.rt.spawn(async move {
            let progress_tx = tx.clone();
            let progress_ctx = ctx.clone();
            let progress_inst_id = task_instance_id.clone();
            let progress_cancel = Arc::clone(&cancel_flag);
            let spec_res = prepare_full_boot_spec(
                &http,
                &paths,
                &mut instance,
                &session,
                global_ram_mb,
                &danger_zone,
                move |stage| {
                    if progress_cancel.load(Ordering::SeqCst) {
                        return;
                    }
                    let _ = progress_tx.send(WorkerEvent::LaunchProgress {
                        instance_id: progress_inst_id.clone(),
                        label: stage.label(),
                        fraction: stage.fraction(),
                    });
                    progress_ctx.request_repaint();
                },
            )
            .await;

            if cancel_flag.load(Ordering::SeqCst) {
                let _ = tx.send(WorkerEvent::LaunchCanceled {
                    instance_id: task_instance_id,
                });
                ctx.request_repaint();
                return;
            }

            let _ = tx.send(WorkerEvent::InstanceUpdated(instance));
            let mut spec = match spec_res {
                Ok(s) => s,
                Err(e) => {
                    let _ = tx.send(WorkerEvent::LaunchFailed {
                        instance_id: task_instance_id,
                        error: e.to_string(),
                    });
                    ctx.request_repaint();
                    return;
                }
            };
            spec.discord_rpc_enabled = discord_rpc_enabled;

            let handoff_cancel = Arc::clone(&cancel_flag);
            let handoff_res =
                tokio::task::spawn_blocking(move || spawn_and_handoff_cancellable(spec, &handoff_cancel))
                    .await;
            if cancel_flag.load(Ordering::SeqCst) {
                if let Ok(Ok(jvm_pid)) = handoff_res {
                    let _ = terminate_process(jvm_pid);
                }
                let _ = tx.send(WorkerEvent::LaunchCanceled {
                    instance_id: task_instance_id,
                });
                ctx.request_repaint();
                return;
            }
            match handoff_res {
                Ok(Ok(jvm_pid)) => {
                    let _ = tx.send(WorkerEvent::LaunchHandedOff {
                        instance_id: task_instance_id,
                        jvm_pid,
                    });
                }
                Ok(Err(e)) => {
                    let _ = tx.send(WorkerEvent::LaunchFailed {
                        instance_id: task_instance_id,
                        error: e.to_string(),
                    });
                }
                Err(e) => {
                    let _ = tx.send(WorkerEvent::LaunchFailed {
                        instance_id: task_instance_id,
                        error: format!("Daemon handoff task panicked: {e}"),
                    });
                }
            }
            ctx.request_repaint();
        });
        self.launch_task = Some(handle);
    }

    fn refresh_developer_session(&mut self) {
        if self.config.developer_mode {
            let trimmed = self.config.developer_username.trim().to_string();
            let active_name = if !trimmed.is_empty() {
                trimmed
            } else if let Some(first) = self.config.offline_accounts.first().cloned() {
                self.config.developer_username = first.clone();
                first
            } else {
                self.session = None;
                let _ = save_config(&self.paths, &self.config);
                return;
            };
            match offline_session(&active_name) {
                Ok(sess) => {
                    if !self
                        .config
                        .offline_accounts
                        .iter()
                        .any(|u| u.eq_ignore_ascii_case(&active_name))
                    {
                        self.config.offline_accounts.push(active_name);
                    }
                    self.session = Some(sess);
                    self.auth_error = None;
                }
                Err(e) => {
                    self.auth_error = Some(e.to_string());
                }
            }
        } else {
            self.session = self
                .saved_msa_session
                .clone()
                .or_else(|| self.token_store.load().ok().flatten());
        }
        let _ = save_config(&self.paths, &self.config);
    }

    fn add_offline_account(&mut self) {
        let trimmed = self.offline_account_draft.trim().to_string();
        match offline_session(&trimmed) {
            Ok(sess) => {
                if !self
                    .config
                    .offline_accounts
                    .iter()
                    .any(|u| u.eq_ignore_ascii_case(&trimmed))
                {
                    self.config.offline_accounts.push(trimmed.clone());
                }
                self.config.developer_username = trimmed.clone();
                self.config.developer_mode = true;
                self.session = Some(sess);
                self.offline_account_draft.clear();
                self.offline_account_error = None;
                self.status_line = format!("Switched to offline account '{trimmed}'");
                let _ = save_config(&self.paths, &self.config);
            }
            Err(e) => {
                self.offline_account_error = Some(e.to_string());
            }
        }
    }

    fn switch_to_offline_account(&mut self, username: &str) {
        if let Ok(sess) = offline_session(username) {
            self.config.developer_mode = true;
            self.config.developer_username = username.to_string();
            self.session = Some(sess);
            self.auth_error = None;
            self.status_line = format!("Active account: {username} (Offline)");
            let _ = save_config(&self.paths, &self.config);
        }
    }

    fn switch_to_microsoft_account(&mut self) {
        if let Some(msa) = self.saved_msa_session.clone() {
            self.config.developer_mode = false;
            self.status_line = format!("Active account: {} (Microsoft)", msa.username);
            self.session = Some(msa);
            self.auth_error = None;
            let _ = save_config(&self.paths, &self.config);
        }
    }

    fn remove_offline_account(&mut self, username: &str) {
        self.config
            .offline_accounts
            .retain(|u| !u.eq_ignore_ascii_case(username));
        let was_active = self.session.as_ref().is_some_and(|s| {
            s.mode == AuthMode::DeveloperOffline && s.username.eq_ignore_ascii_case(username)
        });
        if was_active {
            if let Some(next_off) = self.config.offline_accounts.first().cloned() {
                self.config.developer_username = next_off.clone();
                self.session = offline_session(&next_off).ok();
            } else if let Some(msa) = self.saved_msa_session.clone() {
                self.config.developer_mode = false;
                self.session = Some(msa);
            } else {
                self.config.developer_username.clear();
                self.session = None;
            }
        }
        self.status_line = format!("Removed offline account '{username}'");
        let _ = save_config(&self.paths, &self.config);
    }

    fn render_sidebar(&mut self, ctx: &egui::Context) {
        egui::SidePanel::left("lepton_sidebar")
            .exact_width(228.0)
            .resizable(false)
            .frame(
                egui::Frame::new()
                    .fill(theme::BG_SIDEBAR)
                    .stroke(egui::Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
                    .inner_margin(egui::Margin::same(14)),
            )
            .show(ctx, |ui| {
                // Brand header with embedded transparent-corner app icon
                ui.horizontal(|ui| {
                    if let Some(ref tex) = self.logo_texture {
                        ui.add(
                            egui::Image::new(tex)
                                .fit_to_exact_size(egui::vec2(32.0, 32.0))
                                .corner_radius(egui::CornerRadius::same(7)),
                        );
                    }
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        ui.label(
                            RichText::new("Lepton Launcher")
                                .size(14.5)
                                .strong()
                                .color(theme::TEXT_PRIMARY),
                        );
                        ui.label(
                            RichText::new(concat!("v", env!("CARGO_PKG_VERSION")))
                                .size(10.5)
                                .color(theme::TEXT_DIM),
                        );
                    });
                });

                ui.add_space(18.0);

                // Primary navigation items
                for (page, icon, label) in [
                    (ActivePage::Instances, "▦", "Instances"),
                    (ActivePage::Mods, "◈", "Mods"),
                    (ActivePage::Shaders, "✦", "Shaders"),
                    (ActivePage::ResourcePacks, "▤", "Resource Packs"),
                    (ActivePage::Skins, "◉", "Skins"),
                    (ActivePage::Accounts, "◎", "Accounts"),
                    (ActivePage::Settings, "⚙", "Settings"),
                ] {
                    let active = self.active_page == page;
                    let fill = if active {
                        Color32::from_rgb(20, 38, 52)
                    } else {
                        Color32::TRANSPARENT
                    };
                    let stroke = if active {
                        egui::Stroke::new(1.0_f32, Color32::from_rgb(44, 114, 152))
                    } else {
                        egui::Stroke::NONE
                    };
                    let text_color = if active {
                        theme::ACCENT_CYAN
                    } else {
                        theme::TEXT_MUTED
                    };
                    let btn = egui::Button::new(
                        RichText::new(format!("{icon}  {label}"))
                            .size(13.5)
                            .color(text_color),
                    )
                    .fill(fill)
                    .stroke(stroke)
                    .corner_radius(egui::CornerRadius::same(theme::RADIUS_CONTROL))
                    .min_size(egui::vec2(ui.available_width(), 36.0));
                    if theme::clickable_cursor(ui.add(btn)).clicked() {
                        self.active_page = page;
                        if page == ActivePage::Instances {
                            self.managing_instance_id = None;
                        }
                        if matches!(
                            page,
                            ActivePage::Mods | ActivePage::Shaders | ActivePage::ResourcePacks
                        ) {
                            self.reload_installed_mods();
                        }
                    }
                }

                // Push single unified Account / Developer Mode card cleanly inside bottom margin.
                ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                    ui.add_space(2.0);
                    let dev_on = self.config.developer_mode;
                    let card_bg = if dev_on {
                        Color32::from_rgb(32, 24, 48)
                    } else {
                        theme::BG_CARD
                    };
                    let card_border = if dev_on {
                        theme::ACCENT_VIOLET
                    } else {
                        theme::BORDER_SUBTLE
                    };

                    egui::Frame::new()
                        .fill(card_bg)
                        .stroke(egui::Stroke::new(1.0_f32, card_border))
                        .corner_radius(egui::CornerRadius::same(theme::RADIUS_CARD))
                        .inner_margin(egui::Margin::symmetric(10, 8))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.spacing_mut().item_spacing.y = 6.0;

                            // Minimal active account status readout (account creation & switching live in Accounts tab).
                            ui.horizontal(|ui| {
                                match &self.session {
                                    Some(s) if s.mode == AuthMode::Microsoft => {
                                        ui.label(
                                            RichText::new("●")
                                                .size(9.5)
                                                .color(theme::OK_GREEN),
                                        );
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(&s.username)
                                                    .size(12.0)
                                                    .strong()
                                                    .color(theme::TEXT_BRIGHT),
                                            )
                                            .truncate(),
                                        );
                                    }
                                    Some(s) => {
                                        ui.label(
                                            RichText::new("●")
                                                .size(9.5)
                                                .color(theme::ACCENT_VIOLET),
                                        );
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(&s.username)
                                                    .size(12.0)
                                                    .strong()
                                                    .color(Color32::from_rgb(196, 181, 253)),
                                            )
                                            .truncate(),
                                        );
                                    }
                                    None => {
                                        ui.label(
                                            RichText::new("No active account")
                                                .size(11.5)
                                                .color(theme::TEXT_DIM),
                                        );
                                    }
                                }
                            });

                            // Subtle divider above Offline Mode toggle row.
                            let (div_rect, _) = ui.allocate_exact_size(
                                egui::vec2(ui.available_width(), 1.0),
                                egui::Sense::hover(),
                            );
                            ui.painter().rect_filled(div_rect, 0.0, theme::BORDER_SUBTLE);

                            ui.horizontal(|ui| {
                                let label_text = if dev_on {
                                    RichText::new("Offline Mode")
                                        .size(11.5)
                                        .strong()
                                        .color(Color32::from_rgb(196, 181, 253))
                                } else {
                                    RichText::new("Offline Mode")
                                        .size(11.5)
                                        .color(theme::TEXT_MUTED)
                                };
                                ui.label(label_text);
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        let mut toggle = self.config.developer_mode;
                                        if theme::toggle_switch(
                                            ui,
                                            &mut toggle,
                                            theme::ACCENT_VIOLET,
                                        )
                                        .changed()
                                        {
                                            self.config.developer_mode = toggle;
                                            self.refresh_developer_session();
                                        }
                                    },
                                );
                            });
                        });
                });
            });
    }

    fn render_instances_page(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        if let Some(managing_id) = self.managing_instance_id.clone() {
            if self.instances.iter().any(|i| i.id == managing_id) {
                self.render_manage_instance_page(ui, ctx, &managing_id);
                return;
            }
            self.managing_instance_id = None;
        }

        let busy = self.busy_label.is_some();

        // Top action bar
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.heading(
                    RichText::new("Instances")
                        .size(22.0)
                        .strong()
                        .color(theme::TEXT_BRIGHT),
                );
                ui.label(
                    RichText::new(format!("{} installed · Select an instance to play or manage mods", self.instances.len()))
                        .size(12.0)
                        .color(theme::TEXT_MUTED),
                );
            });

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let new_btn = egui::Button::new(
                    RichText::new("+ New Instance")
                        .strong()
                        .color(Color32::from_rgb(10, 14, 20)),
                )
                .fill(theme::ACCENT_CYAN)
                .min_size(egui::vec2(138.0, 34.0));
                if ui.add(new_btn).clicked() {
                    self.new_instance = NewInstanceDraft {
                        open: true,
                        ..Default::default()
                    };
                    self.fetch_manifest_if_needed(ctx.clone());
                }

                theme::styled_text_edit(
                    ui,
                    &mut self.instance_filter,
                    "Search instances...",
                    185.0,
                );
            });
        });

        // Boot progress bar & error banner
        if let Some((ref label, fraction)) = self.launch_progress {
            ui.add_space(6.0);
            theme::card_frame().inner_margin(egui::Margin::same(12)).show(ui, |ui| {
                ui.add(
                    egui::ProgressBar::new(fraction)
                        .text(label.clone())
                        .desired_width(ui.available_width())
                        .animate(busy),
                );
            });
        }

        let mut dismiss_error = false;
        if let Some(ref err) = self.launch_error {
            ui.add_space(6.0);
            theme::danger_frame().inner_margin(egui::Margin::same(12)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("✖ {err}")).size(12.0).color(theme::ERR_RED));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("Dismiss").clicked() {
                            dismiss_error = true;
                        }
                    });
                });
            });
        }
        if dismiss_error {
            self.launch_error = None;
        }

        ui.add_space(8.0);

        // Prism-style responsive card grid
        let filter = self.instance_filter.trim().to_ascii_lowercase();
        let filtered: Vec<InstanceConfig> = self
            .instances
            .iter()
            .filter(|i| {
                filter.is_empty()
                    || i.name.to_ascii_lowercase().contains(&filter)
                    || i.minecraft_version.to_ascii_lowercase().contains(&filter)
            })
            .cloned()
            .collect();

        let available_w = ui.available_width();
        let cols = if available_w >= 820.0 {
            3
        } else if available_w >= 540.0 {
            2
        } else {
            1
        };
        let card_gap = 12.0_f32;
        let card_w = ((available_w - card_gap * (cols as f32 - 1.0)) / cols as f32).max(230.0);

        let mut launch_id: Option<String> = None;
        let mut cancel_requested = false;
        let mut stop_pid: Option<u32> = None;
        let mut manage_id: Option<String> = None;
        let mut delete_confirmed_id: Option<String> = None;

        for row in filtered.chunks(cols) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = card_gap;
                for inst in row {
                    let selected = inst.id == self.selected_instance_id;
                    ui.allocate_ui_with_layout(
                        egui::vec2(card_w, 168.0),
                        egui::Layout::top_down(egui::Align::LEFT),
                        |ui| {
                            theme::instance_card_frame(selected).show(ui, |ui| {
                                ui.set_min_size(egui::vec2(card_w - 32.0, 134.0));

                                // Icon + title row with real texture (Lepton or pixel-art Grass Block)
                                ui.horizontal(|ui| {
                                    let use_grass = inst.icon.as_deref() == Some("grass");
                                    if use_grass {
                                        ui.add(
                                            egui::Image::new(&self.grass_icon_texture)
                                                .fit_to_exact_size(egui::vec2(34.0, 34.0))
                                                .corner_radius(egui::CornerRadius::same(7)),
                                        );
                                    } else if let Some(ref tex) = self.logo_texture {
                                        ui.add(
                                            egui::Image::new(tex)
                                                .fit_to_exact_size(egui::vec2(34.0, 34.0))
                                                .corner_radius(egui::CornerRadius::same(7)),
                                        );
                                    }
                                    ui.vertical(|ui| {
                                        ui.spacing_mut().item_spacing.y = 1.0;
                                        ui.label(
                                            RichText::new(&inst.name)
                                                .size(15.0)
                                                .strong()
                                                .color(theme::TEXT_BRIGHT),
                                        );
                                        ui.label(
                                            RichText::new(format_last_played(inst.last_played))
                                                .size(11.0)
                                                .color(theme::TEXT_MUTED),
                                        );
                                    });
                                });

                                ui.add_space(6.0);

                                // Badges row: MC version + Loader pill + mod count
                                ui.horizontal(|ui| {
                                    theme::pill_frame(
                                        Color32::from_rgb(26, 30, 39),
                                        theme::BORDER_SUBTLE,
                                    )
                                    .show(ui, |ui| {
                                        ui.label(
                                            RichText::new(&inst.minecraft_version)
                                                .size(11.0)
                                                .monospace()
                                                .color(theme::TEXT_PRIMARY),
                                        );
                                    });
                                    let (bg, border, fg) = theme::loader_badge_colors(inst.loader);
                                    theme::pill_frame(bg, border).show(ui, |ui| {
                                        ui.label(
                                            RichText::new(inst.loader.display_name())
                                                .size(11.0)
                                                .color(fg),
                                        );
                                    });
                                    let mod_count = list_installed_mods(std::path::Path::new(&inst.game_dir))
                                        .map(|l| l.iter().filter(|m| m.enabled).count())
                                        .unwrap_or(inst.mods.len());
                                    ui.label(
                                        RichText::new(format!("{mod_count} mods"))
                                            .size(11.0)
                                            .color(theme::TEXT_MUTED),
                                    );
                                });

                                ui.add_space(10.0);

                                // Card actions
                                ui.horizontal(|ui| {
                                    match self.instance_action_button(
                                        ui,
                                        &inst.id,
                                        egui::vec2(102.0, 32.0),
                                    ) {
                                        InstanceAction::Play => {
                                            launch_id = Some(inst.id.clone());
                                        }
                                        InstanceAction::CancelLaunch => {
                                            cancel_requested = true;
                                        }
                                        InstanceAction::Stop(pid) => {
                                            stop_pid = Some(pid);
                                        }
                                        InstanceAction::None => {}
                                    }

                                    if theme::secondary_button(ui, "Manage").clicked() {
                                        manage_id = Some(inst.id.clone());
                                    }

                                    if self.instances.len() > 1 {
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                if self.confirm_delete_id.as_deref()
                                                    == Some(inst.id.as_str())
                                                {
                                                    if ui
                                                        .small_button(
                                                            RichText::new("Confirm")
                                                                .color(theme::ERR_RED),
                                                        )
                                                        .clicked()
                                                    {
                                                        delete_confirmed_id =
                                                            Some(inst.id.clone());
                                                    }
                                                } else if ui
                                                    .small_button(
                                                        RichText::new("×").color(theme::TEXT_DIM),
                                                    )
                                                    .on_hover_text("Delete instance")
                                                    .clicked()
                                                {
                                                    self.confirm_delete_id =
                                                        Some(inst.id.clone());
                                                }
                                            },
                                        );
                                    }
                                });
                            });
                        },
                    );
                }
            });
            ui.add_space(6.0);
        }

        if cancel_requested {
            self.cancel_launch();
        }
        if let Some(pid) = stop_pid {
            self.stop_running_instance(pid);
        }
        if let Some(id) = launch_id {
            self.trigger_launch_instance(ctx.clone(), id);
        }
        if let Some(id) = manage_id {
            if let Some(name) = self
                .instances
                .iter()
                .find(|i| i.id == id)
                .map(|i| i.name.clone())
            {
                self.manage_name_draft = name;
            }
            self.select_instance(id.clone());
            self.managing_instance_id = Some(id);
            self.mod_notice = None;
        }
        if let Some(id) = delete_confirmed_id {
            let _ = delete_instance(&self.paths, &id);
            self.instances.retain(|i| i.id != id);
            self.confirm_delete_id = None;
            if self.selected_instance_id == id {
                if let Some(first) = self.instances.first().cloned() {
                    self.select_instance(first.id);
                }
            }
            self.status_line = format!("Deleted instance '{id}'");
        }
    }

    fn render_manage_instance_page(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        instance_id: &str,
    ) {
        let Some(inst) = self.instances.iter().find(|i| i.id == instance_id).cloned() else {
            self.managing_instance_id = None;
            return;
        };

        // Top navigation bar
        ui.horizontal(|ui| {
            if theme::back_button(ui, "Back to Instances").clicked() {
                self.managing_instance_id = None;
                return;
            }
        });
        if self.managing_instance_id.is_none() {
            return;
        }

        ui.add_space(4.0);

        // Header card: icon, editable name, read-only version/loader badges, Play button
        let mut save_name_now = false;
        let mut manage_action = InstanceAction::None;
        theme::card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                // Instance icon (48×48)
                let (icon_rect, _) =
                    ui.allocate_exact_size(egui::vec2(48.0, 48.0), egui::Sense::hover());
                ui.painter().rect(
                    icon_rect,
                    egui::CornerRadius::same(10),
                    Color32::from_rgb(20, 26, 36),
                    egui::Stroke::new(1.0_f32, theme::BORDER_SUBTLE),
                    egui::StrokeKind::Inside,
                );
                let img_rect = icon_rect.shrink(6.0);
                if inst.icon.as_deref() == Some("grass") {
                    ui.put(
                        img_rect,
                        egui::Image::new(&self.grass_icon_texture)
                            .fit_to_exact_size(egui::vec2(36.0, 36.0))
                            .corner_radius(egui::CornerRadius::same(5)),
                    );
                } else if let Some(ref tex) = self.logo_texture {
                    ui.put(
                        img_rect,
                        egui::Image::new(tex)
                            .fit_to_exact_size(egui::vec2(36.0, 36.0))
                            .corner_radius(egui::CornerRadius::same(5)),
                    );
                }

                ui.add_space(8.0);

                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        let name_w = (ui.available_width() - 220.0).clamp(160.0, 340.0);
                        let resp = theme::styled_text_edit(
                            ui,
                            &mut self.manage_name_draft,
                            "Instance name",
                            name_w,
                        );
                        let enter = resp.lost_focus()
                            && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        if theme::secondary_button(ui, "Save").clicked()
                            || enter
                            || resp.lost_focus()
                        {
                            save_name_now = true;
                        }
                    });

                    ui.horizontal(|ui| {
                        // Read-only MC version & loader badges
                        theme::pill_frame(Color32::from_rgb(26, 30, 39), theme::BORDER_SUBTLE)
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(&inst.minecraft_version)
                                        .size(11.0)
                                        .monospace()
                                        .color(theme::TEXT_PRIMARY),
                                );
                            });
                        let (bg, border, fg) = theme::loader_badge_colors(inst.loader);
                        theme::pill_frame(bg, border).show(ui, |ui| {
                            ui.label(
                                RichText::new(inst.loader.display_name())
                                    .size(11.0)
                                    .color(fg),
                            );
                        });
                    });
                });

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    manage_action =
                        self.instance_action_button(ui, &inst.id, egui::vec2(118.0, 36.0));
                });
            });
        });

        if save_name_now {
            let trimmed = self.manage_name_draft.trim().to_string();
            if !trimmed.is_empty() && trimmed != inst.name {
                if let Some(slot) = self.instances.iter_mut().find(|i| i.id == inst.id) {
                    slot.name = trimmed.clone();
                    match save_instance(&self.paths, slot) {
                        Ok(()) => {
                            self.status_line = format!("Renamed instance to '{trimmed}'");
                        }
                        Err(e) => {
                            self.status_line = format!("Failed to save instance name: {e}");
                        }
                    }
                }
            } else if trimmed.is_empty() {
                self.manage_name_draft = inst.name.clone();
            }
        }
        match manage_action {
            InstanceAction::Play => {
                self.trigger_launch_instance(ctx.clone(), inst.id.clone());
            }
            InstanceAction::CancelLaunch => {
                self.cancel_launch();
            }
            InstanceAction::Stop(pid) => {
                self.stop_running_instance(pid);
            }
            InstanceAction::None => {}
        }

        // Quick Actions card
        theme::card_frame()
            .inner_margin(egui::Margin::symmetric(14, 10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    if theme::secondary_button(ui, "Open Folder").clicked() {
                        if let Err(e) = open::that(&inst.game_dir) {
                            self.status_line = format!("Failed to open folder: {e}");
                        }
                    }

                    let can_delete = self.instances.len() > 1;
                    ui.add_enabled_ui(can_delete, |ui| {
                        let resp = theme::uninstall_button(ui, "Delete Instance", 118.0);
                        let resp = if can_delete {
                            resp.on_hover_text("Delete this instance permanently")
                        } else {
                            resp.on_disabled_hover_text("At least one instance is required.")
                        };
                        if resp.clicked() {
                            self.confirm_delete_instance =
                                Some((inst.id.clone(), inst.name.clone()));
                        }
                    });

                    ui.add_space(6.0);
                    ui.add(
                        egui::Label::new(
                            RichText::new(&inst.game_dir)
                                .size(11.0)
                                .monospace()
                                .color(theme::TEXT_DIM),
                        )
                        .truncate(),
                    )
                    .on_hover_text(&inst.game_dir);
                });
            });

        ui.add_space(6.0);

        // Installed Mods section scoped to this instance
        let header_w = ui.available_width();
        ui.allocate_ui_with_layout(
            egui::vec2(header_w, 34.0),
            egui::Layout::right_to_left(egui::Align::Center),
            |ui| {
                ui.add_space(2.0);
                if theme::secondary_button(ui, "Refresh").clicked() {
                    self.reload_installed_mods();
                }
                ui.add_space(6.0);
                let can_add = inst.loader != ModLoader::Vanilla;
                let add_btn = egui::Button::new(
                    RichText::new("+ Add Mods")
                        .size(12.5)
                        .strong()
                        .color(Color32::from_rgb(10, 14, 20)),
                )
                .fill(theme::ACCENT_CYAN)
                .corner_radius(egui::CornerRadius::same(theme::RADIUS_CONTROL))
                .min_size(egui::vec2(104.0, 30.0));
                let add_resp = if can_add {
                    theme::clickable_cursor(ui.add_enabled(true, add_btn))
                } else {
                    ui.add_enabled(false, add_btn)
                };
                if add_resp
                    .on_disabled_hover_text("Vanilla instances do not load Fabric mods.")
                    .clicked()
                {
                    self.select_instance(inst.id.clone());
                    self.active_page = ActivePage::Mods;
                    self.mods_tab = ModsSubTab::Browse;
                    self.focus_mod_search = true;
                    let key = format!(
                        "{}:{}:{}",
                        inst.id, inst.minecraft_version, self.mod_search_query
                    );
                    if self.mod_search_loaded_for.as_deref() != Some(key.as_str()) {
                        self.run_mod_search(ctx.clone());
                    }
                }

                let left_w = ui.available_width().max(80.0);
                ui.allocate_ui_with_layout(
                    egui::vec2(left_w, 34.0),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.label(
                            RichText::new(format!("Installed Mods ({})", self.installed_mods.len()))
                                .size(15.0)
                                .strong()
                                .color(theme::TEXT_BRIGHT),
                        );
                    },
                );
            },
        );

        if let Some((ref notice, color)) = self.mod_notice {
            ui.label(RichText::new(notice).size(12.0).color(color));
        }

        if self.installed_mods.is_empty() {
            theme::card_frame().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    RichText::new("No mod JARs installed in this instance yet. Click '+ Add Mods' to browse Modrinth.")
                        .size(12.0)
                        .color(theme::TEXT_MUTED),
                );
            });
        } else {
            self.render_installed_mod_rows(ui, ctx, &inst);
        }
    }

    fn render_new_instance_modal(&mut self, ctx: &egui::Context) {
        if !self.new_instance.open {
            return;
        }
        let esc_pressed = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        let mut backdrop_clicked = false;
        let mut close_clicked = false;
        let mut cancel_clicked = false;
        let mut create_now = false;

        // Dim clickable backdrop so clicking outside the modal closes it cleanly.
        let screen = ctx.screen_rect();
        egui::Area::new(egui::Id::new("new_instance_backdrop"))
            .fixed_pos(screen.min)
            .order(egui::Order::Middle)
            .show(ctx, |ui| {
                let (rect, resp) = ui.allocate_exact_size(screen.size(), egui::Sense::click());
                ui.painter()
                    .rect_filled(rect, 0.0, Color32::from_rgba_unmultiplied(6, 8, 12, 165));
                if resp.clicked() {
                    backdrop_clicked = true;
                }
            });

        egui::Window::new("New Instance")
            .id(egui::Id::new("new_instance_modal_window"))
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .order(egui::Order::Foreground)
            .frame(theme::modal_frame())
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .fixed_size(egui::vec2(500.0, 496.0))
            .show(ctx, |ui| {
                ui.set_width(ui.available_width());

                // Custom header bar with spacious 32×32 close target.
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("New Instance")
                            .size(16.0)
                            .strong()
                            .color(theme::TEXT_BRIGHT),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let (btn_rect, btn_resp) =
                            ui.allocate_exact_size(egui::vec2(32.0, 32.0), egui::Sense::click());
                        let bg = if btn_resp.hovered() {
                            theme::BG_HOVER
                        } else {
                            Color32::TRANSPARENT
                        };
                        let fg = if btn_resp.hovered() {
                            theme::TEXT_BRIGHT
                        } else {
                            theme::TEXT_MUTED
                        };
                        ui.painter().rect_filled(
                            btn_rect,
                            egui::CornerRadius::same(theme::RADIUS_CONTROL),
                            bg,
                        );
                        ui.painter().text(
                            btn_rect.center(),
                            egui::Align2::CENTER_CENTER,
                            "×",
                            egui::FontId::proportional(19.0),
                            fg,
                        );
                        if btn_resp.on_hover_text("Close (Esc)").clicked() {
                            close_clicked = true;
                        }
                    });
                });
                ui.add_space(4.0);

                ui.label(
                    RichText::new("Instance Name")
                        .size(12.0)
                        .color(theme::TEXT_MUTED),
                );
            theme::styled_text_edit(
                ui,
                &mut self.new_instance.name,
                &format!("Lepton {}", self.new_instance.mc_version),
                ui.available_width(),
            );

            ui.add_space(6.0);
            ui.label(RichText::new("Icon").size(12.0).color(theme::TEXT_MUTED));
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                for (icon_key, tooltip) in [("lepton", "Lepton"), ("grass", "Grass Block")] {
                    let selected = self.new_instance.icon == icon_key;
                    let (rect, resp) = ui.allocate_exact_size(
                        egui::vec2(44.0, 44.0),
                        egui::Sense::click(),
                    );
                    if resp.clicked() {
                        self.new_instance.icon = icon_key.to_string();
                    }
                    let bg = if selected || resp.hovered() {
                        Color32::from_rgb(30, 41, 59) // #1E293B
                    } else {
                        theme::BG_CARD // #161920
                    };
                    let stroke = if selected {
                        egui::Stroke::new(1.5_f32, theme::ACCENT_CYAN)
                    } else {
                        egui::Stroke::new(1.0_f32, theme::BORDER_SUBTLE)
                    };
                    ui.painter().rect(
                        rect,
                        egui::CornerRadius::same(theme::RADIUS_CONTROL),
                        bg,
                        stroke,
                        egui::StrokeKind::Inside,
                    );
                    let img_rect = rect.shrink(7.0);
                    if icon_key == "grass" {
                        ui.put(
                            img_rect,
                            egui::Image::new(&self.grass_icon_texture)
                                .fit_to_exact_size(egui::vec2(30.0, 30.0))
                                .corner_radius(egui::CornerRadius::same(5)),
                        );
                    } else if let Some(ref tex) = self.logo_texture {
                        ui.put(
                            img_rect,
                            egui::Image::new(tex)
                                .fit_to_exact_size(egui::vec2(30.0, 30.0))
                                .corner_radius(egui::CornerRadius::same(5)),
                        );
                    }
                    let _ = resp.on_hover_text(tooltip);
                }
            });

            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Minecraft Version")
                        .size(12.0)
                        .color(theme::TEXT_MUTED),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    theme::toggle_switch(
                        ui,
                        &mut self.new_instance.show_snapshots,
                        theme::ACCENT_VIOLET,
                    );
                    ui.label(
                        RichText::new("Snapshots")
                            .size(11.5)
                            .color(theme::TEXT_MUTED),
                    );
                    ui.add_space(6.0);
                    theme::toggle_switch(
                        ui,
                        &mut self.new_instance.show_releases,
                        theme::ACCENT_CYAN,
                    );
                    ui.label(
                        RichText::new("Releases")
                            .size(11.5)
                            .color(theme::TEXT_MUTED),
                    );
                });
            });

            // Quick version presets
            ui.horizontal(|ui| {
                for preset in ["1.21.4", "1.20.4", "1.19.4", "1.12.2", "1.8.9"] {
                    let active = self.new_instance.mc_version == preset;
                    if theme::pill_select_button(ui, active, preset).clicked() {
                        self.new_instance.mc_version = preset.to_string();
                    }
                }
            });

            theme::styled_text_edit(
                ui,
                &mut self.new_instance.version_search,
                "Search versions (e.g. 1.8.9, 1.21)...",
                ui.available_width(),
            );

            // Full-width high-contrast scrollable version picker
            let list_width = ui.available_width();
            egui::Frame::new()
                .fill(theme::BG_INPUT)
                .stroke(egui::Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
                .corner_radius(egui::CornerRadius::same(theme::RADIUS_CONTROL))
                .inner_margin(egui::Margin::same(6))
                .show(ui, |ui| {
                    ui.set_width((list_width - 12.0).max(200.0));
                    egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .max_height(150.0)
                        .show(ui, |ui| {
                            if self.manifest_loading {
                                ui.horizontal(|ui| {
                                    ui.spinner();
                                    ui.label(
                                        RichText::new("Loading Mojang version manifest...")
                                            .color(theme::TEXT_MUTED),
                                    );
                                });
                            } else {
                                let q = self
                                    .new_instance
                                    .version_search
                                    .trim()
                                    .to_ascii_lowercase();
                                let row_w = ui.available_width();
                                let mut shown = 0usize;
                                for v in &self.manifest_versions {
                                    let is_rel = v.version_type == "release";
                                    let is_snap = v.version_type == "snapshot";
                                    if (is_rel && !self.new_instance.show_releases)
                                        || (is_snap && !self.new_instance.show_snapshots)
                                        || (!is_rel && !is_snap)
                                    {
                                        continue;
                                    }
                                    if !q.is_empty() && !v.id.to_ascii_lowercase().contains(&q) {
                                        continue;
                                    }
                                    let selected = self.new_instance.mc_version == v.id;
                                    let (rect, resp) = ui.allocate_exact_size(
                                        egui::vec2(row_w, 26.0),
                                        egui::Sense::click(),
                                    );
                                    if resp.clicked() {
                                        self.new_instance.mc_version = v.id.clone();
                                    }
                                    let bg = if selected {
                                        Color32::from_rgb(20, 46, 66)
                                    } else if resp.hovered() {
                                        Color32::from_rgb(30, 41, 59) // #1E293B
                                    } else {
                                        Color32::TRANSPARENT
                                    };
                                    let border = if selected {
                                        egui::Stroke::new(1.0_f32, theme::ACCENT_CYAN)
                                    } else {
                                        egui::Stroke::NONE
                                    };
                                    ui.painter().rect(
                                        rect,
                                        egui::CornerRadius::same(6),
                                        bg,
                                        border,
                                        egui::StrokeKind::Inside,
                                    );
                                    ui.painter().text(
                                        egui::pos2(rect.left() + 10.0, rect.center().y),
                                        egui::Align2::LEFT_CENTER,
                                        &v.id,
                                        egui::FontId::monospace(12.5),
                                        if selected {
                                            theme::ACCENT_CYAN
                                        } else {
                                            theme::TEXT_PRIMARY
                                        },
                                    );
                                    ui.painter().text(
                                        egui::pos2(rect.right() - 10.0, rect.center().y),
                                        egui::Align2::RIGHT_CENTER,
                                        &v.version_type,
                                        egui::FontId::proportional(11.0),
                                        theme::TEXT_MUTED,
                                    );
                                    shown += 1;
                                    if shown >= 80 {
                                        break;
                                    }
                                }
                                if shown == 0 {
                                    ui.label(
                                        RichText::new(
                                            "No matching versions loaded (presets above always work).",
                                        )
                                        .size(11.5)
                                        .color(theme::TEXT_MUTED),
                                    );
                                }
                            }
                        });
                });

            // Auto loader routing
            let recommended =
                ModLoader::recommended_for_mc_version(&self.new_instance.mc_version);
            let effective_loader = self.new_instance.loader_override.unwrap_or(recommended);
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Loader:").size(12.0).color(theme::TEXT_MUTED));
                if theme::pill_select_button(
                    ui,
                    self.new_instance.loader_override.is_none(),
                    &format!("Auto ({})", recommended.display_name()),
                )
                .clicked()
                {
                    self.new_instance.loader_override = None;
                }
                if theme::pill_select_button(
                    ui,
                    self.new_instance.loader_override == Some(ModLoader::Vanilla),
                    "Vanilla",
                )
                .clicked()
                {
                    self.new_instance.loader_override = Some(ModLoader::Vanilla);
                }
            });

            if effective_loader != ModLoader::Vanilla {
                ui.horizontal(|ui| {
                    theme::toggle_switch(
                        ui,
                        &mut self.new_instance.auto_opt_stack,
                        theme::ACCENT_CYAN,
                    );
                    ui.label(
                        RichText::new("Auto-install curated optimization stack on launch")
                            .size(12.0)
                            .color(theme::TEXT_PRIMARY),
                    );
                });
            }

            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let create_btn = egui::Button::new(
                    RichText::new("Create Instance")
                        .strong()
                        .color(Color32::from_rgb(10, 14, 20)),
                )
                .fill(theme::ACCENT_CYAN)
                .corner_radius(egui::CornerRadius::same(theme::RADIUS_CONTROL))
                .min_size(egui::vec2(142.0, 34.0));
                if ui.add(create_btn).clicked() {
                    create_now = true;
                }
                if theme::secondary_button(ui, "Cancel").clicked() {
                    cancel_clicked = true;
                }
            });
        });

        self.new_instance.open =
            !cancel_clicked && !close_clicked && !esc_pressed && !backdrop_clicked;
        if create_now {
            let recommended = ModLoader::recommended_for_mc_version(&self.new_instance.mc_version);
            let loader = self.new_instance.loader_override.unwrap_or(recommended);
            let name = if self.new_instance.name.trim().is_empty() {
                format!("Lepton {} {}", loader.display_name(), self.new_instance.mc_version)
            } else {
                self.new_instance.name.trim().to_string()
            };
            match create_instance(
                &self.paths,
                &name,
                &self.new_instance.mc_version,
                loader,
                Some(self.new_instance.icon.clone()),
                self.new_instance.auto_opt_stack,
            ) {
                Ok(inst) => {
                    let new_id = inst.id.clone();
                    self.instances.insert(0, inst);
                    self.select_instance(new_id);
                    self.new_instance.open = false;
                    self.status_line = format!("Created instance '{name}' ({})", loader.display_name());
                }
                Err(e) => {
                    self.status_line = format!("Failed to create instance: {e}");
                }
            }
        }
    }

    fn render_mods_page(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let Some(active) = self.active_instance().cloned() else {
            ui.label("Create an instance first.");
            return;
        };

        // Top header with instance selector
        ui.horizontal(|ui| {
            ui.heading(
                RichText::new("Mods")
                    .size(22.0)
                    .strong()
                    .color(theme::TEXT_BRIGHT),
            );
            ui.add_space(12.0);
            let mut switch_to = None;
            egui::ComboBox::from_id_salt("mods_instance_picker")
                .selected_text(format!("{} ({})", active.name, active.minecraft_version))
                .show_ui(ui, |ui| {
                    for inst in &self.instances {
                        if ui
                            .selectable_label(
                                inst.id == active.id,
                                format!("{} ({} · {})", inst.name, inst.minecraft_version, inst.loader.display_name()),
                            )
                            .clicked()
                        {
                            switch_to = Some(inst.id.clone());
                        }
                    }
                });
            if let Some(id) = switch_to {
                self.select_instance(id);
            }

            let (bg, border, fg) = theme::loader_badge_colors(active.loader);
            theme::pill_frame(bg, border).show(ui, |ui| {
                ui.label(RichText::new(active.loader.display_name()).size(11.5).color(fg));
            });
        });

        // Optional per-instance RAM override slider (Manage Instance)
        let (_, rec_max) = recommended_heap_mb(self.system_mem.total_mb);
        let global_effective = self.config.global_ram_mb.unwrap_or(rec_max);
        let has_shaders = !self.installed_shaders.is_empty();
        let mut override_enabled = active.max_heap_mb_override.is_some();
        let mut slider_val = active.max_heap_mb_override.unwrap_or(global_effective);
        let mut save_inst_ram: Option<Option<u64>> = None;

        theme::card_frame()
            .inner_margin(egui::Margin::symmetric(14, 10))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Instance Memory Override")
                            .size(12.5)
                            .strong()
                            .color(theme::TEXT_BRIGHT),
                    );
                    if theme::toggle_switch(ui, &mut override_enabled, theme::ACCENT_CYAN).changed()
                    {
                        save_inst_ram = Some(if override_enabled {
                            Some(slider_val.clamp(RAM_SLIDER_MIN_MB, RAM_SLIDER_MAX_MB))
                        } else {
                            None
                        });
                    }

                    if override_enabled {
                        ui.add_space(6.0);
                        let resp = theme::ram_slider(
                            ui,
                            &mut slider_val,
                            RAM_SLIDER_MIN_MB,
                            RAM_SLIDER_MAX_MB,
                            RAM_SLIDER_STEP_MB,
                            240.0,
                        );
                        if resp.changed() {
                            save_inst_ram = Some(Some(slider_val));
                        }
                        let fmt = if slider_val >= 1024 {
                            format!("{slider_val} MB ({:.1} GB)", slider_val as f64 / 1024.0)
                        } else {
                            format!("{slider_val} MB")
                        };
                        ui.label(
                            RichText::new(fmt)
                                .size(11.5)
                                .color(theme::ACCENT_CYAN),
                        );
                    } else {
                        ui.label(
                            RichText::new(format!("Using global default ({global_effective} MB)"))
                                .size(11.5)
                                .color(theme::TEXT_MUTED),
                        );
                    }
                });

                let effective = if override_enabled {
                    slider_val
                } else {
                    global_effective
                };
                for warn in ram_advisory_warnings(effective, self.system_mem.total_mb, has_shaders) {
                    ui.label(
                        RichText::new(format!("⚠ {warn}"))
                            .size(11.0)
                            .color(theme::WARN_AMBER),
                    );
                }
            });

        if let Some(new_val) = save_inst_ram {
            if let Some(slot) = self.instances.iter_mut().find(|i| i.id == active.id) {
                slot.max_heap_mb_override = new_val;
                let _ = save_instance(&self.paths, slot);
            }
        }

        // High-contrast segmented tab bar
        egui::Frame::new()
            .fill(theme::BG_INPUT)
            .stroke(egui::Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
            .corner_radius(egui::CornerRadius::same(10))
            .inner_margin(egui::Margin::same(4))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    let tabs = [
                        (
                            ModsSubTab::Installed,
                            format!("Installed Mods ({})", self.installed_mods.len()),
                        ),
                        (ModsSubTab::Browse, "Browse Modrinth".to_string()),
                    ];
                    for (tab, label) in tabs {
                        let is_active = self.mods_tab == tab;
                        let fill = if is_active {
                            theme::BG_HOVER
                        } else {
                            Color32::TRANSPARENT
                        };
                        let border = if is_active {
                            egui::Stroke::new(1.0_f32, theme::ACCENT_CYAN)
                        } else {
                            egui::Stroke::NONE
                        };
                        let text_col = if is_active {
                            theme::TEXT_BRIGHT
                        } else {
                            theme::TEXT_MUTED
                        };
                        let btn = egui::Button::new(
                            RichText::new(label)
                                .size(13.0)
                                .strong()
                                .color(text_col),
                        )
                        .fill(fill)
                        .stroke(border)
                        .corner_radius(egui::CornerRadius::same(theme::RADIUS_CONTROL))
                        .min_size(egui::vec2(148.0, 32.0));
                        if ui.add(btn).clicked() {
                            self.mods_tab = tab;
                            match tab {
                                ModsSubTab::Installed => {
                                    self.reload_installed_mods();
                                }
                                ModsSubTab::Browse => {
                                    self.focus_mod_search = true;
                                    let key = format!(
                                        "{}:{}:{}",
                                        active.id, active.minecraft_version, self.mod_search_query
                                    );
                                    if self.mod_search_loaded_for.as_deref() != Some(key.as_str()) {
                                        self.run_mod_search(ctx.clone());
                                    }
                                }
                            }
                        }
                    }
                });
            });

        if let Some((ref notice, color)) = self.mod_notice {
            ui.label(RichText::new(notice).size(12.0).color(color));
        }

        match self.mods_tab {
            ModsSubTab::Installed => self.render_installed_mods_tab(ui, ctx, &active),
            ModsSubTab::Browse => self.render_mod_browser_tab(ui, ctx, &active),
        }
    }

    fn render_shaders_page(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let Some(active) = self.active_instance().cloned() else {
            ui.label("Create an instance first.");
            return;
        };

        // Top header with instance selector
        ui.horizontal(|ui| {
            ui.heading(
                RichText::new("Shaders")
                    .size(22.0)
                    .strong()
                    .color(theme::TEXT_BRIGHT),
            );
            ui.add_space(12.0);
            let mut switch_to = None;
            egui::ComboBox::from_id_salt("shaders_instance_picker")
                .selected_text(format!("{} ({})", active.name, active.minecraft_version))
                .show_ui(ui, |ui| {
                    for inst in &self.instances {
                        if ui
                            .selectable_label(
                                inst.id == active.id,
                                format!(
                                    "{} ({} · {})",
                                    inst.name,
                                    inst.minecraft_version,
                                    inst.loader.display_name()
                                ),
                            )
                            .clicked()
                        {
                            switch_to = Some(inst.id.clone());
                        }
                    }
                });
            if let Some(id) = switch_to {
                self.select_instance(id);
            }

            let (bg, border, fg) = theme::loader_badge_colors(active.loader);
            theme::pill_frame(bg, border).show(ui, |ui| {
                ui.label(RichText::new(active.loader.display_name()).size(11.5).color(fg));
            });
        });

        // Allow Shaders toggle card (default OFF per instance)
        let mut allow_shaders = active.allow_shaders;
        let mut toggled = false;
        theme::card_frame()
            .inner_margin(egui::Margin::symmetric(16, 12))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.label(
                            RichText::new("Allow Shaders")
                                .size(13.5)
                                .strong()
                                .color(theme::TEXT_BRIGHT),
                        );
                        ui.label(
                            RichText::new("Optional — installs Iris Shaders automatically on modern Fabric when you add a shaderpack.")
                                .size(11.5)
                                .color(theme::TEXT_MUTED),
                        );
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if theme::toggle_switch(ui, &mut allow_shaders, theme::ACCENT_CYAN)
                            .changed()
                        {
                            toggled = true;
                        }
                    });
                });
            });

        if toggled {
            if let Some(slot) = self.instances.iter_mut().find(|i| i.id == active.id) {
                slot.allow_shaders = allow_shaders;
                let _ = save_instance(&self.paths, slot);
            }
            if allow_shaders {
                self.reload_installed_mods();
                let key = format!(
                    "{}:{}:{}",
                    active.id, active.minecraft_version, self.shader_search_query
                );
                if self.shader_search_loaded_for.as_deref() != Some(key.as_str()) {
                    self.run_shader_search(ctx.clone());
                }
            }
        }

        if let Some((ref notice, color)) = self.mod_notice {
            ui.label(RichText::new(notice).size(12.0).color(color));
        }

        if !allow_shaders {
            theme::card_frame().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    RichText::new("Shaders are disabled for this instance.")
                        .size(13.5)
                        .strong()
                        .color(theme::TEXT_BRIGHT),
                );
                ui.label(
                    RichText::new(
                        "Keeping shaders off keeps lightweight instances lean and fast. Toggle \"Allow Shaders\" ON above to browse and install Modrinth shaderpacks.",
                    )
                    .size(12.0)
                    .color(theme::TEXT_MUTED),
                );
            });
            return;
        }

        let key = format!(
            "{}:{}:{}",
            active.id, active.minecraft_version, self.shader_search_query
        );
        if self.shader_search_loaded_for.is_none() && !self.shader_search_loading {
            self.run_shader_search(ctx.clone());
        } else if self.shader_search_dirty {
            if let Some(last) = self.shader_search_last_input {
                if last.elapsed() >= Duration::from_millis(SEARCH_DEBOUNCE_MS) {
                    self.shader_search_dirty = false;
                    self.run_shader_search(ctx.clone());
                }
            }
        }
        let _ = key;

        self.render_shaders_tab(ui, ctx, &active);
    }

    fn render_shaders_tab(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        active: &InstanceConfig,
    ) {
        let game_dir = PathBuf::from(&active.game_dir);

        // Installed Shaders section
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Installed Shaders")
                    .size(14.0)
                    .strong()
                    .color(theme::TEXT_BRIGHT),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if theme::secondary_button(ui, "Refresh").clicked() {
                    self.reload_installed_mods();
                }
                if theme::secondary_button(ui, "+ Import File").clicked() {
                    self.open_local_import_dialog(ctx.clone(), ContentKind::Shader);
                }
            });
        });

        if self.installed_shaders.is_empty() {
            theme::card_frame().show(ui, |ui| {
                ui.label(
                    RichText::new("No shaderpacks installed yet. Browse Modrinth shaders below — Iris Shaders installs automatically on modern Fabric.")
                        .size(12.0)
                        .color(theme::TEXT_MUTED),
                );
            });
        } else {
            let mut toggle_name: Option<String> = None;
            let mut uninstall_target: Option<(String, String)> = None;
            for entry in &self.installed_shaders {
                let display = entry
                    .file_name
                    .strip_suffix(".zip.disabled")
                    .or_else(|| entry.file_name.strip_suffix(".zip"))
                    .unwrap_or(&entry.file_name)
                    .to_string();
                theme::mod_row_frame().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let mut enabled = entry.enabled;
                        if theme::toggle_switch(ui, &mut enabled, theme::ACCENT_CYAN)
                            .on_hover_text(if entry.enabled {
                                "Disable shaderpack"
                            } else {
                                "Enable shaderpack"
                            })
                            .changed()
                        {
                            toggle_name = Some(entry.file_name.clone());
                        }
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(&display)
                                .size(13.0)
                                .strong()
                                .color(if entry.enabled {
                                    theme::TEXT_BRIGHT
                                } else {
                                    theme::TEXT_DIM
                                }),
                        )
                        .on_hover_text(&entry.file_name);

                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if theme::uninstall_button(ui, "Uninstall", 82.0)
                                .on_hover_text(&entry.file_name)
                                .clicked()
                            {
                                uninstall_target =
                                    Some((display.clone(), entry.file_name.clone()));
                            }
                            ui.add_space(4.0);
                            let (txt, bg, border, col) = if entry.enabled {
                                (
                                    "Enabled",
                                    Color32::from_rgb(16, 42, 34),
                                    Color32::from_rgb(38, 120, 92),
                                    theme::OK_GREEN,
                                )
                            } else {
                                (
                                    "Disabled",
                                    Color32::from_rgb(44, 35, 18),
                                    Color32::from_rgb(122, 92, 36),
                                    theme::WARN_AMBER,
                                )
                            };
                            theme::pill_frame(bg, border).show(ui, |ui| {
                                ui.label(RichText::new(txt).size(10.5).color(col));
                            });
                            ui.add_space(6.0);
                            ui.label(
                                RichText::new(format_file_size(entry.size_bytes))
                                    .size(11.5)
                                    .color(theme::TEXT_DIM),
                            );
                        });
                    });
                });
            }
            if let Some(name) = toggle_name {
                match toggle_shader_enabled(&game_dir, &name) {
                    Ok(updated) => {
                        self.mod_notice = Some((
                            format!(
                                "{} {}",
                                if updated.enabled { "Enabled" } else { "Disabled" },
                                updated.file_name
                            ),
                            theme::ACCENT_CYAN,
                        ));
                        self.reload_installed_mods();
                    }
                    Err(e) => self.mod_notice = Some((e.to_string(), theme::ERR_RED)),
                }
            }
            if let Some((display_name, filename)) = uninstall_target {
                self.confirm_uninstall = Some(ConfirmUninstall {
                    kind: ContentKind::Shader,
                    display_name,
                    filename,
                    game_dir: game_dir.clone(),
                    project_id: None,
                });
            }
        }

        ui.add_space(10.0);

        // Browse Modrinth Shaders section
        ui.label(
            RichText::new("Browse Modrinth Shaders")
                .size(14.0)
                .strong()
                .color(theme::TEXT_BRIGHT),
        );

        ui.horizontal(|ui| {
            let resp = theme::styled_text_edit(
                ui,
                &mut self.shader_search_query,
                &format!(
                    "Search Modrinth shaders for MC {}...",
                    active.minecraft_version
                ),
                (ui.available_width() - 102.0).max(180.0),
            );
            if resp.changed() {
                self.shader_search_dirty = true;
                self.shader_search_last_input = Some(Instant::now());
                ctx.request_repaint_after(Duration::from_millis(SEARCH_DEBOUNCE_MS + 20));
            }
            let submit = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if theme::secondary_button(ui, "Search").clicked() || submit {
                self.shader_search_dirty = false;
                self.run_shader_search(ctx.clone());
            }
        });

        if self.shader_search_loading {
            theme::card_frame().show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(
                        RichText::new(format!(
                            "Querying Modrinth shaders for MC {}...",
                            active.minecraft_version
                        ))
                        .color(theme::TEXT_MUTED),
                    );
                });
            });
            return;
        }

        let mut retry_search = false;
        if let Some(ref err) = self.shader_search_error {
            theme::danger_frame().show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("✖ Could not load shaders: {err}"))
                            .size(12.0)
                            .color(theme::ERR_RED),
                    );
                    if theme::secondary_button(ui, "Retry").clicked() {
                        retry_search = true;
                    }
                });
            });
            if retry_search {
                self.run_shader_search(ctx.clone());
            }
            return;
        }

        if self.shader_search_results.is_empty() {
            theme::card_frame().show(ui, |ui| {
                ui.label(
                    RichText::new(format!(
                        "No matching shaderpacks found on Modrinth for MC {}.",
                        active.minecraft_version
                    ))
                    .color(theme::TEXT_MUTED),
                );
            });
            return;
        }

        let hits = self.shader_search_results.clone();

        for hit in &hits {
            let title_token = hit.title.split_whitespace().next().unwrap_or("");
            let matching_file = self
                .installed_shaders
                .iter()
                .find(|s| {
                    filename_matches_slug(&s.file_name, &hit.slug)
                        || (!title_token.is_empty()
                            && filename_matches_slug(&s.file_name, title_token))
                })
                .map(|s| s.file_name.clone());
            let is_installing = self.installing_shader_slugs.contains(&hit.slug);

            if let Some(ref icon_url) = hit.icon_url {
                if !icon_url.trim().is_empty() {
                    self.request_mod_icon(ctx.clone(), icon_url);
                }
            }
            let icon_tex = hit
                .icon_url
                .as_deref()
                .and_then(|u| self.mod_icons.get(u))
                .and_then(|opt| opt.clone());

            theme::card_frame()
                .inner_margin(egui::Margin::same(14))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        if let Some(ref tex) = icon_tex {
                            ui.add(
                                egui::Image::new(tex)
                                    .fit_to_exact_size(egui::vec2(48.0, 48.0))
                                    .corner_radius(egui::CornerRadius::same(theme::RADIUS_CONTROL)),
                            );
                        } else {
                            let (rect, _) = ui.allocate_exact_size(
                                egui::vec2(48.0, 48.0),
                                egui::Sense::hover(),
                            );
                            ui.painter().rect(
                                rect,
                                egui::CornerRadius::same(theme::RADIUS_CONTROL),
                                theme::BG_HOVER,
                                egui::Stroke::new(1.0_f32, theme::BORDER_SUBTLE),
                                egui::StrokeKind::Inside,
                            );
                            ui.painter().text(
                                rect.center(),
                                egui::Align2::CENTER_CENTER,
                                "✦",
                                egui::FontId::proportional(20.0),
                                theme::TEXT_DIM,
                            );
                        }

                        ui.add_space(4.0);

                        ui.vertical(|ui| {
                            ui.set_max_width((ui.available_width() - 124.0).max(160.0));
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(&hit.title)
                                        .size(14.5)
                                        .strong()
                                        .color(theme::TEXT_BRIGHT),
                                );
                                ui.label(
                                    RichText::new(format!("by {}", hit.author))
                                        .size(11.5)
                                        .color(theme::TEXT_MUTED),
                                );
                            });
                            ui.label(
                                RichText::new(&hit.description)
                                    .size(12.0)
                                    .color(theme::TEXT_INPUT),
                            );
                            ui.label(
                                RichText::new(format!("{} downloads", format_downloads(hit.downloads)))
                                    .size(11.0)
                                    .color(theme::TEXT_MUTED),
                            );
                        });

                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if is_installing {
                                ui.spinner();
                            } else if let Some(ref installed_file) = matching_file {
                                if theme::uninstall_button(ui, "Uninstall", 96.0).clicked() {
                                    self.confirm_uninstall = Some(ConfirmUninstall {
                                        kind: ContentKind::Shader,
                                        display_name: hit.title.clone(),
                                        filename: installed_file.clone(),
                                        game_dir: PathBuf::from(&active.game_dir),
                                        project_id: Some(hit.project_id.clone()),
                                    });
                                }
                            } else {
                                let btn = egui::Button::new(
                                    RichText::new("Install")
                                        .strong()
                                        .color(Color32::from_rgb(10, 14, 20)),
                                )
                                .fill(theme::ACCENT_CYAN)
                                .min_size(egui::vec2(96.0, 32.0));
                                if ui.add(btn).clicked() {
                                    self.install_shader_from_browser(ctx.clone(), hit);
                                }
                            }
                        });
                    });
                });
        }
    }

    fn render_installed_mods_tab(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        active: &InstanceConfig,
    ) {
        let busy = self.busy_label.is_some();
        ui.horizontal(|ui| {
            let add_btn = egui::Button::new(
                RichText::new("+ Add Mods")
                    .strong()
                    .color(Color32::from_rgb(10, 14, 20)),
            )
            .fill(theme::ACCENT_CYAN)
            .corner_radius(egui::CornerRadius::same(theme::RADIUS_CONTROL))
            .min_size(egui::vec2(112.0, 32.0));
            if ui
                .add_enabled(active.loader != ModLoader::Vanilla, add_btn)
                .clicked()
            {
                self.mods_tab = ModsSubTab::Browse;
                self.focus_mod_search = true;
                let key = format!(
                    "{}:{}:{}",
                    active.id, active.minecraft_version, self.mod_search_query
                );
                if self.mod_search_loaded_for.as_deref() != Some(key.as_str()) {
                    self.run_mod_search(ctx.clone());
                }
            }

            let opt_btn = egui::Button::new(
                RichText::new("Install Optimization Stack")
                    .size(12.5)
                    .color(theme::TEXT_BRIGHT),
            )
            .fill(Color32::from_rgb(30, 36, 52))
            .stroke(egui::Stroke::new(1.0_f32, theme::ACCENT_VIOLET))
            .corner_radius(egui::CornerRadius::same(theme::RADIUS_CONTROL))
            .min_size(egui::vec2(0.0, 32.0));
            if ui
                .add_enabled(!busy && active.loader != ModLoader::Vanilla, opt_btn)
                .clicked()
            {
                self.install_optimization_stack(ctx.clone());
            }

            if theme::secondary_button(ui, "+ Import File").clicked() {
                self.open_local_import_dialog(ctx.clone(), ContentKind::Mod);
            }

            if theme::secondary_button(ui, "Refresh").clicked() {
                self.reload_installed_mods();
            }
        });

        ui.add_space(4.0);

        if self.installed_mods.is_empty() {
            theme::card_frame().show(ui, |ui| {
                ui.label(
                    RichText::new("No mod JARs installed in this instance yet. Click '+ Add Mods' to browse Modrinth or 'Install Optimization Stack'.")
                        .color(theme::TEXT_MUTED),
                );
            });
            return;
        }

        self.render_installed_mod_rows(ui, ctx, active);
    }

    fn render_installed_mod_rows(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        active: &InstanceConfig,
    ) {
        let mut toggle_name: Option<String> = None;
        let mut uninstall_target: Option<(String, String)> = None;
        let game_dir = PathBuf::from(&active.game_dir);

        for entry in &self.installed_mods {
            let cache_key = installed_mod_cache_key(entry);
            if !self.installed_mod_meta.contains_key(&cache_key) {
                let meta = load_installed_mod_meta(ctx, &entry.path, &cache_key);
                self.installed_mod_meta.insert(cache_key.clone(), meta);
            }
            let cached = self.installed_mod_meta.get(&cache_key);
            let (fallback_name, fallback_ver) = parse_mod_display_info(&entry.file_name);
            let display_name = cached
                .and_then(|m| m.name.clone())
                .unwrap_or(fallback_name);
            let version = cached
                .and_then(|m| m.version.clone())
                .or(fallback_ver);
            let authors_line = cached
                .filter(|m| !m.authors.is_empty())
                .map(|m| format!("by {}", m.authors.join(", ")));
            let icon_tex = cached.and_then(|m| m.icon.clone());

            const ROW_HEIGHT: f32 = 44.0;
            theme::mod_row_frame().show(ui, |ui| {
                let row_w = ui.available_width();
                ui.set_width(row_w);
                ui.set_height(ROW_HEIGHT);
                ui.allocate_ui_with_layout(
                    egui::vec2(row_w, ROW_HEIGHT),
                    egui::Layout::right_to_left(egui::Align::Center),
                    |ui| {
                    ui.set_height(ROW_HEIGHT);
                    // Render right-side controls first so Uninstall is never clipped at narrow widths.
                    if theme::uninstall_button(ui, "Uninstall", 78.0)
                        .on_hover_text(&entry.file_name)
                        .clicked()
                    {
                        uninstall_target = Some((display_name.clone(), entry.file_name.clone()));
                    }

                    ui.add_space(6.0);

                    let (status_txt, status_bg, status_border, status_col) = if entry.enabled {
                        (
                            "Enabled",
                            Color32::from_rgb(16, 42, 34),
                            Color32::from_rgb(38, 120, 92),
                            theme::OK_GREEN,
                        )
                    } else {
                        (
                            "Disabled",
                            Color32::from_rgb(44, 35, 18),
                            Color32::from_rgb(122, 92, 36),
                            theme::WARN_AMBER,
                        )
                    };
                    let (badge_rect, _) =
                        ui.allocate_exact_size(egui::vec2(64.0, 24.0), egui::Sense::hover());
                    ui.painter().rect(
                        badge_rect,
                        egui::CornerRadius::same(theme::RADIUS_CONTROL),
                        status_bg,
                        egui::Stroke::new(1.0_f32, status_border),
                        egui::StrokeKind::Inside,
                    );
                    ui.painter().text(
                        badge_rect.center(),
                        egui::Align2::CENTER_CENTER,
                        status_txt,
                        egui::FontId::proportional(10.5),
                        status_col,
                    );

                    ui.add_space(6.0);

                    ui.label(
                        RichText::new(format_file_size(entry.size_bytes))
                            .size(11.5)
                            .color(theme::TEXT_DIM),
                    );

                    ui.add_space(8.0);

                    // Remaining space holds toggle, 32×32 icon, name/version, and authors.
                    let left_w = ui.available_width().max(80.0);
                    ui.allocate_ui_with_layout(
                        egui::vec2(left_w, ROW_HEIGHT),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            let mut enabled = entry.enabled;
                            if theme::toggle_switch(ui, &mut enabled, theme::ACCENT_CYAN)
                                .on_hover_text(if entry.enabled {
                                    "Disable mod"
                                } else {
                                    "Enable mod"
                                })
                                .changed()
                            {
                                toggle_name = Some(entry.file_name.clone());
                            }

                            ui.add_space(6.0);

                            if let Some(ref tex) = icon_tex {
                                ui.add(
                                    egui::Image::new(tex)
                                        .fit_to_exact_size(egui::vec2(32.0, 32.0))
                                        .corner_radius(egui::CornerRadius::same(6)),
                                );
                            } else {
                                let (m_rect, _) = ui.allocate_exact_size(
                                    egui::vec2(32.0, 32.0),
                                    egui::Sense::hover(),
                                );
                                ui.painter().rect(
                                    m_rect,
                                    egui::CornerRadius::same(6),
                                    theme::BG_HOVER,
                                    egui::Stroke::new(1.0_f32, theme::BORDER_SUBTLE),
                                    egui::StrokeKind::Inside,
                                );
                                ui.painter().text(
                                    m_rect.center(),
                                    egui::Align2::CENTER_CENTER,
                                    mod_monogram(&display_name),
                                    egui::FontId::proportional(11.5),
                                    theme::TEXT_MUTED,
                                );
                            }

                            ui.add_space(6.0);

                            let text_max_w = ui.available_width().max(60.0);
                            let text_h = if authors_line.is_some() { 36.0 } else { 20.0 };
                            ui.allocate_ui_with_layout(
                                egui::vec2(text_max_w, text_h),
                                egui::Layout::top_down(egui::Align::LEFT),
                                |ui| {
                                    ui.set_max_width(text_max_w);
                                    ui.set_max_height(text_h);
                                    ui.spacing_mut().item_spacing.y = 2.0;
                                    ui.horizontal(|ui| {
                                        let name_color = if entry.enabled {
                                            theme::TEXT_BRIGHT
                                        } else {
                                            theme::TEXT_DIM
                                        };
                                        let ver_reserve = if version.is_some() { 112.0 } else { 8.0 };
                                        let max_chars =
                                            ((text_max_w - ver_reserve).max(48.0) / 7.2) as usize;
                                        let short_name =
                                            truncate_label(&display_name, max_chars.max(10));
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(short_name)
                                                    .size(13.0)
                                                    .strong()
                                                    .color(name_color),
                                            )
                                            .truncate(),
                                        )
                                        .on_hover_text(format!(
                                            "{display_name}\n{}",
                                            entry.file_name
                                        ));

                                        if let Some(ref ver) = version {
                                            let short_ver = truncate_label(ver, 16);
                                            theme::pill_frame(
                                                Color32::from_rgb(20, 24, 32),
                                                theme::BORDER_SUBTLE,
                                            )
                                            .show(ui, |ui| {
                                                ui.add(
                                                    egui::Label::new(
                                                        RichText::new(short_ver)
                                                            .size(10.5)
                                                            .monospace()
                                                            .color(theme::TEXT_MUTED),
                                                    )
                                                    .truncate(),
                                                )
                                                .on_hover_text(ver);
                                            });
                                        }
                                    });

                                    if let Some(ref by) = authors_line {
                                        let max_author_chars =
                                            (text_max_w.max(60.0) / 6.2) as usize;
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(truncate_label(
                                                    by,
                                                    max_author_chars.max(14),
                                                ))
                                                .size(11.0)
                                                .color(theme::TEXT_DIM),
                                            )
                                            .truncate(),
                                        )
                                        .on_hover_text(by);
                                    }
                                },
                            );
                        },
                    );
                },
                );
            });
        }

        if let Some(name) = toggle_name {
            match toggle_mod_enabled(&game_dir, &name) {
                Ok(updated) => {
                    self.mod_notice = Some((
                        format!(
                            "{} {}",
                            if updated.enabled { "Enabled" } else { "Disabled" },
                            updated.file_name
                        ),
                        theme::ACCENT_CYAN,
                    ));
                    self.reload_installed_mods();
                }
                Err(e) => {
                    self.mod_notice = Some((e.to_string(), theme::ERR_RED));
                }
            }
        }
        if let Some((display_name, filename)) = uninstall_target {
            self.confirm_uninstall = Some(ConfirmUninstall {
                kind: ContentKind::Mod,
                display_name,
                filename,
                game_dir: game_dir.clone(),
                project_id: None,
            });
        }
    }

    fn render_mod_browser_tab(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        active: &InstanceConfig,
    ) {
        if active.loader == ModLoader::Vanilla {
            theme::card_frame().show(ui, |ui| {
                ui.label(
                    RichText::new("Switch to a Fabric or Legacy Fabric instance to install mods from Modrinth.")
                        .color(theme::WARN_AMBER),
                );
            });
            return;
        }

        ui.horizontal(|ui| {
            let resp = theme::styled_text_edit(
                ui,
                &mut self.mod_search_query,
                &format!(
                    "Search Modrinth {} mods for MC {}...",
                    active.loader.display_name(),
                    active.minecraft_version
                ),
                (ui.available_width() - 102.0).max(180.0),
            );
            if self.focus_mod_search {
                resp.request_focus();
                theme::move_caret_to_end(ctx, resp.id, &self.mod_search_query);
                self.focus_mod_search = false;
            }
            if resp.changed() {
                self.mod_search_dirty = true;
                self.mod_search_last_input = Some(Instant::now());
                ctx.request_repaint_after(Duration::from_millis(SEARCH_DEBOUNCE_MS + 20));
            }
            let submit = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if theme::secondary_button(ui, "Search").clicked() || submit {
                self.mod_search_dirty = false;
                self.run_mod_search(ctx.clone());
            }
        });

        // Auto-fetch popular mods on first open & fire debounced search after typing pauses.
        if self.mod_search_loaded_for.is_none() && !self.mod_search_loading {
            self.run_mod_search(ctx.clone());
        } else if self.mod_search_dirty {
            if let Some(last) = self.mod_search_last_input {
                if last.elapsed() >= Duration::from_millis(SEARCH_DEBOUNCE_MS) {
                    self.mod_search_dirty = false;
                    self.run_mod_search(ctx.clone());
                }
            }
        }

        if self.mod_search_loading {
            theme::card_frame().show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(
                        RichText::new(format!(
                            "Querying Modrinth for MC {} ({})...",
                            active.minecraft_version,
                            active.loader.display_name()
                        ))
                        .color(theme::TEXT_MUTED),
                    );
                });
            });
            return;
        }
        let mut retry_search = false;
        if let Some(ref err) = self.mod_search_error {
            theme::danger_frame().show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("✖ Could not load Modrinth search results: {err}"))
                            .size(12.0)
                            .color(theme::ERR_RED),
                    );
                    if theme::secondary_button(ui, "Retry").clicked() {
                        retry_search = true;
                    }
                });
            });
            if retry_search {
                self.run_mod_search(ctx.clone());
            }
            return;
        }
        if self.mod_search_results.is_empty() {
            theme::card_frame().show(ui, |ui| {
                ui.label(
                    RichText::new(format!(
                        "No matching Fabric mods found on Modrinth for MC {}.",
                        active.minecraft_version
                    ))
                    .color(theme::TEXT_MUTED),
                );
            });
            return;
        }

        let hits = self.mod_search_results.clone();
        for hit in &hits {
            let matching_file = match_installed_file(
                &self.installed_mods,
                &active.mods,
                &hit.project_id,
                &hit.slug,
                &hit.title,
            )
            .map(|s| s.to_string());
            let is_installing = self.installing_slugs.contains(&hit.slug);

            // Kick off lazy background icon fetch for visible search hits with an icon_url.
            if let Some(ref icon_url) = hit.icon_url {
                if !icon_url.trim().is_empty() {
                    self.request_mod_icon(ctx.clone(), icon_url);
                }
            }
            let icon_tex = hit
                .icon_url
                .as_deref()
                .and_then(|u| self.mod_icons.get(u))
                .and_then(|opt| opt.clone());

            theme::card_frame()
                .inner_margin(egui::Margin::same(14))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        // Left rounded 48x48 Modrinth icon (or sleek dark placeholder while loading/missing).
                        if let Some(ref tex) = icon_tex {
                            ui.add(
                                egui::Image::new(tex)
                                    .fit_to_exact_size(egui::vec2(48.0, 48.0))
                                    .corner_radius(egui::CornerRadius::same(theme::RADIUS_CONTROL)),
                            );
                        } else {
                            let (rect, _) = ui.allocate_exact_size(
                                egui::vec2(48.0, 48.0),
                                egui::Sense::hover(),
                            );
                            ui.painter().rect(
                                rect,
                                egui::CornerRadius::same(theme::RADIUS_CONTROL),
                                theme::BG_HOVER,
                                egui::Stroke::new(1.0_f32, theme::BORDER_SUBTLE),
                                egui::StrokeKind::Inside,
                            );
                            ui.painter().text(
                                rect.center(),
                                egui::Align2::CENTER_CENTER,
                                "◈",
                                egui::FontId::proportional(20.0),
                                theme::TEXT_DIM,
                            );
                        }

                        ui.add_space(4.0);

                        ui.vertical(|ui| {
                            ui.set_max_width((ui.available_width() - 124.0).max(160.0));
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(&hit.title)
                                        .size(14.5)
                                        .strong()
                                        .color(theme::TEXT_BRIGHT),
                                );
                                ui.label(
                                    RichText::new(format!("by {}", hit.author))
                                        .size(11.5)
                                        .color(theme::TEXT_MUTED),
                                );
                            });
                            ui.label(
                                RichText::new(&hit.description)
                                    .size(12.0)
                                    .color(theme::TEXT_INPUT),
                            );
                            ui.label(
                                RichText::new(format!("{} downloads", format_downloads(hit.downloads)))
                                    .size(11.0)
                                    .color(theme::TEXT_MUTED),
                            );
                        });

                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if is_installing {
                                ui.spinner();
                            } else if let Some(ref installed_file) = matching_file {
                                if theme::uninstall_button(ui, "Uninstall", 96.0).clicked() {
                                    self.confirm_uninstall = Some(ConfirmUninstall {
                                        kind: ContentKind::Mod,
                                        display_name: hit.title.clone(),
                                        filename: installed_file.clone(),
                                        game_dir: PathBuf::from(&active.game_dir),
                                        project_id: Some(hit.project_id.clone()),
                                    });
                                }
                            } else {
                                let btn = egui::Button::new(
                                    RichText::new("Install")
                                        .strong()
                                        .color(Color32::from_rgb(10, 14, 20)),
                                )
                                .fill(theme::ACCENT_CYAN)
                                .min_size(egui::vec2(96.0, 32.0));
                                if ui.add(btn).clicked() {
                                    self.install_mod_from_browser(ctx.clone(), hit);
                                }
                            }
                        });
                    });
                });
        }
    }

    fn render_accounts_page(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.heading(
            RichText::new("Accounts")
                .size(22.0)
                .strong()
                .color(theme::TEXT_BRIGHT),
        );
        ui.label(
            RichText::new("Add, switch, and manage Microsoft and offline accounts.")
                .size(12.5)
                .color(theme::TEXT_MUTED),
        );

        ui.add_space(6.0);

        // Add Accounts card (Microsoft always available; Offline gated behind Offline Mode switch)
        theme::card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new("Add Account")
                    .size(14.0)
                    .strong()
                    .color(theme::TEXT_BRIGHT),
            );
            ui.add_space(6.0);

            if self.pkce_authorize_url.is_some()
                || self.device_code_prompt.is_some()
                || self.auth_task.is_some()
            {
                if let Some(auth_url) = self.pkce_authorize_url.clone() {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(
                            RichText::new("Waiting for browser sign-in…")
                                .size(13.0)
                                .strong()
                                .color(theme::ACCENT_CYAN),
                        );
                    });
                    ui.label(
                        RichText::new(
                            "Complete sign-in in your browser. You will be redirected back automatically.",
                        )
                        .size(11.5)
                        .color(theme::TEXT_MUTED),
                    );
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if theme::primary_button(
                            ui,
                            "Re-open Browser",
                            egui::vec2(142.0, 30.0),
                            true,
                        )
                        .clicked()
                        {
                            let _ = open::that(&auth_url);
                        }
                        if theme::danger_action_button(ui, "Cancel", egui::vec2(84.0, 30.0))
                            .clicked()
                        {
                            self.cancel_microsoft_login();
                        }
                    });
                    ui.add_space(4.0);
                    if theme::secondary_button(ui, "Use Device Code instead").clicked() {
                        self.start_microsoft_login(ctx.clone());
                    }
                } else if let Some(dc) = self.device_code_prompt.clone() {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Enter code in browser:")
                                .size(13.0)
                                .color(theme::TEXT_MUTED),
                        );
                        ui.label(
                            RichText::new(&dc.user_code)
                                .size(20.0)
                                .strong()
                                .monospace()
                                .color(theme::ACCENT_CYAN),
                        );
                    });
                    ui.label(
                        RichText::new(&dc.verification_uri)
                            .size(11.5)
                            .monospace()
                            .color(theme::TEXT_DIM),
                    );
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if theme::secondary_button(ui, "Copy Code").clicked() {
                            ui.ctx().copy_text(dc.user_code.clone());
                            self.auth_status =
                                Some("Copied verification code to clipboard.".to_string());
                        }
                        if theme::primary_button(
                            ui,
                            "Open Verification Page",
                            egui::vec2(168.0, 30.0),
                            true,
                        )
                        .clicked()
                        {
                            let _ = open::that(&dc.verification_uri);
                        }
                        if theme::danger_action_button(ui, "Cancel", egui::vec2(84.0, 30.0))
                            .clicked()
                        {
                            self.cancel_microsoft_login();
                        }
                    });
                    if let Some(ref status) = self.auth_status {
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(RichText::new(status).size(12.0).color(theme::ACCENT_CYAN));
                        });
                    }
                } else {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(
                            RichText::new("Starting Microsoft device-code sign-in...")
                                .size(12.5)
                                .color(theme::TEXT_MUTED),
                        );
                        if theme::danger_action_button(ui, "Cancel", egui::vec2(84.0, 30.0))
                            .clicked()
                        {
                            self.cancel_microsoft_login();
                        }
                    });
                }
            } else {
                ui.horizontal(|ui| {
                    if theme::primary_button(
                        ui,
                        "Add Microsoft Account",
                        egui::vec2(180.0, 32.0),
                        true,
                    )
                    .clicked()
                    {
                        self.start_microsoft_pkce_login(ctx.clone());
                    }

                    if !self.config.developer_mode {
                        let _ = theme::primary_button(
                            ui,
                            "Add Offline Account",
                            egui::vec2(156.0, 32.0),
                            false,
                        )
                        .on_disabled_hover_text(
                            "Enable Offline Mode in the bottom-left sidebar to add an offline account.",
                        );
                    }
                });

                ui.add_space(4.0);
                if theme::secondary_button(ui, "Use Device Code instead").clicked() {
                    self.start_microsoft_login(ctx.clone());
                }

                if !self.config.developer_mode {
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new("Enable Offline Mode in the bottom-left sidebar to add an offline account.")
                            .size(11.5)
                            .color(theme::TEXT_DIM),
                    );
                } else {
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        let resp = theme::styled_text_edit(
                            ui,
                            &mut self.offline_account_draft,
                            "Offline username (1–16 chars)",
                            220.0,
                        );
                        if resp.changed() {
                            self.offline_account_draft =
                                self.offline_account_draft.chars().take(16).collect();
                            self.offline_account_error = None;
                        }
                        let enter =
                            resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        if theme::secondary_button(ui, "Add Offline Account").clicked() || enter {
                            self.add_offline_account();
                        }
                    });
                    if let Some(ref err) = self.offline_account_error {
                        ui.label(RichText::new(err).size(11.5).color(theme::ERR_RED));
                    }
                }

                if let Some(ref status) = self.auth_status {
                    ui.add_space(4.0);
                    ui.label(RichText::new(status).size(12.0).color(theme::TEXT_MUTED));
                }
            }

            if let Some(ref notice) = self.allowlist_notice {
                ui.add_space(8.0);
                theme::pill_frame(Color32::from_rgb(44, 36, 18), theme::WARN_AMBER).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        RichText::new(format!("⚠ {notice}"))
                            .size(12.0)
                            .color(theme::WARN_AMBER),
                    );
                });
            }

            if let Some(ref err) = self.auth_error {
                ui.add_space(8.0);
                theme::danger_frame().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        RichText::new(format!("✖ {err}"))
                            .size(12.0)
                            .color(theme::ERR_RED),
                    );
                });
            }
        });

        ui.add_space(8.0);

        // Saved Accounts list (Microsoft + Offline)
        let saved_offline = self.config.offline_accounts.clone();
        let saved_msa = self.saved_msa_session.clone();
        let total_accounts = usize::from(saved_msa.is_some()) + saved_offline.len();
        ui.label(
            RichText::new(format!("Saved Accounts ({total_accounts})"))
                .size(14.5)
                .strong()
                .color(theme::TEXT_BRIGHT),
        );

        let mut switch_msa = false;
        let mut sign_out_msa = false;
        let mut switch_offline: Option<String> = None;
        let mut remove_offline: Option<String> = None;

        if total_accounts == 0 {
            theme::card_frame().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    RichText::new("No accounts added yet.")
                        .size(13.0)
                        .strong()
                        .color(theme::TEXT_PRIMARY),
                );
                ui.label(
                    RichText::new("Use Add Microsoft Account above, or enable Offline Mode to add an offline account.")
                        .size(12.0)
                        .color(theme::TEXT_MUTED),
                );
            });
        } else {
            if let Some(msa) = saved_msa {
                let is_active = self
                    .session
                    .as_ref()
                    .is_some_and(|s| s.mode == AuthMode::Microsoft && s.uuid == msa.uuid);
                let border = if is_active {
                    egui::Stroke::new(1.5_f32, theme::ACCENT_CYAN)
                } else {
                    egui::Stroke::new(1.0_f32, theme::BORDER_SUBTLE)
                };
                egui::Frame::new()
                    .fill(theme::BG_CARD)
                    .stroke(border)
                    .corner_radius(egui::CornerRadius::same(theme::RADIUS_CARD))
                    .inner_margin(egui::Margin::symmetric(14, 12))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            self.draw_account_avatar(ui, &msa.username);
                            ui.add_space(8.0);
                            ui.vertical(|ui| {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(&msa.username)
                                            .size(15.0)
                                            .strong()
                                            .color(theme::TEXT_BRIGHT),
                                    );
                                    theme::pill_frame(
                                        Color32::from_rgb(16, 42, 34),
                                        Color32::from_rgb(38, 120, 92),
                                    )
                                    .show(ui, |ui| {
                                        ui.label(
                                            RichText::new("Microsoft")
                                                .size(10.5)
                                                .color(theme::OK_GREEN),
                                        );
                                    });
                                    if is_active {
                                        theme::pill_frame(
                                            Color32::from_rgb(20, 44, 62),
                                            theme::ACCENT_CYAN,
                                        )
                                        .show(ui, |ui| {
                                            ui.label(
                                                RichText::new("Active")
                                                    .size(10.5)
                                                    .color(theme::ACCENT_CYAN),
                                            );
                                        });
                                    }
                                });
                                ui.label(
                                    RichText::new(msa.uuid.to_string())
                                        .size(11.0)
                                        .monospace()
                                        .color(theme::TEXT_DIM),
                                );
                            });
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if theme::uninstall_button(ui, "Sign Out", 88.0).clicked() {
                                        sign_out_msa = true;
                                    }
                                    if !is_active {
                                        ui.add_space(6.0);
                                        if theme::secondary_button(ui, "Use").clicked() {
                                            switch_msa = true;
                                        }
                                    }
                                },
                            );
                        });
                    });
            }

            for uname in &saved_offline {
                let is_active = self.session.as_ref().is_some_and(|s| {
                    s.mode == AuthMode::DeveloperOffline && s.username.eq_ignore_ascii_case(uname)
                });
                let border = if is_active {
                    egui::Stroke::new(1.5_f32, theme::ACCENT_VIOLET)
                } else {
                    egui::Stroke::new(1.0_f32, theme::BORDER_SUBTLE)
                };
                let uuid_str = offline_uuid(uname).to_string();
                egui::Frame::new()
                    .fill(theme::BG_CARD)
                    .stroke(border)
                    .corner_radius(egui::CornerRadius::same(theme::RADIUS_CARD))
                    .inner_margin(egui::Margin::symmetric(14, 12))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            self.draw_account_avatar(ui, uname);
                            ui.add_space(8.0);
                            ui.vertical(|ui| {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(uname)
                                            .size(15.0)
                                            .strong()
                                            .color(theme::TEXT_BRIGHT),
                                    );
                                    theme::pill_frame(
                                        Color32::from_rgb(32, 24, 48),
                                        theme::ACCENT_VIOLET,
                                    )
                                    .show(ui, |ui| {
                                        ui.label(
                                            RichText::new("Offline")
                                                .size(10.5)
                                                .color(Color32::from_rgb(196, 181, 253)),
                                        );
                                    });
                                    if is_active {
                                        theme::pill_frame(
                                            Color32::from_rgb(20, 44, 62),
                                            theme::ACCENT_CYAN,
                                        )
                                        .show(ui, |ui| {
                                            ui.label(
                                                RichText::new("Active")
                                                    .size(10.5)
                                                    .color(theme::ACCENT_CYAN),
                                            );
                                        });
                                    }
                                });
                                ui.label(
                                    RichText::new(uuid_str)
                                        .size(11.0)
                                        .monospace()
                                        .color(theme::TEXT_DIM),
                                );
                            });
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if theme::uninstall_button(ui, "Remove", 88.0).clicked() {
                                        remove_offline = Some(uname.clone());
                                    }
                                    if !is_active {
                                        ui.add_space(6.0);
                                        let can_use = self.config.developer_mode;
                                        ui.add_enabled_ui(can_use, |ui| {
                                            let resp = theme::secondary_button(ui, "Use");
                                            let resp = if can_use {
                                                resp
                                            } else {
                                                resp.on_disabled_hover_text(
                                                    "Enable Offline Mode to switch to an offline account.",
                                                )
                                            };
                                            if resp.clicked() {
                                                switch_offline = Some(uname.clone());
                                            }
                                        });
                                    }
                                },
                            );
                        });
                    });
            }
        }

        if sign_out_msa {
            let _ = self.token_store.clear();
            let was_active = self
                .session
                .as_ref()
                .is_some_and(|s| s.mode == AuthMode::Microsoft);
            self.saved_msa_session = None;
            if was_active {
                self.session = None;
            }
            self.auth_status = Some("Signed out of Microsoft account.".to_string());
            self.status_line = "Signed out".to_string();
        }
        if switch_msa {
            self.switch_to_microsoft_account();
        }
        if let Some(uname) = switch_offline {
            self.switch_to_offline_account(&uname);
        }
        if let Some(uname) = remove_offline {
            self.remove_offline_account(&uname);
        }
    }

    fn draw_account_avatar(&self, ui: &mut egui::Ui, username: &str) {
        let (rect, _) = ui.allocate_exact_size(egui::vec2(48.0, 48.0), egui::Sense::hover());
        ui.painter().rect(
            rect,
            egui::CornerRadius::same(8),
            theme::BG_INPUT,
            egui::Stroke::new(1.0_f32, theme::BORDER_SUBTLE),
            egui::StrokeKind::Inside,
        );
        if let Some((ref rgba, w, h)) = self.skin_raw_rgba {
            if let Some(head_img) = build_skin_head_preview(rgba, w, h) {
                let head_tex = ui.ctx().load_texture(
                    "lepton_account_avatar_head",
                    head_img,
                    TextureOptions::NEAREST,
                );
                let inner = rect.shrink(4.0);
                ui.put(
                    inner,
                    egui::Image::new(&head_tex)
                        .fit_to_exact_size(egui::vec2(40.0, 40.0))
                        .corner_radius(egui::CornerRadius::same(4)),
                );
                return;
            }
        }
        ui.painter().text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            mod_monogram(username),
            egui::FontId::proportional(16.0),
            theme::ACCENT_CYAN,
        );
    }

    fn render_settings_page(&mut self, ui: &mut egui::Ui, _ctx: &egui::Context) {
        ui.heading(
            RichText::new("Settings")
                .size(22.0)
                .strong()
                .color(theme::TEXT_BRIGHT),
        );

        // Global RAM Slider (2048 MB default, no hard 1024 MB cap) — full width
        theme::card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            let (_, rec_max) = recommended_heap_mb(self.system_mem.total_mb);
            let mut global_mb = self.config.global_ram_mb.unwrap_or(rec_max);
            let has_shaders = !self.installed_shaders.is_empty();

            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Memory Allocation (Global RAM)")
                        .size(14.0)
                        .strong()
                        .color(theme::TEXT_BRIGHT),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let has_custom = self.config.global_ram_mb.is_some()
                        || self.config.danger_zone.min_heap_mb_override.is_some()
                        || self.config.danger_zone.max_heap_mb_override.is_some();
                    if has_custom && theme::secondary_button(ui, "Reset to Default").clicked() {
                        let (def_min, def_max) =
                            reset_global_ram_to_default(&mut self.config, self.system_mem.total_mb);
                        self.min_heap_input = def_min.to_string();
                        self.max_heap_input = def_max.to_string();
                        let _ = save_config(&self.paths, &self.config);
                        global_mb = rec_max;
                    }
                });
            });

            ui.label(
                RichText::new(
                    "Defaults to 2048 MB (2 GB) and scales down on low-RAM PCs. Slide freely up to 16 GB for heavy modpacks or shaders (no hard cap).",
                )
                .size(12.0)
                .color(theme::TEXT_MUTED),
            );

            ui.horizontal(|ui| {
                let slider_w = (ui.available_width() - 170.0).max(180.0);
                let slider_resp = theme::ram_slider(
                    ui,
                    &mut global_mb,
                    RAM_SLIDER_MIN_MB,
                    RAM_SLIDER_MAX_MB,
                    RAM_SLIDER_STEP_MB,
                    slider_w,
                );
                if slider_resp.changed() {
                    let (derived_min, applied_max) =
                        apply_global_ram_slider(&mut self.config, global_mb);
                    self.min_heap_input = derived_min.to_string();
                    self.max_heap_input = applied_max.to_string();
                    let _ = save_config(&self.paths, &self.config);
                }
                let gb_label = if self.config.global_ram_mb.is_none() {
                    format!("{global_mb} MB (default)")
                } else {
                    format!("{global_mb} MB ({:.2} GB)", global_mb as f64 / 1024.0)
                };
                ui.label(
                    RichText::new(gb_label)
                        .size(12.5)
                        .strong()
                        .color(theme::ACCENT_CYAN),
                );
            });

            for warn in ram_advisory_warnings(global_mb, self.system_mem.total_mb, has_shaders) {
                ui.label(
                    RichText::new(format!("⚠ {warn}"))
                        .size(11.5)
                        .color(theme::WARN_AMBER),
                );
            }

            let active_inst_override = self.active_instance().and_then(|i| i.max_heap_mb_override);
            let eff = resolve_effective_heap(
                self.config.global_ram_mb,
                active_inst_override,
                &self.config.danger_zone,
                self.system_mem.total_mb,
            );
            ui.label(
                RichText::new(format!(
                    "Effective next launch: -Xms{}M -Xmx{}M ({})",
                    eff.min_mb,
                    eff.max_mb,
                    eff.source.label()
                ))
                .size(11.0)
                .monospace()
                .color(theme::TEXT_DIM),
            );
        });

        // Runtime & cache summary (full width)
        theme::card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new("Runtime & Global Cache")
                    .size(14.0)
                    .strong()
                    .color(theme::TEXT_BRIGHT),
            );
            let (rec_min, rec_max) = recommended_heap_mb(self.system_mem.total_mb);
            let java_label = self
                .detected_java_major
                .map(|v| format!("Java {v}"))
                .unwrap_or_else(|| "Not detected on PATH".to_string());

            egui::Grid::new("settings_info_grid")
                .num_columns(2)
                .spacing([20.0, 6.0])
                .show(ui, |ui| {
                    ui.label(RichText::new("System Memory").color(theme::TEXT_MUTED));
                    ui.label(format!(
                        "{} MB total ({} MB available)",
                        self.system_mem.total_mb, self.system_mem.available_mb
                    ));
                    ui.end_row();

                    ui.label(RichText::new("Recommended Heap").color(theme::TEXT_MUTED));
                    ui.label(format!(
                        "-Xms{rec_min}M -Xmx{rec_max}M (2 GB default; no hard cap)"
                    ));
                    ui.end_row();

                    ui.label(RichText::new("Detected Java").color(theme::TEXT_MUTED));
                    ui.label(java_label);
                    ui.end_row();

                    ui.label(RichText::new("Entra Client ID").color(theme::TEXT_MUTED));
                    ui.label(RichText::new(resolve_msa_client_id()).monospace().size(11.5));
                    ui.end_row();

                    ui.label(RichText::new("Hard-Link Mod Cache").color(theme::TEXT_MUTED));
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

            if ui
                .checkbox(
                    &mut self.config.close_on_launch,
                    "Exit GUI completely on launch (zero-overhead daemon handoff)",
                )
                .changed()
            {
                let _ = save_config(&self.paths, &self.config);
            }
        });

        // Integrations card: optional Discord Rich Presence
        theme::card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new("Discord Rich Presence")
                            .size(14.0)
                            .strong()
                            .color(theme::TEXT_BRIGHT),
                    );
                    ui.label(
                        RichText::new("Show your Minecraft version and playtime on Discord.")
                            .size(12.0)
                            .color(theme::TEXT_MUTED),
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let mut enabled = self.config.discord_rpc_enabled;
                    if theme::toggle_switch(ui, &mut enabled, theme::ACCENT_CYAN).changed() {
                        self.config.discord_rpc_enabled = enabled;
                        if enabled {
                            if self.discord_rpc.is_none()
                                && !matches!(self.launch_state, LaunchState::Running { .. })
                            {
                                self.discord_rpc = Some(DiscordRpcHandle::start_in_launcher());
                            }
                        } else if let Some(rpc) = self.discord_rpc.take() {
                            rpc.stop();
                        }
                        let _ = save_config(&self.paths, &self.config);
                    }
                });
            });
        });

        // Updates card: automatic GitHub Releases check + manual Check Now
        theme::card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new("Check for updates on startup")
                            .size(14.0)
                            .strong()
                            .color(theme::TEXT_BRIGHT),
                    );
                    ui.label(
                        RichText::new(format!(
                            "Current version v{} · checks GitHub Releases quietly in the background.",
                            env!("CARGO_PKG_VERSION")
                        ))
                        .size(12.0)
                        .color(theme::TEXT_MUTED),
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let mut enabled = self.config.check_for_updates;
                    if theme::toggle_switch(ui, &mut enabled, theme::ACCENT_CYAN).changed() {
                        self.config.check_for_updates = enabled;
                        let _ = save_config(&self.paths, &self.config);
                    }
                });
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let btn_label = if self.update_checking {
                    "Checking..."
                } else {
                    "Check Now"
                };
                if ui
                    .add_enabled_ui(!self.update_checking, |ui| {
                        theme::secondary_button(ui, btn_label)
                    })
                    .inner
                    .clicked()
                {
                    self.spawn_update_check(_ctx, true);
                }
                if self.update_checking {
                    ui.spinner();
                }
                if let Some((ref msg, color)) = self.update_status {
                    ui.label(RichText::new(msg).size(12.0).color(color));
                }
                if let Some(ref skipped) = self.config.skipped_update_version.clone() {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if theme::clickable_cursor(
                            ui.small_button(format!("Reset skipped ({skipped})")),
                        )
                        .clicked()
                        {
                            self.config.skipped_update_version = None;
                            let _ = save_config(&self.paths, &self.config);
                            self.update_status = Some((
                                "Cleared skipped update version.".to_string(),
                                theme::TEXT_MUTED,
                            ));
                        }
                    });
                }
            });
        });

        // Guardrailed Danger Zone (full width)
        theme::danger_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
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
                        "Warning: Overriding Lepton Launcher's safe defaults can exceed the 1 GB memory budget, \
                         trigger OS swapping/OOM kills, or prevent Minecraft from booting.",
                    )
                    .size(12.0)
                    .color(theme::WARN_AMBER),
                );
                if ui
                    .checkbox(
                        &mut self.config.danger_zone.acknowledged,
                        "I understand the risks and want to unlock custom JVM & RAM overrides.",
                    )
                    .changed()
                {
                    if !self.config.danger_zone.acknowledged {
                        self.config.danger_zone.min_heap_mb_override = None;
                        self.config.danger_zone.max_heap_mb_override = None;
                        let eff = resolve_effective_heap(
                            self.config.global_ram_mb,
                            self.active_instance().and_then(|i| i.max_heap_mb_override),
                            &self.config.danger_zone,
                            self.system_mem.total_mb,
                        );
                        self.min_heap_input = eff.min_mb.to_string();
                        self.max_heap_input = eff.max_mb.to_string();
                    }
                    let _ = save_config(&self.paths, &self.config);
                }

                let unlocked = self.config.danger_zone.acknowledged;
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
                                    .hint_text("-XX:+UseG1GC")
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

                    if ui
                        .checkbox(
                            &mut self.config.danger_zone.disable_safety_flags,
                            "Disable Lepton Launcher's curated low-RAM GC & safety flags",
                        )
                        .changed()
                    {
                        let _ = save_config(&self.paths, &self.config);
                    }

                    if ui.button("Reset Danger Zone to Safe Defaults").clicked() {
                        let (rec_min, rec_max) = recommended_heap_mb(self.system_mem.total_mb);
                        self.config.danger_zone = Default::default();
                        self.min_heap_input = rec_min.to_string();
                        self.max_heap_input = rec_max.to_string();
                        let _ = save_config(&self.paths, &self.config);
                    }
                });

                let report =
                    validate_danger_zone(&self.config.danger_zone, self.system_mem.total_mb);
                if !report.errors.is_empty() || !report.warnings.is_empty() {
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
                } else if let Ok(preview) = build_jvm_settings_with_overrides(
                    &self.config.danger_zone,
                    self.config.global_ram_mb,
                    self.active_instance().and_then(|i| i.max_heap_mb_override),
                    self.detected_java_major.unwrap_or(21),
                    self.system_mem.total_mb,
                ) {
                    ui.label(
                        RichText::new(format!("Effective args: {}", preview.args.join(" ")))
                            .size(11.0)
                            .monospace()
                            .color(theme::TEXT_DIM),
                    );
                }
            });
        });
    }

    fn render_skins_page(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let is_msa = self
            .session
            .as_ref()
            .is_some_and(|s| s.mode == AuthMode::Microsoft)
            && !self.config.developer_mode;
        let selected_entry = self
            .selected_skin_id
            .as_ref()
            .and_then(|id| self.saved_skins.iter().find(|s| s.id == *id))
            .cloned();

        ui.horizontal(|ui| {
            ui.heading(
                RichText::new("Skins")
                    .size(22.0)
                    .strong()
                    .color(theme::TEXT_BRIGHT),
            );
            theme::pill_frame(Color32::from_rgb(20, 44, 62), theme::ACCENT_CYAN).show(ui, |ui| {
                ui.label(
                    RichText::new(self.active_skin_variant.display_name())
                        .size(11.5)
                        .color(theme::ACCENT_CYAN),
                );
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if self.skin_busy {
                    ui.spinner();
                } else {
                    let refresh_btn = egui::Button::new(
                        RichText::new("Refresh")
                            .size(12.5)
                            .color(if is_msa {
                                theme::TEXT_PRIMARY
                            } else {
                                theme::TEXT_DIM
                            }),
                    )
                    .fill(theme::BG_HOVER)
                    .stroke(egui::Stroke::new(1.0_f32, theme::BORDER_BUTTON))
                    .corner_radius(egui::CornerRadius::same(theme::RADIUS_CONTROL))
                    .min_size(egui::vec2(86.0, 30.0));
                    if ui
                        .add_enabled(is_msa, refresh_btn)
                        .on_disabled_hover_text("Sign in with a Microsoft account to fetch your active skin.")
                        .clicked()
                    {
                        self.refresh_active_skin(ctx.clone());
                    }
                }
            });
        });

        ui.label(
            RichText::new("Manage your saved Minecraft skins and apply the selected skin to your profile.")
                .size(12.5)
                .color(theme::TEXT_MUTED),
        );

        ui.add_space(6.0);

        if !is_msa {
            let banner_bg = if self.config.developer_mode {
                Color32::from_rgb(32, 24, 48)
            } else {
                Color32::from_rgb(44, 36, 18)
            };
            let banner_border = if self.config.developer_mode {
                theme::ACCENT_VIOLET
            } else {
                theme::WARN_AMBER
            };
            let banner_fg = if self.config.developer_mode {
                Color32::from_rgb(196, 181, 253)
            } else {
                theme::WARN_AMBER
            };
            let banner_msg = if self.config.developer_mode {
                "Offline Mode is active — Mojang skin uploads and active profile lookups require a signed-in Microsoft account. You can still manage and preview saved skins below."
            } else {
                "Sign in with a Microsoft account from the sidebar to fetch or apply skins to Mojang. You can still manage and preview saved skins below."
            };
            theme::pill_frame(banner_bg, banner_border).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(banner_msg).size(12.0).color(banner_fg));
            });
            ui.add_space(6.0);
        }

        // Active / selected skin card (top)
        theme::card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_top(|ui| {
                // Front-facing player preview box.
                ui.vertical(|ui| {
                    let (frame_rect, _) =
                        ui.allocate_exact_size(egui::vec2(120.0, 176.0), egui::Sense::hover());
                    ui.painter().rect(
                        frame_rect,
                        egui::CornerRadius::same(theme::RADIUS_CARD),
                        theme::BG_INPUT,
                        egui::Stroke::new(1.0_f32, theme::BORDER_SUBTLE),
                        egui::StrokeKind::Inside,
                    );
                    if let Some(ref tex) = self.skin_character_texture {
                        let inner = egui::Rect::from_center_size(
                            frame_rect.center(),
                            egui::vec2(76.0, 152.0),
                        );
                        ui.put(
                            inner,
                            egui::Image::new(tex).fit_to_exact_size(egui::vec2(76.0, 152.0)),
                        );
                    } else if let Some(ref tex) = self.skin_preview_texture {
                        let inner = egui::Rect::from_center_size(
                            frame_rect.center(),
                            egui::vec2(88.0, 88.0),
                        );
                        ui.put(
                            inner,
                            egui::Image::new(tex).fit_to_exact_size(egui::vec2(88.0, 88.0)),
                        );
                    } else {
                        ui.painter().text(
                            frame_rect.center(),
                            egui::Align2::CENTER_CENTER,
                            "No Skin\nSelected",
                            egui::FontId::proportional(12.0),
                            theme::TEXT_DIM,
                        );
                    }
                    ui.add_space(8.0);
                    ui.allocate_ui_with_layout(
                        egui::vec2(frame_rect.width(), 16.0),
                        egui::Layout::centered_and_justified(egui::Direction::LeftToRight),
                        |ui| {
                            ui.label(
                                RichText::new("Front Preview")
                                    .size(10.5)
                                    .color(theme::TEXT_DIM),
                            );
                        },
                    );
                });

                ui.add_space(16.0);

                ui.vertical(|ui| {
                    let heading = selected_entry
                        .as_ref()
                        .map(|e| e.name.as_str())
                        .or_else(|| self.session.as_ref().map(|s| s.username.as_str()))
                        .unwrap_or("Not signed in");
                    ui.label(
                        RichText::new(heading)
                            .size(16.0)
                            .strong()
                            .color(theme::TEXT_BRIGHT),
                    );
                    let mode_text = if self.config.developer_mode {
                        "Offline Account"
                    } else if is_msa {
                        "Microsoft Account"
                    } else {
                        "Signed out"
                    };
                    ui.label(RichText::new(mode_text).size(11.5).color(theme::TEXT_MUTED));

                    ui.add_space(10.0);
                    ui.label(
                        RichText::new("Arm Model")
                            .size(12.0)
                            .color(theme::TEXT_MUTED),
                    );
                    ui.horizontal(|ui| {
                        let prev = self.active_skin_variant;
                        if theme::pill_select_button(
                            ui,
                            self.active_skin_variant == SkinVariant::Classic,
                            "Classic (4px)",
                        )
                        .clicked()
                        {
                            self.active_skin_variant = SkinVariant::Classic;
                        }
                        if theme::pill_select_button(
                            ui,
                            self.active_skin_variant == SkinVariant::Slim,
                            "Slim (3px)",
                        )
                        .clicked()
                        {
                            self.active_skin_variant = SkinVariant::Slim;
                        }
                        if self.active_skin_variant != prev {
                            self.update_selected_skin_variant(ctx, self.active_skin_variant);
                        }
                    });

                    ui.add_space(10.0);
                    let apply_enabled = is_msa && !self.skin_busy && selected_entry.is_some();
                    let disabled_tip = if !is_msa {
                        "Applying skins requires a signed-in Microsoft account (unavailable in Offline Mode)."
                    } else if selected_entry.is_none() {
                        "Add and select a skin below to apply it."
                    } else {
                        "Applying skin..."
                    };
                    let apply_btn = egui::Button::new(
                        RichText::new("Apply Skin")
                            .strong()
                            .color(if apply_enabled {
                                Color32::from_rgb(10, 14, 20)
                            } else {
                                theme::TEXT_DIM
                            }),
                    )
                    .fill(if apply_enabled {
                        theme::ACCENT_CYAN
                    } else {
                        theme::BG_HOVER
                    })
                    .corner_radius(egui::CornerRadius::same(theme::RADIUS_CONTROL))
                    .min_size(egui::vec2(118.0, 32.0));
                    if ui
                        .add_enabled(apply_enabled, apply_btn)
                        .on_disabled_hover_text(disabled_tip)
                        .clicked()
                    {
                        self.trigger_skin_upload(ctx.clone());
                    }

                    if let Some((ref msg, col)) = self.skin_status {
                        ui.add_space(4.0);
                        ui.label(RichText::new(msg).size(12.0).color(col));
                    }

                    if let Some(ref tex) = self.skin_preview_texture {
                        ui.add_space(10.0);
                        ui.label(
                            RichText::new("Texture Sheet (64×64)")
                                .size(11.0)
                                .color(theme::TEXT_DIM),
                        );
                        ui.add(
                            egui::Image::new(tex)
                                .fit_to_exact_size(egui::vec2(64.0, 64.0))
                                .corner_radius(egui::CornerRadius::same(4)),
                        );
                    }
                });
            });
        });

        // Saved Skins library grid (below active card)
        ui.add_space(10.0);
        let add_skin_button = |ui: &mut egui::Ui, min_size: egui::Vec2| {
            ui.add(
                egui::Button::new(
                    RichText::new("+ Add Skin")
                        .size(12.5)
                        .strong()
                        .color(Color32::from_rgb(0x0B, 0x0D, 0x12)),
                )
                .fill(theme::ACCENT_CYAN)
                .corner_radius(egui::CornerRadius::same(theme::RADIUS_CONTROL))
                .min_size(min_size),
            )
        };

        if self.saved_skins.is_empty() {
            ui.label(
                RichText::new(format!("Saved Skins ({})", self.saved_skins.len()))
                    .size(14.5)
                    .strong()
                    .color(theme::TEXT_BRIGHT),
            );
        } else {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!("Saved Skins ({})", self.saved_skins.len()))
                        .size(14.5)
                        .strong()
                        .color(theme::TEXT_BRIGHT),
                );
                ui.add_space(8.0);
                if add_skin_button(ui, egui::vec2(106.0, 28.0)).clicked() {
                    self.pick_skin_file(ctx.clone());
                }
            });
        }

        let mut select_id: Option<String> = None;
        let mut remove_target: Option<(String, String)> = None;

        if self.saved_skins.is_empty() {
            theme::card_frame().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.vertical_centered(|ui| {
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new("No saved skins yet.")
                            .size(13.5)
                            .strong()
                            .color(theme::TEXT_PRIMARY),
                    );
                    ui.label(
                        RichText::new("Import a 64×64 or 64×32 Minecraft skin (.png) to build your library.")
                            .size(12.0)
                            .color(theme::TEXT_MUTED),
                    );
                    ui.add_space(10.0);
                    if add_skin_button(ui, egui::vec2(124.0, 34.0)).clicked() {
                        self.pick_skin_file(ctx.clone());
                    }
                    ui.add_space(6.0);
                });
            });
        } else {
            let avail_w = ui.available_width();
            let card_w = 176.0_f32;
            let gap = 12.0_f32;
            let cols = ((avail_w + gap) / (card_w + gap)).floor().max(1.0) as usize;

            egui::Grid::new("saved_skins_grid")
                .num_columns(cols)
                .spacing([gap, gap])
                .show(ui, |ui| {
                    for (idx, entry) in self.saved_skins.iter().enumerate() {
                        let is_selected = self.selected_skin_id.as_deref() == Some(entry.id.as_str());
                        let border = if is_selected {
                            egui::Stroke::new(1.5_f32, theme::ACCENT_CYAN)
                        } else {
                            egui::Stroke::new(1.0_f32, theme::BORDER_SUBTLE)
                        };
                        egui::Frame::new()
                            .fill(theme::BG_CARD)
                            .stroke(border)
                            .corner_radius(egui::CornerRadius::same(theme::RADIUS_CARD))
                            .inner_margin(egui::Margin::same(12))
                            .show(ui, |ui| {
                                ui.set_width(card_w - 24.0);
                                ui.vertical_centered(|ui| {
                                    let (p_rect, p_resp) = ui.allocate_exact_size(
                                        egui::vec2(76.0, 96.0),
                                        egui::Sense::click(),
                                    );
                                    ui.painter().rect(
                                        p_rect,
                                        egui::CornerRadius::same(theme::RADIUS_CONTROL),
                                        theme::BG_INPUT,
                                        egui::Stroke::new(1.0_f32, theme::BORDER_SUBTLE),
                                        egui::StrokeKind::Inside,
                                    );
                                    if let Some(prev) = self.saved_skin_previews.get(&entry.id) {
                                        if let Some(ref front) = prev.front_tex {
                                            let inner = egui::Rect::from_center_size(
                                                p_rect.center(),
                                                egui::vec2(42.0, 84.0),
                                            );
                                            ui.put(
                                                inner,
                                                egui::Image::new(front)
                                                    .fit_to_exact_size(egui::vec2(42.0, 84.0)),
                                            );
                                        } else {
                                            let inner = egui::Rect::from_center_size(
                                                p_rect.center(),
                                                egui::vec2(56.0, 56.0),
                                            );
                                            ui.put(
                                                inner,
                                                egui::Image::new(&prev.sheet_tex)
                                                    .fit_to_exact_size(egui::vec2(56.0, 56.0)),
                                            );
                                        }
                                    }
                                    if p_resp.clicked() {
                                        select_id = Some(entry.id.clone());
                                    }

                                    ui.add_space(6.0);
                                    let display_name = truncate_label(&entry.name, 18);
                                    let name_resp = ui.add(
                                        egui::Label::new(
                                            RichText::new(display_name)
                                                .size(13.0)
                                                .strong()
                                                .color(theme::TEXT_BRIGHT),
                                        )
                                        .sense(egui::Sense::click()),
                                    );
                                    if name_resp.on_hover_text(&entry.name).clicked() {
                                        select_id = Some(entry.id.clone());
                                    }

                                    ui.add_space(2.0);
                                    theme::pill_frame(
                                        Color32::from_rgb(20, 44, 62),
                                        if is_selected {
                                            theme::ACCENT_CYAN
                                        } else {
                                            theme::BORDER_SUBTLE
                                        },
                                    )
                                    .show(ui, |ui| {
                                        ui.label(
                                            RichText::new(entry.variant.display_name())
                                                .size(10.5)
                                                .color(if is_selected {
                                                    theme::ACCENT_CYAN
                                                } else {
                                                    theme::TEXT_MUTED
                                                }),
                                        );
                                    });

                                    ui.add_space(8.0);
                                    ui.horizontal(|ui| {
                                        let select_label = if is_selected { "Selected" } else { "Select" };
                                        if theme::pill_select_button(ui, is_selected, select_label)
                                            .clicked()
                                        {
                                            select_id = Some(entry.id.clone());
                                        }
                                        if theme::uninstall_button(ui, "Remove", 66.0).clicked() {
                                            remove_target =
                                                Some((entry.id.clone(), entry.name.clone()));
                                        }
                                    });
                                });
                            });

                        if (idx + 1) % cols == 0 {
                            ui.end_row();
                        }
                    }
                });
        }

        if let Some(id) = select_id {
            self.select_saved_skin(id);
        }
        if let Some(target) = remove_target {
            self.confirm_remove_skin = Some(target);
        }
    }
    fn render_resource_packs_page(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let Some(active) = self.active_instance().cloned() else {
            ui.label("Create an instance first.");
            return;
        };
        let game_dir = PathBuf::from(&active.game_dir);

        // Top header with instance selector
        ui.horizontal(|ui| {
            ui.heading(
                RichText::new("Resource Packs")
                    .size(22.0)
                    .strong()
                    .color(theme::TEXT_BRIGHT),
            );
            ui.add_space(12.0);
            let mut switch_to = None;
            egui::ComboBox::from_id_salt("rp_instance_picker")
                .selected_text(format!("{} ({})", active.name, active.minecraft_version))
                .show_ui(ui, |ui| {
                    for inst in &self.instances {
                        if ui
                            .selectable_label(
                                inst.id == active.id,
                                format!(
                                    "{} ({} · {})",
                                    inst.name,
                                    inst.minecraft_version,
                                    inst.loader.display_name()
                                ),
                            )
                            .clicked()
                        {
                            switch_to = Some(inst.id.clone());
                        }
                    }
                });
            if let Some(id) = switch_to {
                self.select_instance(id);
            }

            let (bg, border, fg) = theme::loader_badge_colors(active.loader);
            theme::pill_frame(bg, border).show(ui, |ui| {
                ui.label(RichText::new(active.loader.display_name()).size(11.5).color(fg));
            });
        });

        // Segmented tab bar
        egui::Frame::new()
            .fill(theme::BG_INPUT)
            .stroke(egui::Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
            .corner_radius(egui::CornerRadius::same(10))
            .inner_margin(egui::Margin::same(4))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    for (tab, label) in [
                        (
                            ModsSubTab::Installed,
                            format!("Installed ({})", self.installed_resource_packs.len()),
                        ),
                        (ModsSubTab::Browse, "Browse Modrinth".to_string()),
                    ] {
                        let is_active = self.rp_tab == tab;
                        let fill = if is_active {
                            theme::BG_HOVER
                        } else {
                            Color32::TRANSPARENT
                        };
                        let border = if is_active {
                            egui::Stroke::new(1.0_f32, theme::ACCENT_CYAN)
                        } else {
                            egui::Stroke::NONE
                        };
                        let text_col = if is_active {
                            theme::TEXT_BRIGHT
                        } else {
                            theme::TEXT_MUTED
                        };
                        let btn = egui::Button::new(
                            RichText::new(label).size(13.0).strong().color(text_col),
                        )
                        .fill(fill)
                        .stroke(border)
                        .corner_radius(egui::CornerRadius::same(theme::RADIUS_CONTROL))
                        .min_size(egui::vec2(148.0, 32.0));
                        if ui.add(btn).clicked() {
                            self.rp_tab = tab;
                            if tab == ModsSubTab::Installed {
                                self.reload_installed_mods();
                            } else {
                                let key = format!(
                                    "{}:{}:{}",
                                    active.id, active.minecraft_version, self.rp_search_query
                                );
                                if self.rp_search_loaded_for.as_deref() != Some(key.as_str()) {
                                    self.run_resource_pack_search(ctx.clone());
                                }
                            }
                        }
                    }
                });
            });

        if let Some((ref notice, color)) = self.mod_notice {
            ui.label(RichText::new(notice).size(12.0).color(color));
        }

        match self.rp_tab {
            ModsSubTab::Installed => {
                ui.horizontal(|ui| {
                    let add_btn = egui::Button::new(
                        RichText::new("+ Add Resource Packs")
                            .strong()
                            .color(Color32::from_rgb(10, 14, 20)),
                    )
                    .fill(theme::ACCENT_CYAN)
                    .corner_radius(egui::CornerRadius::same(theme::RADIUS_CONTROL))
                    .min_size(egui::vec2(156.0, 32.0));
                    if ui.add(add_btn).clicked() {
                        self.rp_tab = ModsSubTab::Browse;
                        let key = format!(
                            "{}:{}:{}",
                            active.id, active.minecraft_version, self.rp_search_query
                        );
                        if self.rp_search_loaded_for.as_deref() != Some(key.as_str()) {
                            self.run_resource_pack_search(ctx.clone());
                        }
                    }
                    if theme::secondary_button(ui, "+ Import File").clicked() {
                        self.open_local_import_dialog(ctx.clone(), ContentKind::ResourcePack);
                    }
                    if theme::secondary_button(ui, "Refresh").clicked() {
                        self.reload_installed_mods();
                    }
                });

                if self.installed_resource_packs.is_empty() {
                    theme::card_frame().show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(
                            RichText::new(
                                "No resource packs installed yet. Works on Fabric, Legacy Fabric, and Vanilla — click \"+ Add Resource Packs\" to browse Modrinth.",
                            )
                            .size(12.0)
                            .color(theme::TEXT_MUTED),
                        );
                    });
                    return;
                }

                let mut toggle_name: Option<String> = None;
                let mut uninstall_target: Option<(String, String)> = None;
                for entry in &self.installed_resource_packs {
                    let display = entry
                        .file_name
                        .strip_suffix(".zip.disabled")
                        .or_else(|| entry.file_name.strip_suffix(".zip"))
                        .unwrap_or(&entry.file_name)
                        .to_string();
                    theme::mod_row_frame().show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            let mut enabled = entry.enabled;
                            if theme::toggle_switch(ui, &mut enabled, theme::ACCENT_CYAN)
                                .on_hover_text(if entry.enabled {
                                    "Disable resource pack"
                                } else {
                                    "Enable resource pack"
                                })
                                .changed()
                            {
                                toggle_name = Some(entry.file_name.clone());
                            }
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new(&display)
                                    .size(13.0)
                                    .strong()
                                    .color(if entry.enabled {
                                        theme::TEXT_BRIGHT
                                    } else {
                                        theme::TEXT_DIM
                                    }),
                            )
                            .on_hover_text(&entry.file_name);

                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if theme::uninstall_button(ui, "Uninstall", 82.0)
                                        .on_hover_text(&entry.file_name)
                                        .clicked()
                                    {
                                        uninstall_target =
                                            Some((display.clone(), entry.file_name.clone()));
                                    }
                                    ui.add_space(4.0);
                                    let (txt, bg, border, col) = if entry.enabled {
                                        (
                                            "Enabled",
                                            Color32::from_rgb(16, 42, 34),
                                            Color32::from_rgb(38, 120, 92),
                                            theme::OK_GREEN,
                                        )
                                    } else {
                                        (
                                            "Disabled",
                                            Color32::from_rgb(44, 35, 18),
                                            Color32::from_rgb(122, 92, 36),
                                            theme::WARN_AMBER,
                                        )
                                    };
                                    theme::pill_frame(bg, border).show(ui, |ui| {
                                        ui.label(RichText::new(txt).size(10.5).color(col));
                                    });
                                    ui.add_space(6.0);
                                    ui.label(
                                        RichText::new(format_file_size(entry.size_bytes))
                                            .size(11.5)
                                            .color(theme::TEXT_DIM),
                                    );
                                },
                            );
                        });
                    });
                }

                if let Some(name) = toggle_name {
                    match toggle_resource_pack_enabled(&game_dir, &name) {
                        Ok(updated) => {
                            self.mod_notice = Some((
                                format!(
                                    "{} {}",
                                    if updated.enabled { "Enabled" } else { "Disabled" },
                                    updated.file_name
                                ),
                                theme::ACCENT_CYAN,
                            ));
                            self.reload_installed_mods();
                        }
                        Err(e) => self.mod_notice = Some((e.to_string(), theme::ERR_RED)),
                    }
                }
                if let Some((display_name, filename)) = uninstall_target {
                    self.confirm_uninstall = Some(ConfirmUninstall {
                        kind: ContentKind::ResourcePack,
                        display_name,
                        filename,
                        game_dir,
                        project_id: None,
                    });
                }
            }
            ModsSubTab::Browse => {
                ui.horizontal(|ui| {
                    let resp = theme::styled_text_edit(
                        ui,
                        &mut self.rp_search_query,
                        &format!(
                            "Search Modrinth resource packs for MC {}...",
                            active.minecraft_version
                        ),
                        (ui.available_width() - 102.0).max(180.0),
                    );
                    if resp.changed() {
                        self.rp_search_dirty = true;
                        self.rp_search_last_input = Some(Instant::now());
                        ctx.request_repaint_after(Duration::from_millis(SEARCH_DEBOUNCE_MS + 20));
                    }
                    let submit =
                        resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if theme::secondary_button(ui, "Search").clicked() || submit {
                        self.rp_search_dirty = false;
                        self.run_resource_pack_search(ctx.clone());
                    }
                });

                if self.rp_search_loaded_for.is_none() && !self.rp_search_loading {
                    self.run_resource_pack_search(ctx.clone());
                } else if self.rp_search_dirty {
                    if let Some(last) = self.rp_search_last_input {
                        if last.elapsed() >= Duration::from_millis(SEARCH_DEBOUNCE_MS) {
                            self.rp_search_dirty = false;
                            self.run_resource_pack_search(ctx.clone());
                        }
                    }
                }

                if self.rp_search_loading {
                    theme::card_frame().show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(
                                RichText::new(format!(
                                    "Querying Modrinth resource packs for MC {}...",
                                    active.minecraft_version
                                ))
                                .color(theme::TEXT_MUTED),
                            );
                        });
                    });
                    return;
                }

                let mut retry = false;
                if let Some(ref err) = self.rp_search_error {
                    theme::danger_frame().show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!("✖ Could not load resource packs: {err}"))
                                    .size(12.0)
                                    .color(theme::ERR_RED),
                            );
                            if theme::secondary_button(ui, "Retry").clicked() {
                                retry = true;
                            }
                        });
                    });
                    if retry {
                        self.run_resource_pack_search(ctx.clone());
                    }
                    return;
                }

                if self.rp_search_results.is_empty() {
                    theme::card_frame().show(ui, |ui| {
                        ui.label(
                            RichText::new(format!(
                                "No matching resource packs found on Modrinth for MC {}.",
                                active.minecraft_version
                            ))
                            .color(theme::TEXT_MUTED),
                        );
                    });
                    return;
                }

                let hits = self.rp_search_results.clone();
                for hit in &hits {
                    let title_token = hit.title.split_whitespace().next().unwrap_or("");
                    let matching_file = self
                        .installed_resource_packs
                        .iter()
                        .find(|p| {
                            filename_matches_slug(&p.file_name, &hit.slug)
                                || (!title_token.is_empty()
                                    && filename_matches_slug(&p.file_name, title_token))
                        })
                        .map(|p| p.file_name.clone());
                    let is_installing = self.installing_rp_slugs.contains(&hit.slug);

                    if let Some(ref icon_url) = hit.icon_url {
                        if !icon_url.trim().is_empty() {
                            self.request_mod_icon(ctx.clone(), icon_url);
                        }
                    }
                    let icon_tex = hit
                        .icon_url
                        .as_deref()
                        .and_then(|u| self.mod_icons.get(u))
                        .and_then(|opt| opt.clone());

                    theme::card_frame()
                        .inner_margin(egui::Margin::same(14))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                if let Some(ref tex) = icon_tex {
                                    ui.add(
                                        egui::Image::new(tex)
                                            .fit_to_exact_size(egui::vec2(48.0, 48.0))
                                            .corner_radius(egui::CornerRadius::same(
                                                theme::RADIUS_CONTROL,
                                            )),
                                    );
                                } else {
                                    let (rect, _) = ui.allocate_exact_size(
                                        egui::vec2(48.0, 48.0),
                                        egui::Sense::hover(),
                                    );
                                    ui.painter().rect(
                                        rect,
                                        egui::CornerRadius::same(theme::RADIUS_CONTROL),
                                        theme::BG_HOVER,
                                        egui::Stroke::new(1.0_f32, theme::BORDER_SUBTLE),
                                        egui::StrokeKind::Inside,
                                    );
                                    ui.painter().text(
                                        rect.center(),
                                        egui::Align2::CENTER_CENTER,
                                        "▤",
                                        egui::FontId::proportional(20.0),
                                        theme::TEXT_DIM,
                                    );
                                }

                                ui.add_space(4.0);

                                ui.vertical(|ui| {
                                    ui.set_max_width((ui.available_width() - 124.0).max(160.0));
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new(&hit.title)
                                                .size(14.5)
                                                .strong()
                                                .color(theme::TEXT_BRIGHT),
                                        );
                                        ui.label(
                                            RichText::new(format!("by {}", hit.author))
                                                .size(11.5)
                                                .color(theme::TEXT_MUTED),
                                        );
                                    });
                                    ui.label(
                                        RichText::new(&hit.description)
                                            .size(12.0)
                                            .color(theme::TEXT_INPUT),
                                    );
                                    ui.label(
                                        RichText::new(format!(
                                            "{} downloads",
                                            format_downloads(hit.downloads)
                                        ))
                                        .size(11.0)
                                        .color(theme::TEXT_MUTED),
                                    );
                                });

                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if is_installing {
                                            ui.spinner();
                                        } else if let Some(ref installed_file) = matching_file {
                                            if theme::uninstall_button(ui, "Uninstall", 96.0)
                                                .clicked()
                                            {
                                                self.confirm_uninstall = Some(ConfirmUninstall {
                                                    kind: ContentKind::ResourcePack,
                                                    display_name: hit.title.clone(),
                                                    filename: installed_file.clone(),
                                                    game_dir: game_dir.clone(),
                                                    project_id: Some(hit.project_id.clone()),
                                                });
                                            }
                                        } else {
                                            let btn = egui::Button::new(
                                                RichText::new("Install")
                                                    .strong()
                                                    .color(Color32::from_rgb(10, 14, 20)),
                                            )
                                            .fill(theme::ACCENT_CYAN)
                                            .min_size(egui::vec2(96.0, 32.0));
                                            if ui.add(btn).clicked() {
                                                self.install_resource_pack_from_browser(
                                                    ctx.clone(),
                                                    hit,
                                                );
                                            }
                                        }
                                    },
                                );
                            });
                        });
                }
            }
        }
    }

    fn render_update_modal(&mut self, ctx: &egui::Context) {
        let Some(info) = self.available_update.clone() else {
            return;
        };

        let mut keep_open = true;
        let mut download = false;
        let mut skip = false;
        let mut later = false;

        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            later = true;
        }

        egui::Window::new(
            RichText::new("Update Available")
                .size(15.5)
                .strong()
                .color(theme::TEXT_BRIGHT),
        )
        .id(egui::Id::new("lepton_update_available_modal"))
        .open(&mut keep_open)
        .collapsible(false)
        .resizable(false)
        .frame(theme::modal_frame())
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .fixed_size(egui::vec2(460.0, 0.0))
        .show(ctx, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                theme::pill_frame(Color32::from_rgb(16, 40, 56), theme::ACCENT_CYAN).show(
                    ui,
                    |ui| {
                        ui.label(
                            RichText::new(format!(
                                "v{}  →  v{}",
                                info.current_version, info.latest_version
                            ))
                            .size(12.0)
                            .strong()
                            .color(theme::ACCENT_CYAN),
                        );
                    },
                );
                if let Some(ref asset_name) = info.asset_name {
                    ui.label(
                        RichText::new(asset_name)
                            .size(11.0)
                            .color(theme::TEXT_DIM),
                    );
                }
            });
            ui.add_space(6.0);
            ui.label(
                RichText::new("Release Notes")
                    .size(12.0)
                    .strong()
                    .color(theme::TEXT_MUTED),
            );
            egui::Frame::new()
                .fill(theme::BG_INPUT)
                .stroke(egui::Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
                .corner_radius(egui::CornerRadius::same(theme::RADIUS_CONTROL))
                .inner_margin(egui::Margin::same(10))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    egui::ScrollArea::vertical()
                        .max_height(150.0)
                        .show(ui, |ui| {
                            let notes = if info.release_notes.is_empty() {
                                "No release notes provided."
                            } else {
                                info.release_notes.as_str()
                            };
                            ui.label(
                                RichText::new(notes)
                                    .size(12.0)
                                    .color(theme::TEXT_INPUT),
                            );
                        });
                });
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if theme::primary_button(ui, "Download Update", egui::vec2(140.0, 32.0), true)
                    .clicked()
                {
                    download = true;
                }
                if theme::secondary_button(ui, "Skip this version").clicked() {
                    skip = true;
                }
                if theme::secondary_button(ui, "Later").clicked() {
                    later = true;
                }
            });
        });

        if download {
            let target_url = &info.html_url;
            if let Err(e) = open::that(target_url) {
                self.status_line = format!("Failed to open release page: {e}");
            } else {
                self.status_line = format!("Opened release page for v{}.", info.latest_version);
            }
            self.available_update = None;
        } else if skip {
            self.config.skipped_update_version = Some(info.tag_name.clone());
            let _ = save_config(&self.paths, &self.config);
            self.update_status = Some((
                format!("Skipped {}", info.tag_name),
                theme::TEXT_MUTED,
            ));
            self.available_update = None;
        } else if later || !keep_open {
            self.available_update = None;
        }
    }

    fn render_uninstall_modal(&mut self, ctx: &egui::Context) {
        if let Some((inst_id, inst_name)) = self.confirm_delete_instance.clone() {
            let mut keep_open = true;
            let mut cancel = false;
            let mut confirm = false;

            egui::Window::new(
                RichText::new("Delete Instance?")
                    .size(15.0)
                    .strong()
                    .color(theme::TEXT_BRIGHT),
            )
            .open(&mut keep_open)
            .collapsible(false)
            .resizable(false)
            .frame(theme::modal_frame())
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .fixed_size(egui::vec2(420.0, 156.0))
            .show(ctx, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    RichText::new(format!("Are you sure you want to delete {inst_name}?"))
                        .size(13.0)
                        .color(theme::TEXT_INPUT),
                );
                ui.label(
                    RichText::new(
                        "This permanently removes the instance folder, worlds, and installed mods from disk.",
                    )
                    .size(11.5)
                    .color(theme::TEXT_MUTED),
                );
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if theme::secondary_button(ui, "Cancel").clicked() {
                        cancel = true;
                    }
                    if theme::destructive_button(ui, "Delete", 104.0).clicked() {
                        confirm = true;
                    }
                });
            });

            if confirm {
                match delete_instance(&self.paths, &inst_id) {
                    Ok(()) => {
                        self.instances.retain(|i| i.id != inst_id);
                        if self.managing_instance_id.as_deref() == Some(inst_id.as_str()) {
                            self.managing_instance_id = None;
                        }
                        if self.selected_instance_id == inst_id {
                            if let Some(first) = self.instances.first().cloned() {
                                self.select_instance(first.id);
                            }
                        }
                        self.status_line = format!("Deleted instance '{inst_name}'");
                    }
                    Err(e) => {
                        self.status_line = format!("Failed to delete '{inst_name}': {e}");
                    }
                }
                self.confirm_delete_instance = None;
            } else if cancel || !keep_open {
                self.confirm_delete_instance = None;
            }
            return;
        }

        if let Some((skin_id, skin_name)) = self.confirm_remove_skin.clone() {
            let mut keep_open = true;
            let mut cancel = false;
            let mut confirm = false;

            egui::Window::new(
                RichText::new("Remove Skin?")
                    .size(15.0)
                    .strong()
                    .color(theme::TEXT_BRIGHT),
            )
            .open(&mut keep_open)
            .collapsible(false)
            .resizable(false)
            .frame(theme::modal_frame())
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .fixed_size(egui::vec2(420.0, 152.0))
            .show(ctx, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    RichText::new(format!("Are you sure you want to remove {skin_name}?"))
                        .size(13.0)
                        .color(theme::TEXT_INPUT),
                );
                ui.label(
                    RichText::new("This removes the saved .png copy from your local skin library.")
                        .size(11.5)
                        .color(theme::TEXT_MUTED),
                );
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if theme::secondary_button(ui, "Cancel").clicked() {
                        cancel = true;
                    }
                    if theme::destructive_button(ui, "Remove", 104.0).clicked() {
                        confirm = true;
                    }
                });
            });

            if confirm {
                match remove_saved_skin(&self.paths.skins_dir(), &skin_id) {
                    Ok(()) => {
                        self.saved_skins =
                            list_saved_skins(&self.paths.skins_dir()).unwrap_or_default();
                        self.saved_skin_previews.remove(&skin_id);
                        if self.selected_skin_id.as_deref() == Some(skin_id.as_str()) {
                            if let Some(next_id) = self.saved_skins.first().map(|s| s.id.clone()) {
                                self.select_saved_skin(next_id);
                            } else {
                                self.selected_skin_id = None;
                                self.skin_raw_rgba = None;
                                self.skin_preview_texture = None;
                                self.skin_character_texture = None;
                            }
                        }
                        self.skin_status =
                            Some((format!("Removed '{skin_name}'."), theme::TEXT_MUTED));
                        self.status_line = format!("Removed skin '{skin_name}'");
                    }
                    Err(e) => {
                        let msg = format!("Failed to remove '{skin_name}': {e}");
                        self.skin_status = Some((msg.clone(), theme::ERR_RED));
                        self.status_line = msg;
                    }
                }
                self.confirm_remove_skin = None;
            } else if cancel || !keep_open {
                self.confirm_remove_skin = None;
            }
            return;
        }

        let Some((kind, display_name, filename, game_dir)) = self
            .confirm_uninstall
            .as_ref()
            .map(|t| (t.kind, t.display_name.clone(), t.filename.clone(), t.game_dir.clone()))
        else {
            return;
        };

        let mut keep_open = true;
        let mut cancel = false;
        let mut confirm = false;

        egui::Window::new(
            RichText::new(format!("Uninstall {}?", kind.title()))
                .size(15.0)
                .strong()
                .color(theme::TEXT_BRIGHT),
        )
        .open(&mut keep_open)
        .collapsible(false)
        .resizable(false)
        .frame(theme::modal_frame())
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .fixed_size(egui::vec2(420.0, 168.0))
        .show(ctx, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new(format!(
                    "Are you sure you want to uninstall {display_name} from this instance?"
                ))
                .size(13.0)
                .color(theme::TEXT_INPUT),
            );
            ui.label(
                RichText::new("The cached file stays intact for other instances.")
                    .size(11.5)
                    .color(theme::TEXT_MUTED),
            );
            ui.label(
                RichText::new(&filename)
                    .size(10.5)
                    .monospace()
                    .color(theme::TEXT_DIM),
            );
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if theme::secondary_button(ui, "Cancel").clicked() {
                    cancel = true;
                }
                if theme::destructive_button(ui, "Uninstall", 104.0).clicked() {
                    confirm = true;
                }
            });
        });

        if confirm {
            let res = match kind {
                ContentKind::Mod => delete_installed_mod(&game_dir, &filename),
                ContentKind::Shader => delete_installed_shader(&game_dir, &filename),
                ContentKind::ResourcePack => delete_installed_resource_pack(&game_dir, &filename),
            };
            match res {
                Ok(()) => {
                    if kind == ContentKind::Mod {
                        if let Some(inst) = self
                            .instances
                            .iter_mut()
                            .find(|i| PathBuf::from(&i.game_dir) == game_dir)
                        {
                            let base_name = filename
                                .strip_suffix(".disabled")
                                .unwrap_or(&filename)
                                .to_string();
                            inst.mods.retain(|m| {
                                m.file_name.as_deref() != Some(filename.as_str())
                                    && m.file_name.as_deref() != Some(base_name.as_str())
                            });
                            let _ = save_instance(&self.paths, inst);
                        }
                    }
                    self.mod_notice = Some((
                        format!("Uninstalled {display_name}"),
                        theme::TEXT_MUTED,
                    ));
                    self.status_line = format!("Uninstalled {display_name}");
                    self.reload_installed_mods();
                }
                Err(e) => {
                    self.mod_notice = Some((e.to_string(), theme::ERR_RED));
                }
            }
            self.confirm_uninstall = None;
        } else if cancel || !keep_open {
            self.confirm_uninstall = None;
        }
    }
}

impl eframe::App for LeptonApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.drain_events(ctx);
        self.render_sidebar(ctx);
        self.render_new_instance_modal(ctx);
        self.render_uninstall_modal(ctx);
        self.render_update_modal(ctx);
        self.handle_drag_and_drop(ctx);

        // Subtle status bar along the bottom of the main workspace
        egui::TopBottomPanel::bottom("main_status_bar")
            .exact_height(28.0)
            .frame(
                egui::Frame::new()
                    .fill(theme::BG_SIDEBAR)
                    .stroke(egui::Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
                    .inner_margin(egui::Margin::symmetric(16, 4)),
            )
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    if let Some(ref busy) = self.busy_label {
                        ui.spinner();
                        ui.label(RichText::new(busy).size(11.5).color(theme::ACCENT_CYAN));
                    } else {
                        ui.label(
                            RichText::new(&self.status_line)
                                .size(11.5)
                                .color(theme::TEXT_DIM),
                        );
                    }
                });
            });

        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(theme::BG_CANVAS)
                    .inner_margin(egui::Margin::same(22)),
            )
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| match self.active_page {
                    ActivePage::Instances => self.render_instances_page(ui, ctx),
                    ActivePage::Mods => self.render_mods_page(ui, ctx),
                    ActivePage::Shaders => self.render_shaders_page(ui, ctx),
                    ActivePage::ResourcePacks => self.render_resource_packs_page(ui, ctx),
                    ActivePage::Skins => self.render_skins_page(ui, ctx),
                    ActivePage::Accounts => self.render_accounts_page(ui, ctx),
                    ActivePage::Settings => self.render_settings_page(ui, ctx),
                });
            });
    }
}

fn load_saved_skin_preview(
    ctx: &egui::Context,
    skins_dir: &std::path::Path,
    entry: &SavedSkinEntry,
) -> Option<SavedSkinPreview> {
    let bytes = std::fs::read(saved_skin_path(skins_dir, entry)).ok()?;
    let img = image::load_from_memory(&bytes).ok()?.into_rgba8();
    let (width, height) = img.dimensions();
    let raw_rgba = img.into_raw();
    let sheet =
        egui::ColorImage::from_rgba_unmultiplied([width as usize, height as usize], &raw_rgba);
    let sheet_tex = ctx.load_texture(
        format!("lepton_skin_sheet_{}", entry.id),
        sheet,
        TextureOptions::NEAREST,
    );
    let front_tex = build_skin_front_preview(&raw_rgba, width, height, entry.variant).map(|ci| {
        ctx.load_texture(
            format!("lepton_skin_front_{}", entry.id),
            ci,
            TextureOptions::NEAREST,
        )
    });
    Some(SavedSkinPreview {
        raw_rgba,
        width,
        height,
        sheet_tex,
        front_tex,
    })
}

fn installed_mod_cache_key(entry: &InstalledModEntry) -> String {
    let base_name = entry
        .file_name
        .strip_suffix(".disabled")
        .unwrap_or(&entry.file_name);
    let mtime = std::fs::metadata(&entry.path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("{base_name}:{}:{mtime}", entry.size_bytes)
}

fn load_installed_mod_meta(
    ctx: &egui::Context,
    jar_path: &str,
    cache_key: &str,
) -> CachedInstalledModMeta {
    let meta = read_mod_jar_metadata(std::path::Path::new(jar_path));
    let icon = meta.icon_png.as_deref().and_then(|bytes| {
        let img = image::load_from_memory(bytes).ok()?;
        let resized = img
            .resize_exact(32, 32, image::imageops::FilterType::Triangle)
            .into_rgba8();
        let ci = egui::ColorImage::from_rgba_unmultiplied([32, 32], resized.as_raw());
        Some(ctx.load_texture(
            format!("installed_mod_icon_{cache_key}"),
            ci,
            TextureOptions::LINEAR,
        ))
    });
    CachedInstalledModMeta {
        name: meta.name,
        version: meta.version,
        authors: meta.authors,
        icon,
    }
}

fn mod_monogram(name: &str) -> String {
    let letters: String = name
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .take(2)
        .filter_map(|w| w.chars().next())
        .map(|c| c.to_ascii_uppercase())
        .collect();
    if letters.is_empty() {
        "M".to_string()
    } else {
        letters
    }
}

fn truncate_label(text: &str, max_chars: usize) -> String {
    let mut chars = text.chars();
    let prefix: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{prefix}…")
    } else {
        prefix
    }
}

fn build_skin_head_preview(
    rgba: &[u8],
    width: u32,
    height: u32,
) -> Option<egui::ColorImage> {
    if width != 64 || (height != 64 && height != 32) {
        return None;
    }
    let out_w = 8usize;
    let out_h = 8usize;
    let mut pixels = vec![Color32::TRANSPARENT; out_w * out_h];
    let sample = |sx: usize, sy: usize| -> Color32 {
        let idx = (sy * width as usize + sx) * 4;
        if idx + 3 >= rgba.len() {
            return Color32::TRANSPARENT;
        }
        Color32::from_rgba_unmultiplied(rgba[idx], rgba[idx + 1], rgba[idx + 2], rgba[idx + 3])
    };
    for y in 0..8 {
        for x in 0..8 {
            let base = sample(8 + x, 8 + y);
            let hat = sample(40 + x, 8 + y);
            pixels[y * out_w + x] = if hat.a() > 0 { hat } else { base };
        }
    }
    Some(egui::ColorImage {
        size: [out_w, out_h],
        pixels,
    })
}

fn build_skin_front_preview(
    rgba: &[u8],
    width: u32,
    height: u32,
    variant: SkinVariant,
) -> Option<egui::ColorImage> {
    if width != 64 || (height != 64 && height != 32) {
        return None;
    }
    let out_w = 16usize;
    let out_h = 32usize;
    let mut pixels = vec![Color32::TRANSPARENT; out_w * out_h];

    let sample = |sx: usize, sy: usize| -> Color32 {
        let idx = (sy * width as usize + sx) * 4;
        if idx + 3 >= rgba.len() {
            return Color32::TRANSPARENT;
        }
        Color32::from_rgba_unmultiplied(rgba[idx], rgba[idx + 1], rgba[idx + 2], rgba[idx + 3])
    };

    let blend = |dst: Color32, src: Color32| -> Color32 {
        if src.a() == 0 {
            return dst;
        }
        if src.a() == 255 || dst.a() == 0 {
            return src;
        }
        let sa = src.a() as f32 / 255.0;
        let da = dst.a() as f32 / 255.0;
        let out_a = sa + da * (1.0 - sa);
        let mix = |sc: u8, dc: u8| -> u8 {
            ((sc as f32 * sa + dc as f32 * da * (1.0 - sa)) / out_a)
                .round()
                .clamp(0.0, 255.0) as u8
        };
        Color32::from_rgba_unmultiplied(
            mix(src.r(), dst.r()),
            mix(src.g(), dst.g()),
            mix(src.b(), dst.b()),
            (out_a * 255.0).round().clamp(0.0, 255.0) as u8,
        )
    };

    let mut blit = |sx: usize, sy: usize, sw: usize, sh: usize, dx: usize, dy: usize, flip_x: bool| {
        for y in 0..sh {
            for x in 0..sw {
                let src_x = if flip_x { sx + sw - 1 - x } else { sx + x };
                let p = sample(src_x, sy + y);
                let dst_idx = (dy + y) * out_w + (dx + x);
                pixels[dst_idx] = blend(pixels[dst_idx], p);
            }
        }
    };

    let arm_w = match variant {
        SkinVariant::Classic => 4,
        SkinVariant::Slim => 3,
    };
    let right_arm_dx = 4 - arm_w;

    // Head base + hat overlay
    blit(8, 8, 8, 8, 4, 0, false);
    blit(40, 8, 8, 8, 4, 0, false);

    // Body base + optional jacket overlay
    blit(20, 20, 8, 12, 4, 8, false);
    if height >= 64 {
        blit(20, 36, 8, 12, 4, 8, false);
    }

    // Right arm (viewer's left) + optional sleeve
    blit(44, 20, arm_w, 12, right_arm_dx, 8, false);
    if height >= 64 {
        blit(44, 36, arm_w, 12, right_arm_dx, 8, false);
    }

    // Left arm (viewer's right), mirrored for legacy 64×32 skins
    if height >= 64 {
        blit(36, 52, arm_w, 12, 12, 8, false);
        blit(52, 52, arm_w, 12, 12, 8, false);
    } else {
        blit(44, 20, arm_w, 12, 12, 8, true);
    }

    // Right leg (viewer's left) + optional pants overlay
    blit(4, 20, 4, 12, 4, 20, false);
    if height >= 64 {
        blit(4, 36, 4, 12, 4, 20, false);
    }

    // Left leg (viewer's right), mirrored for legacy 64×32 skins
    if height >= 64 {
        blit(20, 52, 4, 12, 8, 20, false);
        blit(4, 52, 4, 12, 8, 20, false);
    } else {
        blit(4, 20, 4, 12, 8, 20, true);
    }

    Some(egui::ColorImage {
        size: [out_w, out_h],
        pixels,
    })
}

fn load_logo_texture(ctx: &egui::Context) -> Option<TextureHandle> {
    let img = image::load_from_memory(APP_ICON_PNG).ok()?.into_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    let color_image = egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw());
    Some(ctx.load_texture("lepton_logo", color_image, TextureOptions::LINEAR))
}

/// Procedurally generates a crisp 16x16 pixel-art Minecraft-style Grass Block texture.
fn load_grass_block_texture(ctx: &egui::Context) -> TextureHandle {
    let mut pixels = vec![Color32::TRANSPARENT; 16 * 16];
    let grass_palette = [
        Color32::from_rgb(94, 157, 52),
        Color32::from_rgb(108, 174, 59),
        Color32::from_rgb(80, 138, 44),
        Color32::from_rgb(122, 188, 70),
    ];
    let dirt_palette = [
        Color32::from_rgb(121, 85, 58),
        Color32::from_rgb(108, 75, 50),
        Color32::from_rgb(134, 96, 67),
        Color32::from_rgb(94, 65, 43),
    ];
    // Classic stepped grass overhang profile across 16 columns.
    let fringe_depth: [usize; 16] = [4, 5, 4, 3, 4, 6, 5, 4, 3, 4, 5, 6, 4, 3, 5, 4];

    for y in 0..16usize {
        for x in 0..16usize {
            let hash = (x.wrapping_mul(37) ^ y.wrapping_mul(17) ^ (x + y).wrapping_mul(13)) % 4;
            let color = if y < fringe_depth[x] {
                if y == 0 {
                    grass_palette[3]
                } else {
                    grass_palette[hash]
                }
            } else if y == fringe_depth[x] && (x + y) % 2 == 0 {
                // Subtle shadow pixel directly beneath grass overhang.
                dirt_palette[3]
            } else {
                dirt_palette[hash]
            };
            pixels[y * 16 + x] = color;
        }
    }

    let image = egui::ColorImage {
        size: [16, 16],
        pixels,
    };
    ctx.load_texture("mc_grass_block_icon", image, TextureOptions::NEAREST)
}

fn format_last_played(ts: Option<u64>) -> String {
    let Some(secs) = ts else {
        return "Never played".to_string();
    };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(secs);
    let diff = now.saturating_sub(secs);
    if diff < 60 {
        "Played just now".to_string()
    } else if diff < 3600 {
        format!("Played {}m ago", diff / 60)
    } else if diff < 86400 {
        format!("Played {}h ago", diff / 3600)
    } else {
        format!("Played {}d ago", diff / 86400)
    }
}

fn format_downloads(count: u64) -> String {
    if count >= 1_000_000 {
        format!("{:.1}M", count as f64 / 1_000_000.0)
    } else if count >= 1_000 {
        format!("{:.1}K", count as f64 / 1_000.0)
    } else {
        count.to_string()
    }
}

fn format_file_size(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else {
        format!("{} KB", (bytes / 1024).max(1))
    }
}
