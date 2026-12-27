use lepton_abi::{FabricLoaderVersion, LeptonError, Result};
use reqwest::Client;
use serde::Deserialize;

const FABRIC_META_BASE: &str = "https://meta.fabricmc.net/v2";

/// Client for resolving Fabric loader versions and launch profiles.
#[derive(Clone)]
pub struct FabricClient {
    http: Client,
}

#[derive(Debug, Deserialize)]
struct LoaderEntry {
    loader: FabricLoaderVersion,
}

impl FabricClient {
    pub fn new(http: Client) -> Self {
        Self { http }
    }

    /// Lists available Fabric loaders for a given Minecraft version.
    pub async fn list_loaders(&self, mc_version: &str) -> Result<Vec<FabricLoaderVersion>> {
        let url = format!("{FABRIC_META_BASE}/versions/loader/{mc_version}");
        let resp = self
            .http
            .get(&url)
            .send()
            .await
            .map_err(|e| LeptonError::Http(e.to_string()))?;
        if !resp.status().is_success() {
            return Err(LeptonError::Fabric(format!(
                "Fabric loader query failed ({}) for Minecraft {mc_version}",
                resp.status()
            )));
        }
        let entries: Vec<LoaderEntry> = resp
            .json()
            .await
            .map_err(|e| LeptonError::Http(e.to_string()))?;
        Ok(entries.into_iter().map(|e| e.loader).collect())
    }

    /// Resolves the latest stable Fabric loader version for `mc_version`.
    pub async fn resolve_latest_stable(&self, mc_version: &str) -> Result<FabricLoaderVersion> {
        let loaders = self.list_loaders(mc_version).await?;
        loaders
            .iter()
            .find(|l| l.stable)
            .cloned()
            .or_else(|| loaders.into_iter().next())
            .ok_or_else(|| {
                LeptonError::Fabric(format!(
                    "No Fabric loader builds found for Minecraft {mc_version}"
                ))
            })
    }

    /// Fetches the Fabric launcher profile JSON containing mainClass and library coordinates.
    pub async fn fetch_profile_json(
        &self,
        mc_version: &str,
        loader_version: &str,
    ) -> Result<serde_json::Value> {
        let url =
            format!("{FABRIC_META_BASE}/versions/loader/{mc_version}/{loader_version}/profile/json");
        let resp = self
            .http
            .get(&url)
            .send()
            .await
            .map_err(|e| LeptonError::Http(e.to_string()))?;
        if !resp.status().is_success() {
            return Err(LeptonError::Fabric(format!(
                "Fabric profile JSON query failed ({}) for {mc_version}/{loader_version}",
                resp.status()
            )));
        }
        resp.json::<serde_json::Value>()
            .await
            .map_err(|e| LeptonError::Http(e.to_string()))
    }
}
