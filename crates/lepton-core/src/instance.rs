use lepton_abi::{
    AccountSession, DangerZoneConfig, InstanceConfig, LaunchSpec, LauncherConfig, ResolvedMod,
    Result, CURATED_OPTIMIZATION_MOD_SLUGS, DEFAULT_MC_VERSION,
};
use std::fs;
use std::path::Path;

use crate::jvm::{build_jvm_settings, detect_system_memory, probe_java_version, resolve_java_executable};
use crate::paths::LeptonPaths;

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

pub fn load_or_create_default_instance(paths: &LeptonPaths, mc_version: &str) -> Result<InstanceConfig> {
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

/// Builds a `LaunchSpec` ready to be handed off to `lepton-daemon`.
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
        "--uuid".to_string(),
        session.uuid.simple().to_string(),
        "--accessToken".to_string(),
        session.access_token.clone(),
        "--userType".to_string(),
        match session.mode {
            lepton_abi::AuthMode::Microsoft => "msa".to_string(),
            lepton_abi::AuthMode::DeveloperOffline => "legacy".to_string(),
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
