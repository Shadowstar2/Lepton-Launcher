use lepton_abi::{
    DangerZoneConfig, GcProfile, JvmSettings, JvmValidationReport, LauncherConfig, LeptonError,
    Result, SystemMemoryInfo, TOTAL_MEMORY_BUDGET_MB,
};
use std::collections::HashMap;
use std::process::Command;
use sysinfo::System;

use crate::mojang::{evaluate_rules, ArgumentItem, ArgumentValue, MojangArguments};

/// Default max heap (MB) tuned for lightweight play with headroom for modern Fabric.
/// Users can freely adjust allocation from 512–16384 MB (no hard cap).
pub const SAFE_LOW_RAM_MAX_HEAP_MB: u64 = 1536;
pub const SAFE_LOW_RAM_MIN_HEAP_MB: u64 = 256;

/// UI RAM slider bounds and increment step (MB).
pub const RAM_SLIDER_MIN_MB: u64 = 512;
pub const RAM_SLIDER_MAX_MB: u64 = 16384;
pub const RAM_SLIDER_STEP_MB: u64 = 256;

/// Brand string passed via `-Dminecraft.launcher.brand`.
pub const LAUNCHER_BRAND: &str = "Lepton Launcher";

/// Queries total and available physical RAM via `sysinfo`.
pub fn detect_system_memory() -> SystemMemoryInfo {
    let mut sys = System::new();
    sys.refresh_memory();
    let total_mb = sys.total_memory() / (1024 * 1024);
    let available_mb = sys.available_memory() / (1024 * 1024);
    SystemMemoryInfo {
        total_mb: total_mb.max(512),
        available_mb,
    }
}

/// Calculates a balanced default `(min_heap_mb, max_heap_mb)` defaulting to `1536 MB` (1.5 GB)
/// on systems with `>= 4 GB` RAM, scaling down in 256 MB steps on very low-RAM machines.
pub fn recommended_heap_mb(total_ram_mb: u64) -> (u64, u64) {
    let half_mb = ((total_ram_mb as f64) * 0.5).floor() as u64;
    let stepped = (half_mb / RAM_SLIDER_STEP_MB) * RAM_SLIDER_STEP_MB;
    let max_mb = stepped.clamp(RAM_SLIDER_MIN_MB, SAFE_LOW_RAM_MAX_HEAP_MB);
    let min_mb = (max_mb / 2).clamp(SAFE_LOW_RAM_MIN_HEAP_MB, max_mb);
    (min_mb, max_mb)
}

/// Probes the major Java version (e.g., 17, 21, 22) for a given `java` executable.
pub fn probe_java_version(java_executable: &str) -> Option<u32> {
    let output = Command::new(java_executable).arg("-version").output().ok()?;
    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    parse_java_major_version(&combined)
}

pub fn parse_java_major_version(output: &str) -> Option<u32> {
    // Matches `version "21.0.5"` or `version "1.8.0_421"`
    let start = output.find("version \"")? + "version \"".len();
    let rest = &output[start..];
    let end = rest.find('"')?;
    let ver = &rest[..end];
    let mut parts = ver.split('.');
    let first: u32 = parts.next()?.parse().ok()?;
    if first == 1 {
        parts.next()?.parse().ok()
    } else {
        Some(first)
    }
}

/// Resolves the active Java executable, preferring an acknowledged Danger Zone override.
pub fn resolve_java_executable(danger_zone: &DangerZoneConfig) -> String {
    if danger_zone.acknowledged && !danger_zone.custom_java_path.trim().is_empty() {
        return danger_zone.custom_java_path.trim().to_string();
    }
    if let Ok(java_home) = std::env::var("JAVA_HOME") {
        let bin = if cfg!(windows) {
            format!("{java_home}\\bin\\java.exe")
        } else {
            format!("{java_home}/bin/java")
        };
        if std::path::Path::new(&bin).exists() {
            return bin;
        }
    }
    "java".to_string()
}

/// Validates JVM overrides configured inside the guardrailed Danger Zone.
pub fn validate_danger_zone(
    danger_zone: &DangerZoneConfig,
    total_ram_mb: u64,
) -> JvmValidationReport {
    let mut report = JvmValidationReport::default();
    let (default_min, default_max) = recommended_heap_mb(total_ram_mb);

    let effective_min = if danger_zone.acknowledged {
        danger_zone.min_heap_mb_override.unwrap_or(default_min)
    } else {
        default_min
    };
    let effective_max = if danger_zone.acknowledged {
        danger_zone.max_heap_mb_override.unwrap_or(default_max)
    } else {
        default_max
    };

    if effective_max < 128 {
        report.errors.push(
            "Max heap (-Xmx) must be at least 128 MB to start the Minecraft JVM.".to_string(),
        );
    }
    if effective_min > effective_max {
        report.errors.push(format!(
            "Min heap (-Xms {effective_min} MB) cannot exceed Max heap (-Xmx {effective_max} MB)."
        ));
    }

    let seventy_five_pct = ((total_ram_mb as f64) * 0.75).floor() as u64;
    if effective_max > seventy_five_pct {
        report.warnings.push(format!(
            "Max heap ({effective_max} MB) exceeds 75% of system RAM ({total_ram_mb} MB). Risk of OS swapping or OOM kills."
        ));
    }
    if effective_max > SAFE_LOW_RAM_MAX_HEAP_MB {
        report.warnings.push(format!(
            "Max heap ({effective_max} MB) plus native/Metaspace overhead will likely exceed Lepton's {TOTAL_MEMORY_BUDGET_MB} MB total memory target."
        ));
    }

    if danger_zone.acknowledged && danger_zone.disable_safety_flags {
        report.warnings.push(
            "Curated low-RAM GC and safety JVM flags are disabled. Expect higher peak RSS or stutter.".to_string(),
        );
    }

    if danger_zone.acknowledged {
        let lower = danger_zone.custom_jvm_flags.to_ascii_lowercase();
        if lower.contains("-xmx") || lower.contains("-xms") {
            report.warnings.push(
                "Custom JVM flags include -Xmx/-Xms directly; prefer the dedicated heap fields to avoid conflicting flags.".to_string(),
            );
        }
        if !danger_zone.custom_java_path.trim().is_empty()
            && !std::path::Path::new(danger_zone.custom_java_path.trim()).exists()
        {
            report.warnings.push(format!(
                "Custom Java executable path does not currently exist on disk: {}",
                danger_zone.custom_java_path.trim()
            ));
        }
    }

    report
}

/// Identifies which setting layer supplied the effective JVM heap allocation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeapSource {
    DangerZoneOverride,
    InstanceOverride,
    GlobalSlider,
    Default,
}

impl HeapSource {
    pub fn label(self) -> &'static str {
        match self {
            HeapSource::DangerZoneOverride => "override",
            HeapSource::InstanceOverride => "instance override",
            HeapSource::GlobalSlider => "global slider",
            HeapSource::Default => "default",
        }
    }
}

/// Single-source-of-truth effective heap resolution shared by UI labels and JVM launch args.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EffectiveHeap {
    pub min_mb: u64,
    pub max_mb: u64,
    pub source: HeapSource,
}

/// Applies a Global RAM slider change immediately, clearing stale Danger Zone heap overrides
/// so the slider always takes effect without requiring users to uncheck Danger Zone.
/// Returns the derived `(min_mb, max_mb)` for keeping UI text fields in sync.
pub fn apply_global_ram_slider(config: &mut LauncherConfig, new_max_mb: u64) -> (u64, u64) {
    let clamped_max = new_max_mb.clamp(RAM_SLIDER_MIN_MB, RAM_SLIDER_MAX_MB);
    let derived_min = (clamped_max / 2).clamp(SAFE_LOW_RAM_MIN_HEAP_MB, clamped_max);
    config.global_ram_mb = Some(clamped_max);
    config.danger_zone.min_heap_mb_override = None;
    config.danger_zone.max_heap_mb_override = None;
    (derived_min, clamped_max)
}

/// Resets the Global RAM slider and clears Danger Zone heap overrides back to auto defaults.
/// Returns the recommended `(min_mb, max_mb)`.
pub fn reset_global_ram_to_default(config: &mut LauncherConfig, total_ram_mb: u64) -> (u64, u64) {
    config.global_ram_mb = None;
    config.danger_zone.min_heap_mb_override = None;
    config.danger_zone.max_heap_mb_override = None;
    recommended_heap_mb(total_ram_mb)
}

/// Resolves effective `(min_mb, max_mb)` and the active source with precedence:
/// Danger Zone override > Per-instance slider > Global slider > auto default.
/// Never clamps user-chosen heap sizes to 1024 MB.
pub fn resolve_effective_heap(
    global_ram_mb: Option<u64>,
    instance_ram_mb: Option<u64>,
    danger_zone: &DangerZoneConfig,
    total_ram_mb: u64,
) -> EffectiveHeap {
    let (default_min, default_max) = recommended_heap_mb(total_ram_mb);
    let (max_mb, source) = if danger_zone.acknowledged && danger_zone.max_heap_mb_override.is_some()
    {
        (
            danger_zone.max_heap_mb_override.unwrap_or(default_max),
            HeapSource::DangerZoneOverride,
        )
    } else if let Some(inst_mb) = instance_ram_mb {
        (inst_mb, HeapSource::InstanceOverride)
    } else if let Some(glob_mb) = global_ram_mb {
        (glob_mb, HeapSource::GlobalSlider)
    } else {
        (default_max, HeapSource::Default)
    };

    let min_mb = if danger_zone.acknowledged && danger_zone.min_heap_mb_override.is_some() {
        danger_zone.min_heap_mb_override.unwrap_or(default_min)
    } else {
        (max_mb / 2).clamp(SAFE_LOW_RAM_MIN_HEAP_MB, max_mb)
    };

    EffectiveHeap {
        min_mb,
        max_mb,
        source,
    }
}

/// Resolves effective `(min_heap_mb, max_heap_mb)` with precedence:
/// Danger Zone override > Per-instance slider > Global slider > soft `< 1 GB` default.
/// Never clamps user-chosen heap sizes to 1024 MB.
pub fn resolve_effective_heap_mb(
    global_ram_mb: Option<u64>,
    instance_ram_mb: Option<u64>,
    danger_zone: &DangerZoneConfig,
    total_ram_mb: u64,
) -> (u64, u64) {
    let eff = resolve_effective_heap(global_ram_mb, instance_ram_mb, danger_zone, total_ram_mb);
    (eff.min_mb, eff.max_mb)
}

/// Returns non-blocking advisory warnings for a chosen max heap size (MB).
pub fn ram_advisory_warnings(
    max_heap_mb: u64,
    total_ram_mb: u64,
    has_shaders: bool,
) -> Vec<String> {
    let mut warnings = Vec::new();
    if has_shaders && max_heap_mb < 2048 {
        warnings.push(
            "Shaderpacks are installed — allocating 2048–4096 MB is recommended for smoother shader performance."
                .to_string(),
        );
    }
    let seventy_five_pct = ((total_ram_mb as f64) * 0.75).floor() as u64;
    if max_heap_mb > seventy_five_pct {
        warnings.push(format!(
            "Allocated RAM ({max_heap_mb} MB) exceeds 75% of system RAM ({total_ram_mb} MB). This may cause swapping or slowdown."
        ));
    }
    warnings
}

/// Builds tuned JVM arguments for the detected Java version and active Danger Zone settings.
pub fn build_jvm_settings(
    danger_zone: &DangerZoneConfig,
    java_major_version: u32,
    total_ram_mb: u64,
) -> Result<JvmSettings> {
    build_jvm_settings_with_overrides(danger_zone, None, None, java_major_version, total_ram_mb)
}

/// Builds tuned JVM arguments respecting optional global and per-instance RAM sliders
/// with no hard 1024 MB cap.
pub fn build_jvm_settings_with_overrides(
    danger_zone: &DangerZoneConfig,
    global_ram_mb: Option<u64>,
    instance_ram_mb: Option<u64>,
    java_major_version: u32,
    total_ram_mb: u64,
) -> Result<JvmSettings> {
    let (min_heap_mb, max_heap_mb) =
        resolve_effective_heap_mb(global_ram_mb, instance_ram_mb, danger_zone, total_ram_mb);

    if max_heap_mb < 128 {
        return Err(LeptonError::InvalidJvmConfig(
            "Max heap (-Xmx) must be at least 128 MB to start the Minecraft JVM.".to_string(),
        ));
    }
    if min_heap_mb > max_heap_mb {
        return Err(LeptonError::InvalidJvmConfig(format!(
            "Min heap (-Xms {min_heap_mb} MB) cannot exceed Max heap (-Xmx {max_heap_mb} MB)."
        )));
    }

    let mut args = vec![
        format!("-Xms{min_heap_mb}M"),
        format!("-Xmx{max_heap_mb}M"),
    ];

    let gc_profile = if danger_zone.acknowledged && danger_zone.disable_safety_flags {
        GcProfile::Custom
    } else if java_major_version >= 21 && max_heap_mb >= 2048 {
        args.extend([
            "-XX:+UseZGC".to_string(),
            "-XX:+ZGenerational".to_string(),
            "-XX:+UnlockExperimentalVMOptions".to_string(),
            "-XX:+DisableExplicitGC".to_string(),
        ]);
        GcProfile::Zgc
    } else {
        // Compact G1GC tuning suited for < 1 GB total memory footprints.
        args.extend([
            "-XX:+UseG1GC".to_string(),
            "-XX:+ParallelRefProcEnabled".to_string(),
            "-XX:MaxGCPauseMillis=50".to_string(),
            "-XX:+UnlockExperimentalVMOptions".to_string(),
            "-XX:+DisableExplicitGC".to_string(),
            "-XX:G1HeapRegionSize=4M".to_string(),
            "-XX:G1ReservePercent=15".to_string(),
            "-XX:InitiatingHeapOccupancyPercent=20".to_string(),
            "-XX:MaxMetaspaceSize=160M".to_string(),
        ]);
        GcProfile::LowRamG1
    };

    if danger_zone.acknowledged && !danger_zone.custom_jvm_flags.trim().is_empty() {
        for flag in danger_zone.custom_jvm_flags.split_whitespace() {
            args.push(flag.to_string());
        }
    }

    let java_executable = resolve_java_executable(danger_zone);
    Ok(JvmSettings {
        java_executable,
        java_major_version,
        min_heap_mb,
        max_heap_mb,
        gc_profile,
        args,
    })
}

/// Replaces Mojang `${placeholder}` tokens in a JVM or game argument string.
pub fn substitute_template(template: &str, vars: &HashMap<&str, String>) -> String {
    let mut out = template.to_string();
    for (key, value) in vars {
        let token = format!("${{{key}}}");
        if out.contains(&token) {
            out = out.replace(&token, value);
        }
    }
    out
}

/// Evaluates conditional Mojang argument entries and expands `${placeholder}` tokens.
pub fn expand_argument_items(
    items: &[ArgumentItem],
    os_name: &str,
    os_arch: &str,
    vars: &HashMap<&str, String>,
) -> Vec<String> {
    let mut out = Vec::new();
    for item in items {
        match item {
            ArgumentItem::Simple(s) => out.push(substitute_template(s, vars)),
            ArgumentItem::Conditional { rules, value } => {
                if evaluate_rules(rules, os_name, os_arch) {
                    match value {
                        ArgumentValue::Single(s) => out.push(substitute_template(s, vars)),
                        ArgumentValue::Multiple(list) => {
                            for s in list {
                                out.push(substitute_template(s, vars));
                            }
                        }
                    }
                }
            }
        }
    }
    out
}

/// Assembles full JVM arguments and game arguments for a Minecraft + Fabric launch.
#[allow(clippy::too_many_arguments)]
pub fn assemble_launch_arguments(
    base_jvm_args: &[String],
    vanilla_args: Option<&MojangArguments>,
    fabric_args: Option<&MojangArguments>,
    legacy_game_args: Option<&str>,
    os_name: &str,
    os_arch: &str,
    vars: &HashMap<&str, String>,
) -> (Vec<String>, Vec<String>) {
    let mut jvm_args = base_jvm_args.to_vec();

    // Include Fabric & vanilla JVM args when present, avoiding duplicate -cp / library.path / brand flags.
    let mut extra_jvm = Vec::new();
    if let Some(va) = vanilla_args {
        extra_jvm.extend(expand_argument_items(&va.jvm, os_name, os_arch, vars));
    }
    if let Some(fa) = fabric_args {
        extra_jvm.extend(expand_argument_items(&fa.jvm, os_name, os_arch, vars));
    }

    let mut has_library_path = false;
    let mut has_brand = false;
    let mut has_version = false;
    let mut has_cp = false;

    for arg in extra_jvm {
        if arg.starts_with("-Djava.library.path=") {
            has_library_path = true;
        } else if arg.starts_with("-Dminecraft.launcher.brand=") {
            has_brand = true;
        } else if arg.starts_with("-Dminecraft.launcher.version=") {
            has_version = true;
        } else if arg == "-cp" {
            has_cp = true;
        }
        jvm_args.push(arg);
    }

    if !has_library_path {
        if let Some(natives) = vars.get("natives_directory") {
            jvm_args.push(format!("-Djava.library.path={natives}"));
        }
    }
    if !has_brand {
        jvm_args.push(format!("-Dminecraft.launcher.brand={LAUNCHER_BRAND}"));
    }
    if !has_version {
        jvm_args.push(format!(
            "-Dminecraft.launcher.version={}",
            env!("CARGO_PKG_VERSION")
        ));
    }
    if !has_cp {
        if let Some(cp) = vars.get("classpath") {
            jvm_args.push("-cp".to_string());
            jvm_args.push(cp.clone());
        }
    }

    let mut game_args = Vec::new();
    if let Some(va) = vanilla_args {
        if !va.game.is_empty() {
            game_args.extend(expand_argument_items(&va.game, os_name, os_arch, vars));
        }
    }
    if game_args.is_empty() {
        if let Some(legacy) = legacy_game_args {
            for token in legacy.split_whitespace() {
                game_args.push(substitute_template(token, vars));
            }
        } else {
            // Safe fallback when version JSON omits explicit arguments.
            let default_flags = [
                ("--username", "auth_player_name"),
                ("--version", "version_name"),
                ("--gameDir", "game_directory"),
                ("--assetsDir", "assets_root"),
                ("--assetIndex", "assets_index_name"),
                ("--uuid", "auth_uuid"),
                ("--accessToken", "auth_access_token"),
                ("--userType", "user_type"),
                ("--versionType", "version_type"),
            ];
            for (flag, key) in default_flags {
                if let Some(val) = vars.get(key) {
                    game_args.push(flag.to_string());
                    game_args.push(val.clone());
                }
            }
        }
    }
    if let Some(fa) = fabric_args {
        game_args.extend(expand_argument_items(&fa.game, os_name, os_arch, vars));
    }

    (jvm_args, game_args)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mojang::{MojangRule, OsRule};

    #[test]
    fn parses_modern_and_legacy_java_versions() {
        assert_eq!(parse_java_major_version("openjdk version \"21.0.5\" 2024-10-15"), Some(21));
        assert_eq!(parse_java_major_version("java version \"1.8.0_401\""), Some(8));
        assert_eq!(parse_java_major_version("openjdk version \"17.0.12\""), Some(17));
    }

    #[test]
    fn validation_rejects_min_exceeding_max() {
        let dz = DangerZoneConfig {
            acknowledged: true,
            min_heap_mb_override: Some(1024),
            max_heap_mb_override: Some(512),
            ..Default::default()
        };
        let report = validate_danger_zone(&dz, 8192);
        assert!(!report.is_valid());
    }

    #[test]
    fn validation_warns_above_75_percent_ram() {
        let dz = DangerZoneConfig {
            acknowledged: true,
            min_heap_mb_override: Some(512),
            max_heap_mb_override: Some(3500),
            ..Default::default()
        };
        let report = validate_danger_zone(&dz, 4096);
        assert!(report.is_valid());
        assert!(report.warnings.iter().any(|w| w.contains("75%")));
    }

    #[test]
    fn safe_defaults_select_low_ram_g1_at_1536_mb() {
        let dz = DangerZoneConfig::default();
        let settings = build_jvm_settings(&dz, 21, 8192).unwrap();
        assert_eq!(settings.max_heap_mb, 1536);
        assert_eq!(settings.min_heap_mb, 768);
        assert_eq!(settings.gc_profile, GcProfile::LowRamG1);
        assert!(settings.args.iter().any(|a| a == "-XX:+UseG1GC"));
        assert_eq!(recommended_heap_mb(2048), (512, 1024));
    }

    #[test]
    fn ram_sliders_have_no_1024_mb_hard_cap_and_respect_precedence() {
        let dz = DangerZoneConfig::default();

        // Global slider above 1024 MB works without Danger Zone unlock.
        let s_global =
            build_jvm_settings_with_overrides(&dz, Some(4096), None, 21, 16384).unwrap();
        assert_eq!(s_global.max_heap_mb, 4096);
        assert!(s_global.args.contains(&"-Xmx4096M".to_string()));
        assert_eq!(s_global.gc_profile, GcProfile::Zgc);

        // Per-instance override beats global slider, including 16384 MB.
        let s_inst =
            build_jvm_settings_with_overrides(&dz, Some(4096), Some(16384), 21, 32768).unwrap();
        assert_eq!(s_inst.max_heap_mb, 16384);
        assert!(s_inst.args.contains(&"-Xmx16384M".to_string()));

        // Acknowledged Danger Zone override beats both.
        let dz_override = DangerZoneConfig {
            acknowledged: true,
            max_heap_mb_override: Some(6144),
            ..Default::default()
        };
        let s_dz =
            build_jvm_settings_with_overrides(&dz_override, Some(4096), Some(2048), 21, 16384)
                .unwrap();
        assert_eq!(s_dz.max_heap_mb, 6144);
    }

    #[test]
    fn slider_sync_clears_stale_overrides_and_reset_restores_defaults() {
        let mut cfg = LauncherConfig::default();
        cfg.danger_zone.acknowledged = true;
        cfg.danger_zone.min_heap_mb_override = Some(512);
        cfg.danger_zone.max_heap_mb_override = Some(1536);

        // Moving the global slider takes immediate effect even while Danger Zone is acknowledged.
        let (min_mb, max_mb) = apply_global_ram_slider(&mut cfg, 4096);
        assert_eq!((min_mb, max_mb), (2048, 4096));
        assert_eq!(cfg.global_ram_mb, Some(4096));
        assert_eq!(cfg.danger_zone.min_heap_mb_override, None);
        assert_eq!(cfg.danger_zone.max_heap_mb_override, None);
        let eff = resolve_effective_heap(cfg.global_ram_mb, None, &cfg.danger_zone, 16384);
        assert_eq!(eff.min_mb, 2048);
        assert_eq!(eff.max_mb, 4096);
        assert_eq!(eff.source, HeapSource::GlobalSlider);

        // Explicit Danger Zone override entered after slider move takes precedence.
        cfg.danger_zone.max_heap_mb_override = Some(6144);
        let eff_ov = resolve_effective_heap(cfg.global_ram_mb, None, &cfg.danger_zone, 16384);
        assert_eq!(eff_ov.max_mb, 6144);
        assert_eq!(eff_ov.source, HeapSource::DangerZoneOverride);

        // Reset restores defaults and clears both slider and overrides.
        let (rec_min, rec_max) = reset_global_ram_to_default(&mut cfg, 16384);
        assert_eq!((rec_min, rec_max), (768, 1536));
        assert_eq!(cfg.global_ram_mb, None);
        assert_eq!(cfg.danger_zone.max_heap_mb_override, None);
        assert_eq!(cfg.danger_zone.min_heap_mb_override, None);
        let eff_def = resolve_effective_heap(cfg.global_ram_mb, None, &cfg.danger_zone, 16384);
        assert_eq!(eff_def.max_mb, 1536);
        assert_eq!(eff_def.source, HeapSource::Default);
    }

    #[test]
    fn advisory_warnings_flag_low_heap_with_shaders_and_near_system_ram() {
        let shader_warns = ram_advisory_warnings(768, 16384, true);
        assert!(shader_warns.iter().any(|w| w.contains("Shaderpacks")));

        let ram_warns = ram_advisory_warnings(7168, 8192, false);
        assert!(ram_warns.iter().any(|w| w.contains("75%")));

        assert!(ram_advisory_warnings(768, 16384, false).is_empty());
    }

    #[test]
    fn substitutes_mojang_launch_placeholders_and_rules() {
        let mut vars = HashMap::new();
        vars.insert("auth_player_name", "LeptonDev".to_string());
        vars.insert("version_name", "fabric-loader-0.16.9-1.21.4".to_string());
        vars.insert("game_directory", "C:\\game".to_string());
        vars.insert("assets_root", "C:\\assets".to_string());
        vars.insert("assets_index_name", "19".to_string());
        vars.insert("auth_uuid", "12345678".to_string());
        vars.insert("auth_access_token", "0".to_string());
        vars.insert("user_type", "legacy".to_string());
        vars.insert("version_type", "release".to_string());
        vars.insert("natives_directory", "C:\\natives".to_string());
        vars.insert("launcher_name", LAUNCHER_BRAND.to_string());
        vars.insert("launcher_version", "1.0.0".to_string());
        vars.insert("classpath", "a.jar;b.jar".to_string());

        let vanilla = MojangArguments {
            jvm: vec![
                ArgumentItem::Conditional {
                    rules: vec![MojangRule {
                        action: "allow".to_string(),
                        os: Some(OsRule {
                            name: Some("osx".to_string()),
                            arch: None,
                            version: None,
                        }),
                        features: None,
                    }],
                    value: ArgumentValue::Single("-XstartOnFirstThread".to_string()),
                },
                ArgumentItem::Simple("-Djava.library.path=${natives_directory}".to_string()),
                ArgumentItem::Simple("-Dminecraft.launcher.brand=${launcher_name}".to_string()),
                ArgumentItem::Simple("-Dminecraft.launcher.version=${launcher_version}".to_string()),
                ArgumentItem::Simple("-cp".to_string()),
                ArgumentItem::Simple("${classpath}".to_string()),
            ],
            game: vec![
                ArgumentItem::Simple("--username".to_string()),
                ArgumentItem::Simple("${auth_player_name}".to_string()),
                ArgumentItem::Simple("--accessToken".to_string()),
                ArgumentItem::Simple("${auth_access_token}".to_string()),
                ArgumentItem::Simple("--userType".to_string()),
                ArgumentItem::Simple("${user_type}".to_string()),
            ],
        };

        let (jvm_args, game_args) = assemble_launch_arguments(
            &["-Xms256M".to_string(), "-Xmx768M".to_string()],
            Some(&vanilla),
            None,
            None,
            "windows",
            "x86_64",
            &vars,
        );

        assert!(!jvm_args.contains(&"-XstartOnFirstThread".to_string()));
        assert!(jvm_args.contains(&"-Djava.library.path=C:\\natives".to_string()));
        assert!(jvm_args.contains(&format!("-Dminecraft.launcher.brand={LAUNCHER_BRAND}")));
        assert!(jvm_args.contains(&"a.jar;b.jar".to_string()));
        assert_eq!(
            game_args,
            vec!["--username", "LeptonDev", "--accessToken", "0", "--userType", "legacy"]
        );
    }

    #[test]
    fn expands_legacy_minecraft_arguments_for_1_8_9() {
        let mut vars = HashMap::new();
        vars.insert("auth_player_name", "LeptonDev".to_string());
        vars.insert("version_name", "legacy-fabric-loader-0.16.9-1.8.9".to_string());
        vars.insert("game_directory", "C:\\mc189".to_string());
        vars.insert("assets_root", "C:\\assets".to_string());
        vars.insert("assets_index_name", "1.8".to_string());
        vars.insert("auth_uuid", "abcdef".to_string());
        vars.insert("auth_access_token", "0".to_string());
        vars.insert("user_type", "legacy".to_string());
        vars.insert("version_type", "release".to_string());
        vars.insert("natives_directory", "C:\\natives189".to_string());
        vars.insert("classpath", "legacy.jar;1.8.9.jar".to_string());

        let legacy = "--username ${auth_player_name} --version ${version_name} --gameDir ${game_directory} --assetsDir ${assets_root} --assetIndex ${assets_index_name} --uuid ${auth_uuid} --accessToken ${auth_access_token} --userType ${user_type}";
        let (jvm_args, game_args) = assemble_launch_arguments(
            &["-Xmx512M".to_string()],
            None,
            None,
            Some(legacy),
            "windows",
            "x86_64",
            &vars,
        );

        assert!(jvm_args.contains(&"-Djava.library.path=C:\\natives189".to_string()));
        assert!(jvm_args.contains(&"legacy.jar;1.8.9.jar".to_string()));
        assert_eq!(
            game_args,
            vec![
                "--username",
                "LeptonDev",
                "--version",
                "legacy-fabric-loader-0.16.9-1.8.9",
                "--gameDir",
                "C:\\mc189",
                "--assetsDir",
                "C:\\assets",
                "--assetIndex",
                "1.8",
                "--uuid",
                "abcdef",
                "--accessToken",
                "0",
                "--userType",
                "legacy",
            ]
        );
    }
}
