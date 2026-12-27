//! Mojang player skin inspection and upload via Minecraft Services API.

use lepton_abi::{AccountSession, AuthMode, LeptonError, Result};
use reqwest::multipart::{Form, Part};
use reqwest::Client;
use serde::Deserialize;
use std::fs;
use std::path::Path;

const MC_PROFILE_URL: &str = "https://api.minecraftservices.com/minecraft/profile";
const MC_SKINS_UPLOAD_URL: &str = "https://api.minecraftservices.com/minecraft/profile/skins";
const PNG_MAGIC: &[u8; 8] = b"\x89PNG\r\n\x1a\n";

/// Minecraft skin model arm width.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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
            "Skin management requires a signed-in Microsoft account. Disable Developer Mode to upload skins to Mojang."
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

/// Validates that `path` points to a readable PNG skin file with a valid PNG header.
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
    if bytes.len() < PNG_MAGIC.len() || &bytes[..8] != PNG_MAGIC {
        return Err(LeptonError::Auth(
            "Selected file is not a valid PNG image.".to_string(),
        ));
    }
    Ok(bytes)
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

    #[test]
    fn validates_png_extension_and_magic_header() {
        let dir = std::env::temp_dir().join(format!(
            "lepton-skin-test-{}",
            Uuid::new_v4().simple()
        ));
        fs::create_dir_all(&dir).unwrap();

        let bad_ext = dir.join("skin.jpg");
        fs::write(&bad_ext, PNG_MAGIC).unwrap();
        assert!(validate_skin_png(&bad_ext).is_err());

        let bad_bytes = dir.join("bad.png");
        fs::write(&bad_bytes, b"not-a-png").unwrap();
        assert!(validate_skin_png(&bad_bytes).is_err());

        let good_png = dir.join("good.png");
        let mut content = PNG_MAGIC.to_vec();
        content.extend_from_slice(&[0u8; 16]);
        fs::write(&good_png, &content).unwrap();
        assert_eq!(validate_skin_png(&good_png).unwrap(), content);

        let _ = fs::remove_dir_all(&dir);
    }
}
