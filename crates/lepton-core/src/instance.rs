use lepton_abi::{
    AccountSession, AuthMode, DangerZoneConfig, InstanceConfig, LaunchSpec, LauncherConfig,
    LeptonError, ModLoader, ResolvedMod, Result, DEFAULT_MC_VERSION,
};
use reqwest::Client;
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::fabric::{build_classpath, merge_and_dedup_libraries_for, FabricClient};
use crate::jvm::{
    assemble_launch_arguments, build_jvm_settings_with_overrides, detect_system_memory,
    probe_java_version, resolve_java_executable, LAUNCHER_BRAND,
};
use crate::lepton_ui::{append_fabric_add_mods, ensure_lepton_ui_jar, should_inject_lepton_ui};
use crate::modrinth::{curated_stack_for_loader, ModrinthClient};
use crate::mojang::{
    current_mojang_os_arch, current_mojang_os_name, extract_natives,
    resolve_vanilla_library_entries, MojangClient,
};
use crate::paths::LeptonPaths;

/// Stage progress updates emitted during the full game boot pipeline.
#[derive(Debug, Clone)]
pub enum BootStage {
    ResolvingManifest,
    ResolvingLoader(ModLoader),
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
            BootStage::ResolvingLoader(loader) => {
                format!("Resolving {} profile...", loader.display_name())
            }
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
            BootStage::ResolvingLoader(_) => 0.12,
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

/// Converts a display instance name into a safe filesystem ID slug.
pub fn slugify_instance_id(name: &str) -> String {
    let mut slug = String::new();
    let mut last_dash = false;
    for ch in name.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            last_dash = false;
        } else if !last_dash && !slug.is_empty() {
            slug.push('-');
            last_dash = true;
        }
    }
    let trimmed = slug.trim_matches('-').to_string();
    if trimmed.is_empty() {
        format!("instance-{}", &uuid::Uuid::new_v4().simple().to_string()[..6])
    } else {
        trimmed
    }
}

/// Creates a curated default Fabric or Legacy Fabric instance.
pub fn default_instance(paths: &LeptonPaths, mc_version: &str) -> InstanceConfig {
    let loader = ModLoader::recommended_for_mc_version(mc_version);
    let id = format!("{}-{mc_version}", match loader {
        ModLoader::LegacyFabric => "legacy-fabric",
        ModLoader::Vanilla => "vanilla",
        ModLoader::Fabric => "fabric",
    });
    let game_dir = paths.instance_dir(&id).join(".minecraft");
    let mods = curated_stack_for_loader(loader)
        .into_iter()
        .map(|(slug, purpose)| ResolvedMod::pending(slug, purpose))
        .collect();

    InstanceConfig {
        id,
        name: format!("Lepton {} {mc_version}", loader.display_name()),
        icon: Some("lepton".to_string()),
        minecraft_version: mc_version.to_string(),
        loader,
        loader_version: None,
        game_dir: game_dir.display().to_string(),
        mods,
        last_played: None,
        total_playtime: 0,
        max_heap_mb_override: None,
        allow_shaders: false,
    }
}

/// Creates and persists a new Prism-style instance with a unique directory ID.
pub fn create_instance(
    paths: &LeptonPaths,
    name: &str,
    mc_version: &str,
    loader: ModLoader,
    icon: Option<String>,
    include_optimization_stack: bool,
) -> Result<InstanceConfig> {
    paths.ensure_dirs()?;
    let base_id = slugify_instance_id(name);
    let mut id = base_id.clone();
    let mut suffix = 2u32;
    while paths.instance_dir(&id).join("instance.json").exists() {
        id = format!("{base_id}-{suffix}");
        suffix += 1;
    }

    let game_dir = paths.instance_dir(&id).join(".minecraft");
    let mods = if include_optimization_stack && loader != ModLoader::Vanilla {
        curated_stack_for_loader(loader)
            .into_iter()
            .map(|(slug, purpose)| ResolvedMod::pending(slug, purpose))
            .collect()
    } else {
        Vec::new()
    };

    let inst = InstanceConfig {
        id,
        name: name.trim().to_string(),
        icon: icon.or_else(|| Some("lepton".to_string())),
        minecraft_version: mc_version.trim().to_string(),
        loader,
        loader_version: None,
        game_dir: game_dir.display().to_string(),
        mods,
        last_played: None,
        total_playtime: 0,
        max_heap_mb_override: None,
        allow_shaders: false,
    };
    save_instance(paths, &inst)?;
    Ok(inst)
}

/// Lists all persisted instances under `<data_dir>/instances/*/instance.json`.
pub fn list_instances(paths: &LeptonPaths) -> Result<Vec<InstanceConfig>> {
    paths.ensure_dirs()?;
    let mut instances = Vec::new();
    for entry in fs::read_dir(&paths.instances_dir)? {
        let entry = entry?;
        let meta_path = entry.path().join("instance.json");
        if !meta_path.exists() {
            continue;
        }
        if let Ok(raw) = fs::read_to_string(&meta_path) {
            if let Ok(inst) = serde_json::from_str::<InstanceConfig>(&raw) {
                instances.push(inst);
            }
        }
    }
    instances.sort_by(|a, b| {
        b.last_played
            .unwrap_or(0)
            .cmp(&a.last_played.unwrap_or(0))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    Ok(instances)
}

/// Deletes an instance folder and all instance-local files.
pub fn delete_instance(paths: &LeptonPaths, instance_id: &str) -> Result<()> {
    let dir = paths.instance_dir(instance_id);
    if dir.exists() {
        fs::remove_dir_all(dir)?;
    }
    Ok(())
}

/// Records the current Unix timestamp as `last_played` and persists `instance.json`.
pub fn touch_last_played(paths: &LeptonPaths, instance: &mut InstanceConfig) -> Result<()> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    instance.last_played = Some(now);
    save_instance(paths, instance)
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
    let existing = list_instances(paths)?;
    if let Some(first) = existing.into_iter().next() {
        return Ok(first);
    }
    let ver = if mc_version.trim().is_empty() {
        DEFAULT_MC_VERSION
    } else {
        mc_version.trim()
    };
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

/// Executes the full Milestone 2/3 boot preparation pipeline for Fabric, Legacy Fabric, or Vanilla.
pub async fn prepare_full_boot_spec<F>(
    http: &Client,
    paths: &LeptonPaths,
    instance: &mut InstanceConfig,
    session: &AccountSession,
    global_ram_mb: Option<u64>,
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
            "Java executable '{java_exec}' could not be executed. Install Java or set a custom Java path in Settings -> Danger Zone."
        ))
    })?;

    let mem = detect_system_memory();
    let jvm = build_jvm_settings_with_overrides(
        danger_zone,
        global_ram_mb,
        instance.max_heap_mb_override,
        java_major,
        mem.total_mb,
    )?;

    let os_name = current_mojang_os_name();
    let os_arch = current_mojang_os_arch();
    let mojang = MojangClient::new(http.clone());
    let fabric = FabricClient::new(http.clone());
    let modrinth = ModrinthClient::new(http.clone());

    // 1. Mojang version JSON
    stage_cb(BootStage::ResolvingManifest);
    let vanilla_version = mojang
        .fetch_and_cache_version_json(paths, &instance.minecraft_version)
        .await?;

    // 2. Optional Fabric / Legacy Fabric loader profile JSON
    let loader_profile = if instance.loader == ModLoader::Vanilla {
        None
    } else {
        stage_cb(BootStage::ResolvingLoader(instance.loader));
        let loader_version = match instance.loader_version.clone() {
            Some(v) if !v.trim().is_empty() => v,
            _ => {
                let latest = fabric
                    .resolve_latest_stable_for(&instance.minecraft_version, instance.loader)
                    .await?;
                instance.loader_version = Some(latest.version.clone());
                save_instance(paths, instance)?;
                latest.version
            }
        };
        let profile = fabric
            .fetch_and_cache_profile_for(
                paths,
                &instance.minecraft_version,
                &loader_version,
                instance.loader,
            )
            .await?;
        Some(profile)
    };

    // 3. Vanilla client JAR
    stage_cb(BootStage::DownloadingClientJar);
    let client_jar = mojang.ensure_client_jar(paths, &vanilla_version).await?;

    // 4. Merged libraries (Fabric / Legacy Fabric overrides vanilla by group:artifact)
    let merged_libs = if let Some(ref profile) = loader_profile {
        merge_and_dedup_libraries_for(
            &vanilla_version.libraries,
            &profile.libraries,
            os_name,
            os_arch,
            instance.loader,
        )
    } else {
        vanilla_version
            .libraries
            .iter()
            .flat_map(|l| resolve_vanilla_library_entries(l, os_name, os_arch))
            .collect()
    };

    let lib_cb = std::sync::Arc::clone(&stage_cb);
    let downloaded_libs = mojang
        .download_libraries(paths, &merged_libs, move |done, total| {
            lib_cb(BootStage::DownloadingLibraries { done, total });
        })
        .await?;

    // 5. Extract native libraries
    stage_cb(BootStage::ExtractingNatives);
    let natives_dir = paths.natives_dir(&instance.minecraft_version);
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

    // 7. Curated optimization stack sync (only when enabled on Fabric / Legacy Fabric instances)
    if instance.loader != ModLoader::Vanilla && !instance.mods.is_empty() {
        stage_cb(BootStage::SyncingMods);
        let game_dir = Path::new(&instance.game_dir);
        let synced_mods = modrinth
            .sync_curated_stack_for(paths, game_dir, &instance.minecraft_version, instance.loader)
            .await;
        instance.mods = synced_mods;
        save_instance(paths, instance)?;
    }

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

    let version_name = loader_profile
        .as_ref()
        .map(|p| p.id.clone())
        .unwrap_or_else(|| vanilla_version.id.clone());
    let main_class = loader_profile
        .as_ref()
        .map(|p| p.main_class.clone())
        .unwrap_or_else(|| vanilla_version.main_class.clone());
    let legacy_game_args = loader_profile
        .as_ref()
        .and_then(|p| p.minecraft_arguments.as_deref())
        .or(vanilla_version.minecraft_arguments.as_deref());

    let mut vars: HashMap<&str, String> = HashMap::new();
    vars.insert("auth_player_name", session.username.clone());
    vars.insert("version_name", version_name);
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

    let (mut jvm_args, game_args) = assemble_launch_arguments(
        &jvm.args,
        vanilla_version.arguments.as_ref(),
        loader_profile.as_ref().and_then(|p| p.arguments.as_ref()),
        legacy_game_args,
        os_name,
        os_arch,
        &vars,
    );

    // Permanently inject built-in `lepton-ui.jar` outside `<instance>/mods/` via -Dfabric.addMods.
    if should_inject_lepton_ui(instance.loader, &instance.minecraft_version) {
        let ui_jar = ensure_lepton_ui_jar(paths)?;
        append_fabric_add_mods(&mut jvm_args, &ui_jar);
    }

    touch_last_played(paths, instance)?;
    stage_cb(BootStage::LaunchingDaemon);

    Ok(LaunchSpec {
        instance_id: instance.id.clone(),
        instance_name: instance.name.clone(),
        mc_version: instance.minecraft_version.clone(),
        loader: instance.loader,
        fabric_loader_version: instance.loader_version.clone(),
        game_dir: instance.game_dir.clone(),
        logs_dir: paths.logs_dir.display().to_string(),
        java_executable: jvm.java_executable,
        jvm_args,
        main_class,
        game_args,
        player_name: session.username.clone(),
        player_uuid: session.uuid,
        auth_mode: session.mode,
        discord_rpc_enabled: false,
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
    let jvm = build_jvm_settings_with_overrides(
        danger_zone,
        None,
        instance.max_heap_mb_override,
        java_major,
        mem.total_mb,
    )?;

    let main_class = match instance.loader {
        ModLoader::Vanilla => "net.minecraft.client.main.Main".to_string(),
        ModLoader::Fabric | ModLoader::LegacyFabric => {
            "net.fabricmc.loader.impl.launch.knot.KnotClient".to_string()
        }
    };

    let version_tag = instance
        .loader_version
        .as_ref()
        .map(|l| format!("fabric-loader-{l}-{}", instance.minecraft_version))
        .unwrap_or_else(|| instance.minecraft_version.clone());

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

    let mut jvm_args = jvm.args;
    if should_inject_lepton_ui(instance.loader, &instance.minecraft_version) {
        if let Ok(ui_jar) = ensure_lepton_ui_jar(paths) {
            append_fabric_add_mods(&mut jvm_args, &ui_jar);
        }
    }

    Ok(LaunchSpec {
        instance_id: instance.id.clone(),
        instance_name: instance.name.clone(),
        mc_version: instance.minecraft_version.clone(),
        loader: instance.loader,
        fabric_loader_version: instance.loader_version.clone(),
        game_dir: instance.game_dir.clone(),
        logs_dir: paths.logs_dir.display().to_string(),
        java_executable: jvm.java_executable,
        jvm_args,
        main_class,
        game_args,
        player_name: session.username.clone(),
        player_uuid: session.uuid,
        auth_mode: session.mode,
        discord_rpc_enabled: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn instance_json_persists_prism_fields_and_loads_legacy_aliases() {
        let root = std::env::temp_dir().join(format!(
            "lepton-inst-test-{}",
            uuid::Uuid::new_v4().simple()
        ));
        let paths = LeptonPaths::from_roots(
            root.join("config"),
            root.join("data"),
            root.join("cache"),
        );

        let created = create_instance(
            &paths,
            "Hypixel 1.8.9",
            "1.8.9",
            ModLoader::LegacyFabric,
            Some("lightning".to_string()),
            true,
        )
        .unwrap();
        assert_eq!(created.id, "hypixel-1-8-9");
        assert_eq!(created.loader, ModLoader::LegacyFabric);

        let loaded = list_instances(&paths).unwrap();
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].name, "Hypixel 1.8.9");
        assert_eq!(loaded[0].minecraft_version, "1.8.9");
        assert_eq!(loaded[0].icon.as_deref(), Some("lightning"));

        // Verify backwards compatibility with Milestone 1/2 `mc_version` / `fabric_loader_version`.
        let legacy_json = r#"{
            "id": "fabric-1.21.4",
            "name": "Legacy Schema",
            "mc_version": "1.21.4",
            "fabric_loader_version": "0.16.9",
            "game_dir": "C:/game",
            "mods": []
        }"#;
        let parsed: InstanceConfig = serde_json::from_str(legacy_json).unwrap();
        assert_eq!(parsed.minecraft_version, "1.21.4");
        assert_eq!(parsed.loader_version.as_deref(), Some("0.16.9"));
        assert_eq!(parsed.loader, ModLoader::Fabric);

        delete_instance(&paths, &created.id).unwrap();
        assert!(list_instances(&paths).unwrap().is_empty());

        let _ = fs::remove_dir_all(&root);
    }
}
