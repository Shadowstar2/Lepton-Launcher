//! Mojang player skin inspection and upload via Minecraft Services API.

use lepton_abi::{AccountSession, AuthMode, LeptonError, Result};
use reqwest::multipart::{Form, Part};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use uuid::Uuid;

const MC_PROFILE_URL: &str = "https://api.minecraftservices.com/minecraft/profile";
const MC_SKINS_UPLOAD_URL: &str = "https://api.minecraftservices.com/minecraft/profile/skins";
const PNG_MAGIC: &[u8; 8] = b"\x89PNG\r\n\x1a\n";
const SKINS_MANIFEST_FILE: &str = "skins.json";

/// Minecraft skin model arm width.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SkinVariant {
    Classic,
    Slim,
}

impl SkinVariant {
    pub fn as_api_str(&self) -> &'static str {
        match self {
            SkinVariant::Classic => "classic",
            SkinVariant::Slim => "slim",
        }
    }

    pub fn display_name(&self) -> &'static str {
        match self {
            SkinVariant::Classic => "Classic",
            SkinVariant::Slim => "Slim",
        }
    }

    pub fn from_api_str(raw: &str) -> Self {
        if raw.eq_ignore_ascii_case("slim") {
            SkinVariant::Slim
        } else {
            SkinVariant::Classic
        }
    }
}

/// Active skin metadata returned by Mojang's profile endpoint.
#[derive(Debug, Clone)]
pub struct ActiveSkinInfo {
    pub variant: SkinVariant,
    pub url: String,
    pub state: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ProfileSkinsResponse {
    #[serde(default)]
    skins: Vec<ProfileSkinEntry>,
}

#[derive(Debug, Deserialize)]
struct ProfileSkinEntry {
    #[serde(default)]
    state: Option<String>,
    url: String,
    #[serde(default)]
    variant: Option<String>,
}

fn require_msa_token(session: &AccountSession) -> Result<&str> {
    if session.mode != AuthMode::Microsoft {
        return Err(LeptonError::Auth(
            "Skin management requires a signed-in Microsoft account. Disable Offline Mode to upload skins to Mojang."
                .to_string(),
        ));
    }
    if session.access_token.trim().is_empty() || session.access_token == "0" {
        return Err(LeptonError::Auth(
            "Microsoft session access token is missing or expired. Please sign in again."
                .to_string(),
        ));
    }
    Ok(session.access_token.as_str())
}

/// Persistent metadata entry for a locally saved skin in `<data_dir>/skins/skins.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedSkinEntry {
    pub id: String,
    pub name: String,
    pub filename: String,
    pub variant: SkinVariant,
    pub added_at: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct SavedSkinsManifest {
    #[serde(default)]
    skins: Vec<SavedSkinEntry>,
}

fn manifest_path(skins_dir: &Path) -> PathBuf {
    skins_dir.join(SKINS_MANIFEST_FILE)
}

fn read_manifest(skins_dir: &Path) -> Result<SavedSkinsManifest> {
    let path = manifest_path(skins_dir);
    if !path.exists() {
        return Ok(SavedSkinsManifest::default());
    }
    let raw = fs::read_to_string(&path)?;
    serde_json::from_str(&raw).map_err(|e| {
        LeptonError::Io(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("Invalid skins.json manifest: {e}"),
        ))
    })
}

fn write_manifest(skins_dir: &Path, manifest: &SavedSkinsManifest) -> Result<()> {
    fs::create_dir_all(skins_dir)?;
    let json = serde_json::to_string_pretty(manifest).map_err(|e| {
        LeptonError::Io(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("Failed to serialize skins.json: {e}"),
        ))
    })?;
    fs::write(manifest_path(skins_dir), json)?;
    Ok(())
}

/// Validates PNG header and ensures dimensions match standard Minecraft skins (`64×64` or `64×32`).
pub fn validate_skin_png_dimensions(bytes: &[u8]) -> Result<(u32, u32)> {
    if bytes.len() < 24 || &bytes[..8] != PNG_MAGIC {
        return Err(LeptonError::Auth(
            "Selected file is not a valid PNG image.".to_string(),
        ));
    }
    if &bytes[12..16] != b"IHDR" {
        return Err(LeptonError::Auth(
            "Selected PNG file is missing a valid IHDR header.".to_string(),
        ));
    }
    let width = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
    let height = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
    if width != 64 || (height != 64 && height != 32) {
        return Err(LeptonError::Auth(format!(
            "Skin PNG must be 64×64 or 64×32 pixels (got {width}×{height})."
        )));
    }
    Ok((width, height))
}

/// Validates that `path` points to a readable `64×64` or `64×32` PNG skin file.
pub fn validate_skin_png(path: &Path) -> Result<Vec<u8>> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .unwrap_or_default();
    if ext != "png" {
        return Err(LeptonError::Auth(
            "Skin file must be a .png image.".to_string(),
        ));
    }
    let bytes = fs::read(path)?;
    validate_skin_png_dimensions(&bytes)?;
    Ok(bytes)
}

/// Returns the full path on disk for a saved skin entry.
pub fn saved_skin_path(skins_dir: &Path, entry: &SavedSkinEntry) -> PathBuf {
    skins_dir.join(&entry.filename)
}

/// Lists all saved skins in `<data_dir>/skins/`, skipping entries whose `.png` file is missing.
pub fn list_saved_skins(skins_dir: &Path) -> Result<Vec<SavedSkinEntry>> {
    let manifest = read_manifest(skins_dir)?;
    Ok(manifest
        .skins
        .into_iter()
        .filter(|entry| saved_skin_path(skins_dir, entry).is_file())
        .collect())
}

/// Validates and copies a `.png` skin file into `<data_dir>/skins/`, recording it in `skins.json`.
pub fn add_saved_skin(
    skins_dir: &Path,
    src_path: &Path,
    variant: SkinVariant,
) -> Result<SavedSkinEntry> {
    let bytes = validate_skin_png(src_path)?;
    fs::create_dir_all(skins_dir)?;

    let stem = src_path
        .file_stem()
        .and_then(|s| s.to_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Skin")
        .to_string();

    let id = Uuid::new_v4().simple().to_string();
    let filename = format!("{id}.png");
    fs::write(skins_dir.join(&filename), bytes)?;

    let added_at = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);

    let entry = SavedSkinEntry {
        id,
        name: stem,
        filename,
        variant,
        added_at,
    };

    let mut manifest = read_manifest(skins_dir)?;
    manifest.skins.insert(0, entry.clone());
    write_manifest(skins_dir, &manifest)?;
    Ok(entry)
}

/// Updates the saved `classic`/`slim` arm variant for an existing library entry.
pub fn set_skin_variant(
    skins_dir: &Path,
    id: &str,
    variant: SkinVariant,
) -> Result<SavedSkinEntry> {
    let mut manifest = read_manifest(skins_dir)?;
    let entry = manifest
        .skins
        .iter_mut()
        .find(|s| s.id == id)
        .ok_or_else(|| {
            LeptonError::Io(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                format!("Saved skin '{id}' not found."),
            ))
        })?;
    entry.variant = variant;
    let updated = entry.clone();
    write_manifest(skins_dir, &manifest)?;
    Ok(updated)
}

/// Removes a skin entry from `skins.json` and deletes its `.png` file from `<data_dir>/skins/`.
pub fn remove_saved_skin(skins_dir: &Path, id: &str) -> Result<()> {
    let mut manifest = read_manifest(skins_dir)?;
    let mut removed_filename = None;
    manifest.skins.retain(|s| {
        if s.id == id {
            removed_filename = Some(s.filename.clone());
            false
        } else {
            true
        }
    });
    let Some(filename) = removed_filename else {
        return Err(LeptonError::Io(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!("Saved skin '{id}' was not found in skins.json."),
        )));
    };
    let path = skins_dir.join(filename);
    if path.exists() {
        fs::remove_file(path)?;
    }
    write_manifest(skins_dir, &manifest)?;
    Ok(())
}

/// Fetches the currently active skin metadata/URL from `GET /minecraft/profile`.
pub async fn fetch_active_skin(
    http: &Client,
    session: &AccountSession,
) -> Result<Option<ActiveSkinInfo>> {
    let token = require_msa_token(session)?;
    let resp = http
        .get(MC_PROFILE_URL)
        .bearer_auth(token)
        .send()
        .await
        .map_err(|e| LeptonError::Http(e.to_string()))?;

    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(LeptonError::Auth(format!(
            "Failed to fetch active skin (HTTP {status}): {body}"
        )));
    }

    let profile: ProfileSkinsResponse = resp
        .json()
        .await
        .map_err(|e| LeptonError::Http(e.to_string()))?;

    let entry = profile
        .skins
        .iter()
        .find(|s| {
            s.state
                .as_deref()
                .is_some_and(|st| st.eq_ignore_ascii_case("ACTIVE"))
        })
        .or_else(|| profile.skins.first());

    Ok(entry.map(|s| ActiveSkinInfo {
        variant: s
            .variant
            .as_deref()
            .map(SkinVariant::from_api_str)
            .unwrap_or(SkinVariant::Classic),
        url: s.url.clone(),
        state: s.state.clone(),
    }))
}

/// Uploads a `.png` skin file via `POST /minecraft/profile/skins` (`multipart/form-data`).
pub async fn upload_skin(
    http: &Client,
    session: &AccountSession,
    png_path: &Path,
    variant: SkinVariant,
) -> Result<ActiveSkinInfo> {
    let token = require_msa_token(session)?;
    let bytes = validate_skin_png(png_path)?;
    let file_name = png_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("skin.png")
        .to_string();

    let file_part = Part::bytes(bytes)
        .file_name(file_name)
        .mime_str("image/png")
        .map_err(|e| LeptonError::Http(e.to_string()))?;

    let form = Form::new()
        .text("variant", variant.as_api_str().to_string())
        .part("file", file_part);

    let resp = http
        .post(MC_SKINS_UPLOAD_URL)
        .bearer_auth(token)
        .multipart(form)
        .send()
        .await
        .map_err(|e| LeptonError::Http(e.to_string()))?;

    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(LeptonError::Auth(format!(
            "Skin upload failed (HTTP {status}): {body}"
        )));
    }

    let profile: ProfileSkinsResponse = resp
        .json()
        .await
        .map_err(|e| LeptonError::Http(e.to_string()))?;

    let entry = profile
        .skins
        .iter()
        .find(|s| {
            s.state
                .as_deref()
                .is_some_and(|st| st.eq_ignore_ascii_case("ACTIVE"))
        })
        .or_else(|| profile.skins.first());

    Ok(entry
        .map(|s| ActiveSkinInfo {
            variant: s
                .variant
                .as_deref()
                .map(SkinVariant::from_api_str)
                .unwrap_or(variant),
            url: s.url.clone(),
            state: s.state.clone(),
        })
        .unwrap_or(ActiveSkinInfo {
            variant,
            url: String::new(),
            state: Some("ACTIVE".to_string()),
        }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    #[test]
    fn skin_variant_roundtrip_strings() {
        assert_eq!(SkinVariant::Classic.as_api_str(), "classic");
        assert_eq!(SkinVariant::Slim.as_api_str(), "slim");
        assert_eq!(SkinVariant::from_api_str("SLIM"), SkinVariant::Slim);
        assert_eq!(SkinVariant::from_api_str("classic"), SkinVariant::Classic);
    }

    #[test]
    fn rejects_offline_session_for_skin_api() {
        let offline = AccountSession {
            mode: AuthMode::DeveloperOffline,
            username: "LeptonDev".to_string(),
            uuid: Uuid::nil(),
            access_token: "0".to_string(),
            refresh_token: None,
            expires_at_rfc3339: None,
        };
        let err = require_msa_token(&offline).unwrap_err();
        assert!(err.to_string().contains("Microsoft account"));
    }

    fn fake_png_bytes(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = PNG_MAGIC.to_vec();
        bytes.extend_from_slice(&13u32.to_be_bytes());
        bytes.extend_from_slice(b"IHDR");
        bytes.extend_from_slice(&width.to_be_bytes());
        bytes.extend_from_slice(&height.to_be_bytes());
        bytes.extend_from_slice(&[8, 6, 0, 0, 0]); // bit depth, color type, comp, filter, interlace
        bytes
    }

    #[test]
    fn validates_png_extension_magic_and_dimensions() {
        let dir = std::env::temp_dir().join(format!(
            "lepton-skin-test-{}",
            Uuid::new_v4().simple()
        ));
        fs::create_dir_all(&dir).unwrap();

        let bad_ext = dir.join("skin.jpg");
        fs::write(&bad_ext, fake_png_bytes(64, 64)).unwrap();
        assert!(validate_skin_png(&bad_ext).is_err());

        let bad_bytes = dir.join("bad.png");
        fs::write(&bad_bytes, b"not-a-png").unwrap();
        assert!(validate_skin_png(&bad_bytes).is_err());

        let bad_dims = dir.join("wrong-size.png");
        fs::write(&bad_dims, fake_png_bytes(32, 32)).unwrap();
        assert!(validate_skin_png(&bad_dims).is_err());

        let good_64 = dir.join("good.png");
        let content_64 = fake_png_bytes(64, 64);
        fs::write(&good_64, &content_64).unwrap();
        assert_eq!(validate_skin_png(&good_64).unwrap(), content_64);

        let good_32 = dir.join("legacy.png");
        let content_32 = fake_png_bytes(64, 32);
        fs::write(&good_32, &content_32).unwrap();
        assert_eq!(validate_skin_png(&good_32).unwrap(), content_32);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn skin_library_add_list_set_variant_and_remove() {
        let root = std::env::temp_dir().join(format!(
            "lepton-skin-lib-{}",
            Uuid::new_v4().simple()
        ));
        let src_dir = root.join("src");
        let lib_dir = root.join("skins");
        fs::create_dir_all(&src_dir).unwrap();

        let src_png = src_dir.join("Knight.png");
        fs::write(&src_png, fake_png_bytes(64, 64)).unwrap();

        let added = add_saved_skin(&lib_dir, &src_png, SkinVariant::Classic).unwrap();
        assert_eq!(added.name, "Knight");
        assert_eq!(added.variant, SkinVariant::Classic);
        assert!(saved_skin_path(&lib_dir, &added).is_file());

        let list = list_saved_skins(&lib_dir).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, added.id);

        let updated = set_skin_variant(&lib_dir, &added.id, SkinVariant::Slim).unwrap();
        assert_eq!(updated.variant, SkinVariant::Slim);
        assert_eq!(list_saved_skins(&lib_dir).unwrap()[0].variant, SkinVariant::Slim);

        remove_saved_skin(&lib_dir, &added.id).unwrap();
        assert!(list_saved_skins(&lib_dir).unwrap().is_empty());
        assert!(!saved_skin_path(&lib_dir, &added).exists());

        let _ = fs::remove_dir_all(&root);
    }
}
