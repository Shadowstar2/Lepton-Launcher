use std::time::Duration;

use semver::Version;
use serde::Deserialize;

/// GitHub Releases endpoint for checking the latest published Lepton Launcher release.
pub const GITHUB_LATEST_RELEASE_URL: &str =
    "https://api.github.com/repos/Shadowstar2/Lepton-Launcher/releases/latest";

const UPDATE_CHECK_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, Deserialize)]
pub struct GitHubRelease {
    pub tag_name: String,
    pub html_url: String,
    #[serde(default)]
    pub body: Option<String>,
    #[serde(default)]
    pub draft: bool,
    #[serde(default)]
    pub prerelease: bool,
    #[serde(default)]
    pub assets: Vec<GitHubReleaseAsset>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct GitHubReleaseAsset {
    pub name: String,
    pub browser_download_url: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateInfo {
    pub current_version: String,
    pub latest_version: String,
    pub tag_name: String,
    pub html_url: String,
    pub release_notes: String,
    pub asset_name: Option<String>,
    pub asset_download_url: Option<String>,
    pub checksums_url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateCheckOutcome {
    UpdateAvailable(UpdateInfo),
    UpToDate { current_version: String },
    Skipped { tag_name: String },
    Failed(String),
}

/// Checks GitHub Releases for a newer stable release than `current_version`.
/// Fails softly via [`UpdateCheckOutcome::Failed`] so callers can ignore errors at startup
/// or surface a subtle message during a manual check.
pub async fn check_for_updates(
    http: &reqwest::Client,
    current_version: &str,
    skipped_version: Option<&str>,
    ignore_skipped: bool,
) -> UpdateCheckOutcome {
    let normalized_current = current_version.trim().trim_start_matches('v');
    let user_agent = format!("Lepton-Launcher/{normalized_current}");

    let resp = match http
        .get(GITHUB_LATEST_RELEASE_URL)
        .header(reqwest::header::USER_AGENT, user_agent)
        .header(reqwest::header::ACCEPT, "application/vnd.github+json")
        .timeout(UPDATE_CHECK_TIMEOUT)
        .send()
        .await
    {
        Ok(r) => r,
        Err(e) => return UpdateCheckOutcome::Failed(e.to_string()),
    };

    if !resp.status().is_success() {
        return UpdateCheckOutcome::Failed(format!("HTTP {}", resp.status().as_u16()));
    }

    let release: GitHubRelease = match resp.json().await {
        Ok(r) => r,
        Err(e) => return UpdateCheckOutcome::Failed(e.to_string()),
    };

    evaluate_release(&release, current_version, skipped_version, ignore_skipped)
}

/// Evaluates a parsed GitHub release payload against the running version and optional skip tag.
pub fn evaluate_release(
    release: &GitHubRelease,
    current_version: &str,
    skipped_version: Option<&str>,
    ignore_skipped: bool,
) -> UpdateCheckOutcome {
    let current_clean = current_version.trim().trim_start_matches('v').to_string();

    if release.draft || release.prerelease {
        return UpdateCheckOutcome::UpToDate {
            current_version: current_clean,
        };
    }

    let latest_clean = release.tag_name.trim().trim_start_matches('v');
    let Ok(current_semver) = Version::parse(&current_clean) else {
        return UpdateCheckOutcome::Failed(format!("Invalid current version: {current_version}"));
    };
    let Ok(latest_semver) = Version::parse(latest_clean) else {
        return UpdateCheckOutcome::Failed(format!(
            "Invalid release tag version: {}",
            release.tag_name
        ));
    };

    if latest_semver <= current_semver {
        return UpdateCheckOutcome::UpToDate {
            current_version: current_clean,
        };
    }

    if !ignore_skipped {
        if let Some(skipped) = skipped_version {
            let skipped_clean = skipped.trim().trim_start_matches('v');
            if skipped == release.tag_name || skipped_clean == latest_clean {
                return UpdateCheckOutcome::Skipped {
                    tag_name: release.tag_name.clone(),
                };
            }
        }
    }

    let (asset_name, asset_download_url) = find_platform_asset(&release.assets);
    let checksums_url = release
        .assets
        .iter()
        .find(|a| a.name.eq_ignore_ascii_case("SHA256SUMS.txt"))
        .map(|a| a.browser_download_url.clone());

    UpdateCheckOutcome::UpdateAvailable(UpdateInfo {
        current_version: current_clean,
        latest_version: latest_clean.to_string(),
        tag_name: release.tag_name.clone(),
        html_url: release.html_url.clone(),
        release_notes: release.body.clone().unwrap_or_default().trim().to_string(),
        asset_name,
        asset_download_url,
        checksums_url,
    })
}

fn find_platform_asset(assets: &[GitHubReleaseAsset]) -> (Option<String>, Option<String>) {
    find_asset_for_target(assets, std::env::consts::OS, std::env::consts::ARCH)
}

fn find_asset_for_target(
    assets: &[GitHubReleaseAsset],
    os: &str,
    arch: &str,
) -> (Option<String>, Option<String>) {
    let pick = |predicate: &dyn Fn(&str) -> bool| -> Option<&GitHubReleaseAsset> {
        assets.iter().find(|a| predicate(&a.name.to_ascii_lowercase()))
    };

    let matched = match os {
        "windows" => pick(&|n| {
            n.ends_with(".zip") && (n.contains("windows") || n.contains("win64") || n.contains("x86_64-pc-windows"))
        }),
        "macos" => match arch {
            "aarch64" => pick(&|n| {
                n.ends_with(".tar.gz")
                    && (n.contains("aarch64") || n.contains("arm64") || n.contains("apple-darwin"))
            })
            .or_else(|| pick(&|n| n.ends_with(".tar.gz") && n.contains("macos"))),
            _ => pick(&|n| {
                n.ends_with(".tar.gz")
                    && (n.contains("x86_64-apple-darwin") || n.contains("intel") || n.contains("x64"))
            })
            .or_else(|| pick(&|n| n.ends_with(".tar.gz") && n.contains("macos"))),
        },
        "linux" => pick(&|n| {
            n.ends_with(".tar.gz") && (n.contains("linux") || n.contains("unknown-linux"))
        }),
        _ => None,
    };

    matched
        .map(|a| (Some(a.name.clone()), Some(a.browser_download_url.clone())))
        .unwrap_or((None, None))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_release(tag: &str, draft: bool, prerelease: bool) -> GitHubRelease {
        GitHubRelease {
            tag_name: tag.to_string(),
            html_url: format!("https://github.com/Shadowstar2/Lepton-Launcher/releases/tag/{tag}"),
            body: Some("## What's New\n- Performance tweaks".to_string()),
            draft,
            prerelease,
            assets: vec![
                GitHubReleaseAsset {
                    name: "lepton-launcher-windows-x64.zip".to_string(),
                    browser_download_url: "https://example.com/win.zip".to_string(),
                },
                GitHubReleaseAsset {
                    name: "lepton-launcher-linux-x64.tar.gz".to_string(),
                    browser_download_url: "https://example.com/linux.tar.gz".to_string(),
                },
                GitHubReleaseAsset {
                    name: "lepton-launcher-macos-aarch64.tar.gz".to_string(),
                    browser_download_url: "https://example.com/mac-arm.tar.gz".to_string(),
                },
                GitHubReleaseAsset {
                    name: "SHA256SUMS.txt".to_string(),
                    browser_download_url: "https://example.com/SHA256SUMS.txt".to_string(),
                },
            ],
        }
    }

    #[test]
    fn detects_newer_release_and_checksums() {
        let rel = sample_release("v1.2.0", false, false);
        match evaluate_release(&rel, "1.0.0", None, false) {
            UpdateCheckOutcome::UpdateAvailable(info) => {
                assert_eq!(info.current_version, "1.0.0");
                assert_eq!(info.latest_version, "1.2.0");
                assert_eq!(info.tag_name, "v1.2.0");
                assert_eq!(
                    info.checksums_url.as_deref(),
                    Some("https://example.com/SHA256SUMS.txt")
                );
            }
            other => panic!("expected UpdateAvailable, got {other:?}"),
        }
    }

    #[test]
    fn treats_same_or_older_version_as_up_to_date() {
        let same = sample_release("v1.0.0", false, false);
        assert!(matches!(
            evaluate_release(&same, "1.0.0", None, false),
            UpdateCheckOutcome::UpToDate { .. }
        ));
        let older = sample_release("v0.9.5", false, false);
        assert!(matches!(
            evaluate_release(&older, "1.0.0", None, false),
            UpdateCheckOutcome::UpToDate { .. }
        ));
    }

    #[test]
    fn ignores_draft_and_prerelease() {
        let draft = sample_release("v2.0.0", true, false);
        assert!(matches!(
            evaluate_release(&draft, "1.0.0", None, true),
            UpdateCheckOutcome::UpToDate { .. }
        ));
        let pre = sample_release("v2.0.0-beta.1", false, true);
        assert!(matches!(
            evaluate_release(&pre, "1.0.0", None, true),
            UpdateCheckOutcome::UpToDate { .. }
        ));
    }

    #[test]
    fn respects_skip_version_only_for_auto_checks() {
        let rel = sample_release("v1.1.0", false, false);
        assert!(matches!(
            evaluate_release(&rel, "1.0.0", Some("v1.1.0"), false),
            UpdateCheckOutcome::Skipped { .. }
        ));
        assert!(matches!(
            evaluate_release(&rel, "1.0.0", Some("1.1.0"), false),
            UpdateCheckOutcome::Skipped { .. }
        ));
        assert!(matches!(
            evaluate_release(&rel, "1.0.0", Some("v1.1.0"), true),
            UpdateCheckOutcome::UpdateAvailable(_)
        ));
    }

    #[test]
    fn matches_platform_archive_assets() {
        let rel = sample_release("v1.1.0", false, false);
        assert_eq!(
            find_asset_for_target(&rel.assets, "windows", "x86_64").0.as_deref(),
            Some("lepton-launcher-windows-x64.zip")
        );
        assert_eq!(
            find_asset_for_target(&rel.assets, "linux", "x86_64").0.as_deref(),
            Some("lepton-launcher-linux-x64.tar.gz")
        );
        assert_eq!(
            find_asset_for_target(&rel.assets, "macos", "aarch64").0.as_deref(),
            Some("lepton-launcher-macos-aarch64.tar.gz")
        );
    }
}
