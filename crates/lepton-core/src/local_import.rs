use lepton_abi::{ContentKind, LeptonError, Result};
use std::fs;
use std::path::{Path, PathBuf};

/// Detailed outcome of importing one or more local files into an instance folder.
#[derive(Debug, Clone, Default)]
pub struct LocalImportSummary {
    pub imported: Vec<String>,
    pub skipped_duplicates: Vec<String>,
    pub rejected: Vec<String>,
}

/// Copies valid local `.jar` / `.zip` files into the instance's corresponding folder
/// (`mods/`, `shaderpacks/`, or `resourcepacks/`), creating it if missing.
///
/// Rejects unsupported extensions with a clear [`LeptonError::Modrinth`] message.
pub fn import_local_content(
    game_dir: &Path,
    kind: ContentKind,
    src_paths: &[PathBuf],
) -> Result<Vec<String>> {
    let summary = import_local_content_detailed(game_dir, kind, src_paths, false)?;
    if !summary.rejected.is_empty() && summary.imported.is_empty() {
        return Err(LeptonError::Modrinth(summary.rejected.join(" | ")));
    }
    Ok(summary.imported)
}

/// Batch-imports local files with full per-file classification (imported, skipped duplicate,
/// or rejected unsupported extension).
pub fn import_local_content_detailed(
    game_dir: &Path,
    kind: ContentKind,
    src_paths: &[PathBuf],
    overwrite: bool,
) -> Result<LocalImportSummary> {
    let target_dir = game_dir.join(kind.subdir());
    fs::create_dir_all(&target_dir)?;

    let expected_ext = kind.allowed_extension();
    let mut summary = LocalImportSummary::default();

    for src in src_paths {
        let Some(file_name) = src.file_name().and_then(|n| n.to_str()) else {
            summary
                .rejected
                .push(format!("Invalid filename: {}", src.display()));
            continue;
        };

        let ext = src
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .unwrap_or_default();

        if ext != expected_ext {
            summary.rejected.push(format!(
                "Unsupported file '{file_name}' for {} (expected .{expected_ext})",
                kind.plural_title()
            ));
            continue;
        }

        if !src.is_file() {
            summary
                .rejected
                .push(format!("Source file does not exist: {file_name}"));
            continue;
        }

        let dest = target_dir.join(file_name);
        if dest.exists() && !overwrite {
            summary.skipped_duplicates.push(file_name.to_string());
            continue;
        }

        fs::copy(src, &dest)?;
        summary.imported.push(file_name.to_string());
    }

    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "lepton-import-{label}-{}",
            uuid::Uuid::new_v4().simple()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn imports_valid_jar_and_zip_and_creates_target_dirs() {
        let root = temp_dir("valid");
        let src_dir = root.join("src");
        fs::create_dir_all(&src_dir).unwrap();
        let jar = src_dir.join("custom-mod.jar");
        let shader = src_dir.join("custom-shader.zip");
        let rp = src_dir.join("custom-pack.zip");
        fs::write(&jar, b"jar-bytes").unwrap();
        fs::write(&shader, b"shader-bytes").unwrap();
        fs::write(&rp, b"rp-bytes").unwrap();

        let game_dir = root.join("instance").join(".minecraft");

        let mods = import_local_content(&game_dir, ContentKind::Mod, &[jar]).unwrap();
        assert_eq!(mods, vec!["custom-mod.jar"]);
        assert_eq!(
            fs::read(game_dir.join("mods").join("custom-mod.jar")).unwrap(),
            b"jar-bytes"
        );

        let shaders = import_local_content(&game_dir, ContentKind::Shader, &[shader]).unwrap();
        assert_eq!(shaders, vec!["custom-shader.zip"]);
        assert!(game_dir.join("shaderpacks").join("custom-shader.zip").exists());

        let rps = import_local_content(&game_dir, ContentKind::ResourcePack, &[rp]).unwrap();
        assert_eq!(rps, vec!["custom-pack.zip"]);
        assert!(game_dir.join("resourcepacks").join("custom-pack.zip").exists());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn rejects_unsupported_extensions_gracefully() {
        let root = temp_dir("reject");
        let src_dir = root.join("src");
        fs::create_dir_all(&src_dir).unwrap();
        let bad_zip_mod = src_dir.join("not-a-mod.zip");
        let bad_txt = src_dir.join("readme.txt");
        fs::write(&bad_zip_mod, b"zip").unwrap();
        fs::write(&bad_txt, b"txt").unwrap();

        let game_dir = root.join("instance").join(".minecraft");
        let err = import_local_content(&game_dir, ContentKind::Mod, &[bad_zip_mod]).unwrap_err();
        assert!(err.to_string().contains(".jar"));

        let summary =
            import_local_content_detailed(&game_dir, ContentKind::ResourcePack, &[bad_txt], false)
                .unwrap();
        assert!(summary.imported.is_empty());
        assert_eq!(summary.rejected.len(), 1);
        assert!(summary.rejected[0].contains(".zip"));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn skips_duplicates_by_default_and_overwrites_when_requested() {
        let root = temp_dir("dup");
        let src = root.join("pack.zip");
        fs::write(&src, b"v1").unwrap();
        let game_dir = root.join("instance").join(".minecraft");

        let first =
            import_local_content_detailed(&game_dir, ContentKind::ResourcePack, &[src.clone()], false)
                .unwrap();
        assert_eq!(first.imported, vec!["pack.zip"]);

        fs::write(&src, b"v2").unwrap();
        let second =
            import_local_content_detailed(&game_dir, ContentKind::ResourcePack, &[src.clone()], false)
                .unwrap();
        assert!(second.imported.is_empty());
        assert_eq!(second.skipped_duplicates, vec!["pack.zip"]);
        assert_eq!(
            fs::read(game_dir.join("resourcepacks").join("pack.zip")).unwrap(),
            b"v1"
        );

        let third =
            import_local_content_detailed(&game_dir, ContentKind::ResourcePack, &[src], true)
                .unwrap();
        assert_eq!(third.imported, vec!["pack.zip"]);
        assert_eq!(
            fs::read(game_dir.join("resourcepacks").join("pack.zip")).unwrap(),
            b"v2"
        );

        let _ = fs::remove_dir_all(&root);
    }
}
