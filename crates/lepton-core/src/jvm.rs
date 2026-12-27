use lepton_abi::{
    DangerZoneConfig, GcProfile, JvmSettings, JvmValidationReport, LeptonError, Result,
    SystemMemoryInfo, TOTAL_MEMORY_BUDGET_MB,
};
use std::process::Command;
use sysinfo::System;

/// Safe default max heap (MB) targeting < 1 GB total launcher + game RSS on low-end systems.
pub const SAFE_LOW_RAM_MAX_HEAP_MB: u64 = 768;
pub const SAFE_LOW_RAM_MIN_HEAP_MB: u64 = 256;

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

/// Calculates a conservative default `(min_heap_mb, max_heap_mb)` staying inside the
/// 1 GB total budget where feasible.
pub fn recommended_heap_mb(total_ram_mb: u64) -> (u64, u64) {
    let capped_max = ((total_ram_mb as f64) * 0.5).floor() as u64;
    let max_mb = capped_max.clamp(384, SAFE_LOW_RAM_MAX_HEAP_MB);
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

/// Builds tuned JVM arguments for the detected Java version and active Danger Zone settings.
pub fn build_jvm_settings(
    danger_zone: &DangerZoneConfig,
    java_major_version: u32,
    total_ram_mb: u64,
) -> Result<JvmSettings> {
    let validation = validate_danger_zone(danger_zone, total_ram_mb);
    if !validation.is_valid() {
        return Err(LeptonError::InvalidJvmConfig(validation.errors.join(" | ")));
    }

    let (default_min, default_max) = recommended_heap_mb(total_ram_mb);
    let min_heap_mb = if danger_zone.acknowledged {
        danger_zone.min_heap_mb_override.unwrap_or(default_min)
    } else {
        default_min
    };
    let max_heap_mb = if danger_zone.acknowledged {
        danger_zone.max_heap_mb_override.unwrap_or(default_max)
    } else {
        default_max
    };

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

#[cfg(test)]
mod tests {
    use super::*;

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
    fn safe_defaults_select_low_ram_g1_under_1gb() {
        let dz = DangerZoneConfig::default();
        let settings = build_jvm_settings(&dz, 21, 8192).unwrap();
        assert!(settings.max_heap_mb <= SAFE_LOW_RAM_MAX_HEAP_MB);
        assert_eq!(settings.gc_profile, GcProfile::LowRamG1);
        assert!(settings.args.iter().any(|a| a == "-XX:+UseG1GC"));
    }
}
