use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use chrono::{DateTime, Duration, Utc};
use lepton_abi::{
    resolve_msa_client_id, AccountSession, AuthMode, LeptonError, Result, MSA_OAUTH_SCOPES,
    MSA_REDIRECT_URI,
};
use md5::{Digest as Md5Digest, Md5};
use rand::RngCore;
use reqwest::{Client, StatusCode};
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use std::time::Duration as StdDuration;
use uuid::Uuid;

const MSA_DEVICE_CODE_URL: &str =
    "https://login.microsoftonline.com/consumers/oauth2/v2.0/devicecode";
const MSA_TOKEN_URL: &str = "https://login.microsoftonline.com/consumers/oauth2/v2.0/token";
const MSA_AUTHORIZE_URL: &str =
    "https://login.microsoftonline.com/consumers/oauth2/v2.0/authorize";
const XBL_AUTH_URL: &str = "https://user.auth.xboxlive.com/user/authenticate";
const XSTS_AUTH_URL: &str = "https://xsts.auth.xboxlive.com/xsts/authorize";
const MC_LOGIN_WITH_XBOX_URL: &str =
    "https://api.minecraftservices.com/authentication/login_with_xbox";
const MC_PROFILE_URL: &str = "https://api.minecraftservices.com/minecraft/profile";

/// Response returned when initiating Microsoft OAuth 2.0 Device Code flow.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceCodeResponse {
    pub device_code: String,
    pub user_code: String,
    pub verification_uri: String,
    pub expires_in: u64,
    #[serde(default = "default_poll_interval")]
    pub interval: u64,
    #[serde(default)]
    pub message: Option<String>,
}

fn default_poll_interval() -> u64 {
    5
}

/// Token response returned by Microsoft Entra ID `/token`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MsaTokenResponse {
    pub access_token: String,
    #[serde(default)]
    pub refresh_token: Option<String>,
    pub expires_in: i64,
    #[serde(default)]
    pub token_type: Option<String>,
    #[serde(default)]
    pub scope: Option<String>,
}

/// Optional loopback PKCE challenge bundle.
#[derive(Debug, Clone)]
pub struct PkceChallenge {
    pub verifier: String,
    pub challenge: String,
    pub state: String,
}

impl PkceChallenge {
    pub fn generate() -> Self {
        let mut verifier_bytes = [0u8; 32];
        let mut state_bytes = [0u8; 16];
        let mut rng = rand::thread_rng();
        rng.fill_bytes(&mut verifier_bytes);
        rng.fill_bytes(&mut state_bytes);
        let verifier = URL_SAFE_NO_PAD.encode(verifier_bytes);
        let challenge_hash = Sha256::digest(verifier.as_bytes());
        let challenge = URL_SAFE_NO_PAD.encode(challenge_hash);
        let state = URL_SAFE_NO_PAD.encode(state_bytes);
        Self {
            verifier,
            challenge,
            state,
        }
    }

    pub fn build_authorize_url(&self, client_id: &str) -> String {
        format!(
            "{MSA_AUTHORIZE_URL}?client_id={}&response_type=code&redirect_uri={}&scope={}&state={}&code_challenge={}&code_challenge_method=S256",
            urlencoding_minimal(client_id),
            urlencoding_minimal(MSA_REDIRECT_URI),
            urlencoding_minimal(MSA_OAUTH_SCOPES),
            urlencoding_minimal(&self.state),
            urlencoding_minimal(&self.challenge),
        )
    }
}

fn urlencoding_minimal(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for b in input.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Generates a deterministic offline/Developer Mode Minecraft session.
///
/// Matches Minecraft Java Edition's standard UUID v3 formula:
/// `MD5("OfflinePlayer:<username>")` with version 3 / RFC 4122 variant bits.
pub fn offline_session(username: &str) -> Result<AccountSession> {
    let trimmed = username.trim();
    if trimmed.is_empty() {
        return Err(LeptonError::Auth(
            "Developer Mode username cannot be empty.".to_string(),
        ));
    }
    if trimmed.len() > 16 {
        return Err(LeptonError::Auth(
            "Minecraft usernames must be 16 characters or fewer.".to_string(),
        ));
    }
    if !trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_')
    {
        return Err(LeptonError::Auth(
            "Username may only contain letters, numbers, and underscores.".to_string(),
        ));
    }

    let uuid = offline_uuid(trimmed);
    Ok(AccountSession {
        mode: AuthMode::DeveloperOffline,
        username: trimmed.to_string(),
        uuid,
        access_token: "0".to_string(),
        refresh_token: None,
        expires_at_rfc3339: None,
    })
}

/// Computes the deterministic UUID v3 for an offline username (`OfflinePlayer:<name>`).
pub fn offline_uuid(username: &str) -> Uuid {
    let mut hasher = Md5::new();
    hasher.update(format!("OfflinePlayer:{username}").as_bytes());
    let mut bytes: [u8; 16] = hasher.finalize().into();
    // Set UUID version 3 (MD5 name-based) and RFC 4122 variant bits.
    bytes[6] = (bytes[6] & 0x0f) | 0x30;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    Uuid::from_bytes(bytes)
}

/// Authentication client covering Microsoft OAuth 2.0 -> Xbox Live -> XSTS -> Minecraft Services.
#[derive(Clone)]
pub struct AuthClient {
    http: Client,
    client_id: String,
}

impl AuthClient {
    pub fn new(http: Client) -> Self {
        Self {
            http,
            client_id: resolve_msa_client_id(),
        }
    }

    pub fn with_client_id(http: Client, client_id: impl Into<String>) -> Self {
        Self {
            http,
            client_id: client_id.into(),
        }
    }

    pub fn client_id(&self) -> &str {
        &self.client_id
    }

    /// Step 1 (Device Code flow): Requests a short user code & verification URI from Microsoft.
    pub async fn start_device_code_flow(&self) -> Result<DeviceCodeResponse> {
        let resp = self
            .http
            .post(MSA_DEVICE_CODE_URL)
            .form(&[
                ("client_id", self.client_id.as_str()),
                ("scope", MSA_OAUTH_SCOPES),
            ])
            .send()
            .await
            .map_err(|e| LeptonError::Http(e.to_string()))?;

        if !resp.status().is_success() {
            let status = resp.status();
            let body = resp.text().await.unwrap_or_default();
            return Err(LeptonError::Auth(format!(
                "Device code request failed ({status}): {body}"
            )));
        }

        resp.json::<DeviceCodeResponse>()
            .await
            .map_err(|e| LeptonError::Http(e.to_string()))
    }

    /// Step 2 (Device Code flow): Polls Microsoft `/token` until authorized, expired, or denied.
    pub async fn poll_device_code_token(
        &self,
        device_code: &DeviceCodeResponse,
    ) -> Result<MsaTokenResponse> {
        let mut interval_secs = device_code.interval.max(2);
        let deadline = tokio::time::Instant::now() + StdDuration::from_secs(device_code.expires_in);

        while tokio::time::Instant::now() < deadline {
            tokio::time::sleep(StdDuration::from_secs(interval_secs)).await;

            let resp = self
                .http
                .post(MSA_TOKEN_URL)
                .form(&[
                    ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
                    ("client_id", self.client_id.as_str()),
                    ("device_code", device_code.device_code.as_str()),
                ])
                .send()
                .await
                .map_err(|e| LeptonError::Http(e.to_string()))?;

            if resp.status().is_success() {
                return resp
                    .json::<MsaTokenResponse>()
                    .await
                    .map_err(|e| LeptonError::Http(e.to_string()));
            }

            #[derive(Deserialize)]
            struct OAuthErr {
                error: String,
                #[serde(default)]
                error_description: Option<String>,
            }

            let err_body = resp.text().await.unwrap_or_default();
            if let Ok(oauth_err) = serde_json::from_str::<OAuthErr>(&err_body) {
                match oauth_err.error.as_str() {
                    "authorization_pending" => continue,
                    "slow_down" => {
                        interval_secs = (interval_secs + 5).min(30);
                        continue;
                    }
                    "expired_token" | "authorization_declined" => {
                        return Err(LeptonError::DeviceFlowExpired(
                            oauth_err.error_description.unwrap_or(oauth_err.error),
                        ));
                    }
                    _ => {
                        return Err(LeptonError::Auth(
                            oauth_err.error_description.unwrap_or(oauth_err.error),
                        ));
                    }
                }
            } else {
                return Err(LeptonError::Auth(format!(
                    "Unexpected OAuth token error: {err_body}"
                )));
            }
        }

        Err(LeptonError::DeviceFlowExpired(
            "Timed out waiting for browser authorization.".to_string(),
        ))
    }

    /// Optional loopback PKCE token exchange (`http://localhost` public client flow).
    pub async fn exchange_pkce_code(
        &self,
        code: &str,
        verifier: &str,
    ) -> Result<MsaTokenResponse> {
        let resp = self
            .http
            .post(MSA_TOKEN_URL)
            .form(&[
                ("grant_type", "authorization_code"),
                ("client_id", self.client_id.as_str()),
                ("code", code),
                ("redirect_uri", MSA_REDIRECT_URI),
                ("code_verifier", verifier),
                ("scope", MSA_OAUTH_SCOPES),
            ])
            .send()
            .await
            .map_err(|e| LeptonError::Http(e.to_string()))?;

        if !resp.status().is_success() {
            let status = resp.status();
            let body = resp.text().await.unwrap_or_default();
            return Err(LeptonError::Auth(format!(
                "PKCE token exchange failed ({status}): {body}"
            )));
        }

        resp.json::<MsaTokenResponse>()
            .await
            .map_err(|e| LeptonError::Http(e.to_string()))
    }

    /// Refreshes an expired Microsoft OAuth token using a persisted refresh token.
    pub async fn refresh_msa_token(&self, refresh_token: &str) -> Result<MsaTokenResponse> {
        let resp = self
            .http
            .post(MSA_TOKEN_URL)
            .form(&[
                ("grant_type", "refresh_token"),
                ("client_id", self.client_id.as_str()),
                ("refresh_token", refresh_token),
                ("scope", MSA_OAUTH_SCOPES),
            ])
            .send()
            .await
            .map_err(|e| LeptonError::Http(e.to_string()))?;

        if !resp.status().is_success() {
            let status = resp.status();
            let body = resp.text().await.unwrap_or_default();
            return Err(LeptonError::Auth(format!(
                "Refresh token request failed ({status}): {body}"
            )));
        }

        resp.json::<MsaTokenResponse>()
            .await
            .map_err(|e| LeptonError::Http(e.to_string()))
    }

    /// Step 3: Exchanges a Microsoft access token for an Xbox Live (XBL) token & user hash.
    pub async fn authenticate_xbox_live(&self, msa_access_token: &str) -> Result<(String, String)> {
        let payload = serde_json::json!({
            "Properties": {
                "AuthMethod": "RPS",
                "SiteName": "user.auth.xboxlive.com",
                "RpsTicket": format!("d={msa_access_token}")
            },
            "RelyingParty": "http://auth.xboxlive.com",
            "TokenType": "JWT"
        });

        let resp = self
            .http
            .post(XBL_AUTH_URL)
            .header("Accept", "application/json")
            .json(&payload)
            .send()
            .await
            .map_err(|e| LeptonError::Http(e.to_string()))?;

        if !resp.status().is_success() {
            let status = resp.status();
            let body = resp.text().await.unwrap_or_default();
            return Err(LeptonError::Auth(format!(
                "Xbox Live authentication failed ({status}): {body}"
            )));
        }

        parse_xbox_token_response(resp).await
    }

    /// Step 4: Exchanges an XBL token for an XSTS token targeting `rp://api.minecraftservices.com/`.
    pub async fn authenticate_xsts(&self, xbl_token: &str) -> Result<(String, String)> {
        let payload = serde_json::json!({
            "Properties": {
                "SandboxId": "RETAIL",
                "UserTokens": [xbl_token]
            },
            "RelyingParty": "rp://api.minecraftservices.com/",
            "TokenType": "JWT"
        });

        let resp = self
            .http
            .post(XSTS_AUTH_URL)
            .header("Accept", "application/json")
            .json(&payload)
            .send()
            .await
            .map_err(|e| LeptonError::Http(e.to_string()))?;

        if !resp.status().is_success() {
            let body = resp.text().await.unwrap_or_default();
            #[derive(Deserialize)]
            struct XstsErrorBody {
                #[serde(rename = "XErr")]
                x_err: Option<u64>,
                #[serde(rename = "Message")]
                message: Option<String>,
            }
            if let Ok(parsed) = serde_json::from_str::<XstsErrorBody>(&body) {
                let code = parsed.x_err.unwrap_or(0);
                let message = match code {
                    2148916233 => "This Microsoft account does not have an Xbox profile yet.".to_string(),
                    2148916235 => "Xbox Live is unavailable in this account's region.".to_string(),
                    2148916236 | 2148916237 => "Adult verification is required on Xbox Live.".to_string(),
                    2148916238 => "Child account must be added to a Microsoft Family before signing in.".to_string(),
                    _ => parsed.message.unwrap_or(body),
                };
                return Err(LeptonError::Xsts { code, message });
            }
            return Err(LeptonError::Auth(format!("XSTS authentication failed: {body}")));
        }

        parse_xbox_token_response(resp).await
    }

    /// Step 5: Exchanges XSTS token + user hash for a Minecraft Services access token.
    ///
    /// Gracefully maps HTTP 403 to [`LeptonError::MojangAllowlistPending`] while
    /// Mojang's AppID review is in progress.
    pub async fn login_minecraft_with_xbox(
        &self,
        user_hash: &str,
        xsts_token: &str,
    ) -> Result<(String, Option<String>)> {
        let payload = serde_json::json!({
            "identityToken": format!("XBL3.0 x={user_hash};{xsts_token}")
        });

        let resp = self
            .http
            .post(MC_LOGIN_WITH_XBOX_URL)
            .header("Accept", "application/json")
            .json(&payload)
            .send()
            .await
            .map_err(|e| LeptonError::Http(e.to_string()))?;

        if resp.status() == StatusCode::FORBIDDEN {
            return Err(LeptonError::MojangAllowlistPending);
        }

        if !resp.status().is_success() {
            let status = resp.status();
            let body = resp.text().await.unwrap_or_default();
            return Err(LeptonError::Auth(format!(
                "Minecraft login_with_xbox failed ({status}): {body}"
            )));
        }

        #[derive(Deserialize)]
        struct McLoginResponse {
            access_token: String,
            #[serde(default)]
            expires_in: Option<i64>,
        }

        let data: McLoginResponse = resp
            .json()
            .await
            .map_err(|e| LeptonError::Http(e.to_string()))?;
        let expires_at = data
            .expires_in
            .map(|secs| (Utc::now() + Duration::seconds(secs)).to_rfc3339());
        Ok((data.access_token, expires_at))
    }

    /// Step 6: Fetches the Minecraft profile (username + UUID).
    pub async fn fetch_minecraft_profile(&self, mc_access_token: &str) -> Result<(String, Uuid)> {
        let resp = self
            .http
            .get(MC_PROFILE_URL)
            .bearer_auth(mc_access_token)
            .send()
            .await
            .map_err(|e| LeptonError::Http(e.to_string()))?;

        if resp.status() == StatusCode::NOT_FOUND {
            return Err(LeptonError::Auth(
                "This Microsoft account does not own Minecraft: Java Edition.".to_string(),
            ));
        }

        if !resp.status().is_success() {
            let status = resp.status();
            let body = resp.text().await.unwrap_or_default();
            return Err(LeptonError::Auth(format!(
                "Failed to fetch Minecraft profile ({status}): {body}"
            )));
        }

        #[derive(Deserialize)]
        struct ProfileResp {
            id: String,
            name: String,
        }

        let profile: ProfileResp = resp
            .json()
            .await
            .map_err(|e| LeptonError::Http(e.to_string()))?;
        let uuid = Uuid::parse_str(&profile.id)
            .map_err(|e| LeptonError::Auth(format!("Invalid profile UUID '{}': {e}", profile.id)))?;
        Ok((profile.name, uuid))
    }

    /// Runs the full Xbox Live -> XSTS -> Minecraft Services -> Profile chain from an MSA token.
    pub async fn complete_microsoft_chain(
        &self,
        msa_token: &MsaTokenResponse,
    ) -> Result<AccountSession> {
        let (xbl_token, _xbl_uhs) = self.authenticate_xbox_live(&msa_token.access_token).await?;
        let (xsts_token, xsts_uhs) = self.authenticate_xsts(&xbl_token).await?;
        let (mc_access_token, expires_at_rfc3339) = self
            .login_minecraft_with_xbox(&xsts_uhs, &xsts_token)
            .await?;
        let (username, uuid) = self.fetch_minecraft_profile(&mc_access_token).await?;

        Ok(AccountSession {
            mode: AuthMode::Microsoft,
            username,
            uuid,
            access_token: mc_access_token,
            refresh_token: msa_token.refresh_token.clone(),
            expires_at_rfc3339,
        })
    }

    /// Checks whether a stored Microsoft session is still valid (with 2-minute safety margin).
    pub fn is_session_expired(session: &AccountSession) -> bool {
        if session.mode == AuthMode::DeveloperOffline {
            return false;
        }
        let Some(ref raw) = session.expires_at_rfc3339 else {
            return false;
        };
        match DateTime::parse_from_rfc3339(raw) {
            Ok(dt) => dt.with_timezone(&Utc) <= Utc::now() + Duration::minutes(2),
            Err(_) => true,
        }
    }
}

async fn parse_xbox_token_response(resp: reqwest::Response) -> Result<(String, String)> {
    #[derive(Deserialize)]
    struct XboxResp {
        #[serde(rename = "Token")]
        token: String,
        #[serde(rename = "DisplayClaims")]
        display_claims: DisplayClaims,
    }
    #[derive(Deserialize)]
    struct DisplayClaims {
        xui: Vec<XuiClaim>,
    }
    #[derive(Deserialize)]
    struct XuiClaim {
        uhs: String,
    }

    let parsed: XboxResp = resp
        .json()
        .await
        .map_err(|e| LeptonError::Http(e.to_string()))?;
    let uhs = parsed
        .display_claims
        .xui
        .first()
        .map(|x| x.uhs.clone())
        .ok_or_else(|| LeptonError::Auth("Missing Xbox user hash (uhs) claim.".to_string()))?;
    Ok((parsed.token, uhs))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offline_uuid_is_deterministic_v3() {
        let u1 = offline_uuid("LeptonDev");
        let u2 = offline_uuid("LeptonDev");
        let u3 = offline_uuid("OtherPlayer");
        assert_eq!(u1, u2);
        assert_ne!(u1, u3);
        assert_eq!(u1.get_version_num(), 3);
    }

    #[test]
    fn offline_session_validates_username() {
        assert!(offline_session("Valid_User1").is_ok());
        assert!(offline_session("").is_err());
        assert!(offline_session("bad name!").is_err());
        assert!(offline_session("this_username_is_way_too_long").is_err());
    }

    #[test]
    fn pkce_challenge_builds_valid_localhost_url() {
        let pkce = PkceChallenge::generate();
        let url = pkce.build_authorize_url("1ddd72bd-4e17-44cc-b5e2-c7e4a56c70e6");
        assert!(url.contains("1ddd72bd-4e17-44cc-b5e2-c7e4a56c70e6"));
        assert!(url.contains("http%3A%2F%2Flocalhost"));
        assert!(url.contains("code_challenge_method=S256"));
    }
}
