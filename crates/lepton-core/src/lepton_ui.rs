//! Built-in, non-removable `lepton-ui` Fabric client mod embedding and launch injection.
//!
//! `lepton-ui.jar` is extracted into `<lepton_data>/runtime/lepton-ui.jar` (outside every
//! `<instance>/mods/` folder) and injected via `-Dfabric.addMods=...` on every modern
//! Fabric launch so it never appears in Installed Mods and cannot be toggled off or uninstalled.

use lepton_abi::{ModLoader, Result};
use std::fs;
use std::path::{Path, PathBuf};

use crate::paths::LeptonPaths;

/// Embedded compiled `lepton-ui` Fabric client mod JAR.
pub const EMBEDDED_LEPTON_UI_JAR: &[u8] = include_bytes!("../../../assets/lepton-ui.jar");

/// Returns `true` when `lepton-ui` should be permanently injected for this launch
/// (modern Fabric `>= 1.21`).
pub fn should_inject_lepton_ui(loader: ModLoader, mc_version: &str) -> bool {
    if loader != ModLoader::Fabric {
        return false;
    }
    let mut parts = mc_version.trim().split('.');
    let Some(major) = parts.next().and_then(|p| p.parse::<u32>().ok()) else {
        return false;
    };
    let minor = parts
        .next()
        .and_then(|p| {
            let digits: String = p.chars().take_while(|c| c.is_ascii_digit()).collect();
            digits.parse::<u32>().ok()
        })
        .unwrap_or(0);
    major > 1 || (major == 1 && minor >= 21)
}

/// Extracts and verifies the built-in `lepton-ui.jar` inside `<lepton_data>/runtime/`.
///
/// Prefers the embedded JAR bytes so launcher updates automatically refresh the runtime copy
/// without touching any instance's `mods/` directory.
pub fn ensure_lepton_ui_jar(paths: &LeptonPaths) -> Result<PathBuf> {
    let dest = paths.lepton_ui_jar_path();
    LeptonPaths::ensure_parent(&dest)?;

    let up_to_date = dest.exists()
        && fs::read(&dest)
            .ok()
            .is_some_and(|existing| existing == EMBEDDED_LEPTON_UI_JAR);

    if !up_to_date {
        fs::write(&dest, EMBEDDED_LEPTON_UI_JAR)?;
    }
    Ok(dest)
}

/// Injects `jar_path` into Fabric's `-Dfabric.addMods=...` JVM system property, merging cleanly
/// with existing entries if `-Dfabric.addMods=` is already present.
pub fn append_fabric_add_mods(jvm_args: &mut Vec<String>, jar_path: &Path) {
    let sep = if cfg!(windows) { ";" } else { ":" };
    let jar_str = jar_path.display().to_string();

    if let Some(existing) = jvm_args
        .iter_mut()
        .find(|arg| arg.starts_with("-Dfabric.addMods="))
    {
        let current = existing.trim_start_matches("-Dfabric.addMods=");
        let already_listed = current.split(sep).any(|p| p == jar_str);
        if !already_listed {
            if current.is_empty() {
                *existing = format!("-Dfabric.addMods={jar_str}");
            } else {
                *existing = format!("-Dfabric.addMods={current}{sep}{jar_str}");
            }
        }
    } else {
        jvm_args.push(format!("-Dfabric.addMods={jar_str}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn injects_and_merges_fabric_add_mods_flag() {
        let mut args = vec!["-Xmx1536M".to_string()];
        let jar = PathBuf::from("/lepton/runtime/lepton-ui.jar");
        append_fabric_add_mods(&mut args, &jar);
        assert_eq!(args.len(), 2);
        assert_eq!(args[1], "-Dfabric.addMods=/lepton/runtime/lepton-ui.jar");

        // Re-adding the same path is idempotent.
        append_fabric_add_mods(&mut args, &jar);
        assert_eq!(args[1], "-Dfabric.addMods=/lepton/runtime/lepton-ui.jar");

        // Merging with a pre-existing entry preserves both.
        let mut with_existing = vec!["-Dfabric.addMods=/extra/mod.jar".to_string()];
        append_fabric_add_mods(&mut with_existing, &jar);
        let sep = if cfg!(windows) { ";" } else { ":" };
        assert_eq!(
            with_existing[0],
            format!("-Dfabric.addMods=/extra/mod.jar{sep}/lepton/runtime/lepton-ui.jar")
        );
    }

    #[test]
    fn checks_modern_fabric_versions_for_lepton_ui_injection() {
        assert!(should_inject_lepton_ui(ModLoader::Fabric, "1.21.4"));
        assert!(should_inject_lepton_ui(ModLoader::Fabric, "1.21.11"));
        assert!(!should_inject_lepton_ui(ModLoader::Fabric, "1.20.4"));
        assert!(!should_inject_lepton_ui(ModLoader::LegacyFabric, "1.8.9"));
        assert!(!should_inject_lepton_ui(ModLoader::Vanilla, "1.21.4"));
    }

    #[test]
    fn extracts_lepton_ui_jar_outside_instance_mods_dir() {
        let root = std::env::temp_dir().join(format!(
            "lepton-ui-extract-{}",
            uuid::Uuid::new_v4().simple()
        ));
        let paths = LeptonPaths::from_roots(
            root.join("config"),
            root.join("data"),
            root.join("cache"),
        );
        let jar = ensure_lepton_ui_jar(&paths).unwrap();
        assert!(jar.exists());
        assert!(jar.starts_with(&paths.runtime_dir));
        assert!(!jar.starts_with(&paths.instances_dir));
        let _ = fs::remove_dir_all(&root);
    }
}
