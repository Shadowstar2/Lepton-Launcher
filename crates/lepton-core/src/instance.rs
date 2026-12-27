use lepton_abi::{
    AccountSession, AuthMode, DangerZoneConfig, InstanceConfig, LaunchSpec, LauncherConfig,
    LeptonError, ResolvedMod, Result, CURATED_OPTIMIZATION_MOD_SLUGS, DEFAULT_MC_VERSION,
};
use reqwest::Client;
use std::collections::HashMap;
use std::fs;
use std::path::Path;

use crate::fabric::{build_classpath, merge_and_dedup_libraries, FabricClient};
use crate::jvm::{
    assemble_launch_arguments, build_jvm_settings, detect_system_memory, probe_java_version,
    resolve_java_executable, LAUNCHER_BRAND,
};
use crate::modrinth::ModrinthClient;
use crate::mojang::{
    current_mojang_os_arch, current_mojang_os_name, extract_natives, MojangClient,
};
use crate::paths::LeptonPaths;

/// Stage progress updates emitted during the full game boot pipeline.
#[derive(Debug, Clone)]
pub enum BootStage {
    ResolvingManifest,
    ResolvingFabric,
    DownloadingClientJar,
    DownloadingLibraries { done: usize, total: usize },
    ExtractingNatives,
    DownloadingAssets { done: usize, total: usize },
    SyncingMods,
    LaunchingDaemon,
}

impl BootStage {
    pub fn label(&self) -> String {
        match self {
            BootStage::ResolvingManifest => "Resolving manifest...".to_string(),
            BootStage::ResolvingFabric => "Resolving Fabric profile...".to_string(),
            BootStage::DownloadingClientJar => "Downloading Minecraft client JAR...".to_string(),
            BootStage::DownloadingLibraries { done, total } => {
                format!("Downloading libraries {done}/{total}")
            }
            BootStage::ExtractingNatives => "Extracting natives...".to_string(),
            BootStage::DownloadingAssets { done, total } => {
                format!("Downloading assets {done}/{total}")
            }
            BootStage::SyncingMods => "Syncing optimization mods...".to_string(),
            BootStage::LaunchingDaemon => "Launching via lepton-daemon...".to_string(),
        }
    }

    /// Coarse progress fraction `[0.0, 1.0]` for the UI progress bar.
    pub fn fraction(&self) -> f32 {
        match self {
            BootStage::ResolvingManifest => 0.05,
            BootStage::ResolvingFabric => 0.12,
            BootStage::DownloadingClientJar => 0.20,
            BootStage::DownloadingLibraries { done, total } => {
                let ratio = if *total == 0 {
                    1.0
                } else {
                    *done as f32 / *total as f32
                };
                0.22 + ratio * 0.25
            }
            BootStage::ExtractingNatives => 0.50,
            BootStage::DownloadingAssets { done, total } => {
                let ratio = if *total == 0 {
                    1.0
                } else {
                    *done as f32 / *total as f32
                };
                0.52 + ratio * 0.33
            }
            BootStage::SyncingMods => 0.88,
            BootStage::LaunchingDaemon => 0.96,
        }
    }
}

/// Creates the default Fabric instance populated with the 6 curated mod slots.
pub fn default_instance(paths: &LeptonPaths, mc_version: &str) -> InstanceConfig {
    let id = format!("fabric-{mc_version}");
    let game_dir = paths.instance_dir(&id).join(".minecraft");
    let mods = CURATED_OPTIMIZATION_MOD_SLUGS
        .iter()
        .map(|(slug, purpose)| ResolvedMod::pending(*slug, *purpose))
        .collect();

    InstanceConfig {
        id,
        name: format!("Lepton Fabric {mc_version}"),
        mc_version: mc_version.to_string(),
        fabric_loader_version: None,
        game_dir: game_dir.display().to_string(),
        mods,
    }
}

pub fn load_config(paths: &LeptonPaths) -> LauncherConfig {
    if let Ok(raw) = fs::read_to_string(&paths.config_file) {
        if let Ok(cfg) = serde_json::from_str::<LauncherConfig>(&raw) {
            return cfg;
        }
    }
    LauncherConfig::default()
}

pub fn save_config(paths: &LeptonPaths, config: &LauncherConfig) -> Result<()> {
    paths.ensure_dirs()?;
    let json = serde_json::to_string_pretty(config)?;
    fs::write(&paths.config_file, json)?;
    Ok(())
}

pub fn load_or_create_default_instance(
    paths: &LeptonPaths,
    mc_version: &str,
) -> Result<InstanceConfig> {
    paths.ensure_dirs()?;
    let ver = if mc_version.trim().is_empty() {
        DEFAULT_MC_VERSION
    } else {
        mc_version.trim()
    };
    let id = format!("fabric-{ver}");
    let meta_path = paths.instance_dir(&id).join("instance.json");
    if meta_path.exists() {
        let raw = fs::read_to_string(&meta_path)?;
        if let Ok(inst) = serde_json::from_str::<InstanceConfig>(&raw) {
            return Ok(inst);
        }
    }
    let inst = default_instance(paths, ver);
    save_instance(paths, &inst)?;
    Ok(inst)
}

pub fn save_instance(paths: &LeptonPaths, instance: &InstanceConfig) -> Result<()> {
    let meta_path = paths.instance_dir(&instance.id).join("instance.json");
    LeptonPaths::ensure_parent(&meta_path)?;
    fs::create_dir_all(Path::new(&instance.game_dir).join("mods"))?;
    let json = serde_json::to_string_pretty(instance)?;
    fs::write(meta_path, json)?;
    Ok(())
}

/// Executes the full Milestone 2 boot preparation pipeline:
/// 1. Verifies Java runtime availability.
/// 2. Fetches & caches Mojang version JSON and client JAR.
/// 3. Resolves Fabric loader & profile JSON, deduplicating libraries with Fabric precedence.
/// 4. Downloads libraries concurrently with SHA-1 verification & extracts native JARs.
/// 5. Downloads asset index & missing asset objects concurrently with SHA-1 verification.
/// 6. Syncs the curated Modrinth Fabric optimization stack into `<game_dir>/mods`.
/// 7. Builds the complete OS-specific classpath and assembled JVM/game arguments.
pub async fn prepare_full_boot_spec<F>(
    http: &Client,
    paths: &LeptonPaths,
    instance: &mut InstanceConfig,
    session: &AccountSession,
    danger_zone: &DangerZoneConfig,
    on_stage: F,
) -> Result<LaunchSpec>
where
    F: Fn(BootStage) + Send + Sync + 'static,
{
    let stage_cb = std::sync::Arc::new(on_stage);
    paths.ensure_dirs()?;

    let java_exec = resolve_java_executable(danger_zone);
    let java_major = probe_java_version(&java_exec).ok_or_else(|| {
        LeptonError::JavaNotFound(format!(
            "Java executable '{java_exec}' could not be executed. Install Java 21+ or set a custom Java path in Settings -> Danger Zone."
        ))
    })?;

    let mem = detect_system_memory();
    let jvm = build_jvm_settings(danger_zone, java_major, mem.total_mb)?;

    let os_name = current_mojang_os_name();
    let os_arch = current_mojang_os_arch();
    let mojang = MojangClient::new(http.clone());
    let fabric = FabricClient::new(http.clone());
    let modrinth = ModrinthClient::new(http.clone());

    // 1. Mojang version JSON
    stage_cb(BootStage::ResolvingManifest);
    let vanilla_version = mojang
        .fetch_and_cache_version_json(paths, &instance.mc_version)
        .await?;

    // 2. Fabric loader + profile JSON
    stage_cb(BootStage::ResolvingFabric);
    let loader_version = match instance.fabric_loader_version.clone() {
        Some(v) if !v.trim().is_empty() => v,
        _ => {
            let latest = fabric.resolve_latest_stable(&instance.mc_version).await?;
            instance.fabric_loader_version = Some(latest.version.clone());
            save_instance(paths, instance)?;
            latest.version
        }
    };
    let fabric_profile = fabric
        .fetch_and_cache_profile(paths, &instance.mc_version, &loader_version)
        .await?;

    // 3. Vanilla client JAR
    stage_cb(BootStage::DownloadingClientJar);
    let client_jar = mojang.ensure_client_jar(paths, &vanilla_version).await?;

    // 4. Merged libraries (Fabric overrides vanilla by group:artifact)
    let merged_libs = merge_and_dedup_libraries(
        &vanilla_version.libraries,
        &fabric_profile.libraries,
        os_name,
        os_arch,
    );
    let lib_cb = std::sync::Arc::clone(&stage_cb);
    let downloaded_libs = mojang
        .download_libraries(paths, &merged_libs, move |done, total| {
            lib_cb(BootStage::DownloadingLibraries { done, total });
        })
        .await?;

    // 5. Extract native libraries
    stage_cb(BootStage::ExtractingNatives);
    let natives_dir = paths.natives_dir(&instance.mc_version);
    extract_natives(&downloaded_libs.native_jars, &natives_dir)?;

    // 6. Asset index & concurrent object downloads
    let asset_index = mojang
        .fetch_and_cache_asset_index(paths, &vanilla_version)
        .await?;
    let asset_cb = std::sync::Arc::clone(&stage_cb);
    mojang
        .download_asset_objects(paths, &asset_index, move |done, total| {
            asset_cb(BootStage::DownloadingAssets { done, total });
        })
        .await?;

    // 7. Curated optimization mod stack
    stage_cb(BootStage::SyncingMods);
    let game_dir = Path::new(&instance.game_dir);
    let synced_mods = modrinth
        .sync_curated_stack(paths, game_dir, &instance.mc_version)
        .await;
    instance.mods = synced_mods;
    save_instance(paths, instance)?;

    // 8. Classpath & full JVM/game argument assembly
    let mut classpath_jars = downloaded_libs.classpath_jars;
    classpath_jars.push(client_jar);
    let classpath = build_classpath(&classpath_jars);

    let access_token = match session.mode {
        AuthMode::Microsoft => session.access_token.clone(),
        AuthMode::DeveloperOffline => "0".to_string(),
    };
    let user_type = match session.mode {
        AuthMode::Microsoft => "msa".to_string(),
        AuthMode::DeveloperOffline => "legacy".to_string(),
    };

    let mut vars: HashMap<&str, String> = HashMap::new();
    vars.insert("auth_player_name", session.username.clone());
    vars.insert("version_name", fabric_profile.id.clone());
    vars.insert("game_directory", instance.game_dir.clone());
    vars.insert("assets_root", paths.assets_dir.display().to_string());
    vars.insert("assets_index_name", vanilla_version.asset_index.id.clone());
    vars.insert("auth_uuid", session.uuid.simple().to_string());
    vars.insert("auth_access_token", access_token);
    vars.insert("clientid", "0".to_string());
    vars.insert("auth_xuid", "0".to_string());
    vars.insert("user_type", user_type);
    vars.insert("version_type", vanilla_version.version_type.clone());
    vars.insert("natives_directory", natives_dir.display().to_string());
    vars.insert("launcher_name", LAUNCHER_BRAND.to_string());
    vars.insert("launcher_version", env!("CARGO_PKG_VERSION").to_string());
    vars.insert("classpath", classpath);
    vars.insert(
        "classpath_separator",
        if cfg!(windows) { ";" } else { ":" }.to_string(),
    );
    vars.insert(
        "library_directory",
        paths.libraries_dir.display().to_string(),
    );

    let (jvm_args, game_args) = assemble_launch_arguments(
        &jvm.args,
        vanilla_version.arguments.as_ref(),
        fabric_profile.arguments.as_ref(),
        vanilla_version.minecraft_arguments.as_deref(),
        os_name,
        os_arch,
        &vars,
    );

    stage_cb(BootStage::LaunchingDaemon);

    Ok(LaunchSpec {
        instance_id: instance.id.clone(),
        instance_name: instance.name.clone(),
        mc_version: instance.mc_version.clone(),
        fabric_loader_version: instance.fabric_loader_version.clone(),
        game_dir: instance.game_dir.clone(),
        logs_dir: paths.logs_dir.display().to_string(),
        java_executable: jvm.java_executable,
        jvm_args,
        main_class: fabric_profile.main_class,
        game_args,
        player_name: session.username.clone(),
        player_uuid: session.uuid,
        auth_mode: session.mode,
    })
}

/// Lightweight launch spec builder kept for offline unit/smoke checks without downloads.
pub fn build_launch_spec(
    paths: &LeptonPaths,
    instance: &InstanceConfig,
    session: &AccountSession,
    danger_zone: &DangerZoneConfig,
) -> Result<LaunchSpec> {
    let mem = detect_system_memory();
    let java_exec = resolve_java_executable(danger_zone);
    let java_major = probe_java_version(&java_exec).unwrap_or(21);
    let jvm = build_jvm_settings(danger_zone, java_major, mem.total_mb)?;

    let main_class = if instance.fabric_loader_version.is_some() {
        "net.fabricmc.loader.impl.launch.knot.KnotClient".to_string()
    } else {
        "net.minecraft.client.main.Main".to_string()
    };

    let version_tag = instance
        .fabric_loader_version
        .as_ref()
        .map(|l| format!("fabric-loader-{l}-{}", instance.mc_version))
        .unwrap_or_else(|| instance.mc_version.clone());

    let game_args = vec![
        "--username".to_string(),
        session.username.clone(),
        "--version".to_string(),
        version_tag,
        "--gameDir".to_string(),
        instance.game_dir.clone(),
        "--assetsDir".to_string(),
        paths.assets_dir.display().to_string(),
        "--uuid".to_string(),
        session.uuid.simple().to_string(),
        "--accessToken".to_string(),
        match session.mode {
            AuthMode::Microsoft => session.access_token.clone(),
            AuthMode::DeveloperOffline => "0".to_string(),
        },
        "--userType".to_string(),
        match session.mode {
            AuthMode::Microsoft => "msa".to_string(),
            AuthMode::DeveloperOffline => "legacy".to_string(),
        },
    ];

    Ok(LaunchSpec {
        instance_id: instance.id.clone(),
        instance_name: instance.name.clone(),
        mc_version: instance.mc_version.clone(),
        fabric_loader_version: instance.fabric_loader_version.clone(),
        game_dir: instance.game_dir.clone(),
        logs_dir: paths.logs_dir.display().to_string(),
        java_executable: jvm.java_executable,
        jvm_args: jvm.args,
        main_class,
        game_args,
        player_name: session.username.clone(),
        player_uuid: session.uuid,
        auth_mode: session.mode,
    })
}
