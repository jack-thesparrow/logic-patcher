//! Check-only GitHub Releases updater.
//!
//! Queries the GitHub Releases API in a blocking background thread via `ureq`
//! and surfaces a download/release URL without performing privileged installs.

use crate::state::UpdateStatus;
use serde::Deserialize;
use std::time::Duration;

const RELEASES_API_URL: &str =
    "https://api.github.com/repos/jack-thesparrow/logic-patcher/releases/latest";

#[derive(Debug, Deserialize)]
struct ReleasePayload {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    assets: Vec<ReleaseAsset>,
}

#[derive(Debug, Deserialize)]
struct ReleaseAsset {
    name: String,
    browser_download_url: String,
}

/// Check GitHub Releases for a version newer than `current_version`.
pub fn check_for_updates(current_version: &str) -> UpdateStatus {
    match fetch_latest_release(current_version) {
        Ok(status) => status,
        Err(err) => UpdateStatus::Failed(format!("{err}")),
    }
}

/// Why an update check failed. Display wording reproduces the previous
/// anyhow context chains (context message, colon, source error).
#[derive(Debug)]
pub(crate) enum FetchError {
    /// Querying the Releases API failed.
    Query(ureq::Error),
    /// Reading the response body failed.
    Read(ureq::Error),
    /// The response was not valid release JSON.
    InvalidJson(serde_json::Error),
}

impl std::fmt::Display for FetchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FetchError::Query(e) => write!(f, "failed to query GitHub Releases: {e}"),
            FetchError::Read(e) => {
                write!(f, "failed to read GitHub Releases response: {e}")
            }
            FetchError::InvalidJson(e) => write!(f, "invalid GitHub Releases JSON: {e}"),
        }
    }
}

impl std::error::Error for FetchError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            FetchError::Query(e) | FetchError::Read(e) => Some(e),
            FetchError::InvalidJson(e) => Some(e),
        }
    }
}

/// Upper bound on one update check, so a stalled network cannot leave the
/// background thread (and the "checking" state) hanging forever.
const CHECK_TIMEOUT: Duration = Duration::from_secs(10);

fn fetch_latest_release(current_version: &str) -> Result<UpdateStatus, FetchError> {
    let user_agent = format!("logic-patcher-gui/{current_version}");
    let agent = ureq::Agent::new_with_config(
        ureq::Agent::config_builder()
            .timeout_global(Some(CHECK_TIMEOUT))
            .build(),
    );
    let body = agent
        .get(RELEASES_API_URL)
        .header("User-Agent", &user_agent)
        .header("Accept", "application/vnd.github+json")
        .call()
        .map_err(FetchError::Query)?
        .body_mut()
        .read_to_string()
        .map_err(FetchError::Read)?;

    evaluate_release_json(
        &body,
        current_version,
        std::env::consts::OS,
        std::env::consts::ARCH,
    )
}

/// Parse a GitHub release JSON payload and compare it against `current_version`.
pub(crate) fn evaluate_release_json(
    json: &str,
    current_version: &str,
    os: &str,
    arch: &str,
) -> Result<UpdateStatus, FetchError> {
    let payload: ReleasePayload = serde_json::from_str(json).map_err(FetchError::InvalidJson)?;

    if is_newer_version(&payload.tag_name, current_version) {
        let asset_url = select_platform_asset(&payload.assets, os, arch)
            .map(|asset| asset.browser_download_url.clone());
        Ok(UpdateStatus::Available {
            version: payload.tag_name,
            release_url: payload.html_url,
            asset_url,
        })
    } else {
        Ok(UpdateStatus::UpToDate)
    }
}

/// Compare two `vX.Y.Z` or `X.Y.Z` version strings numerically.
pub(crate) fn is_newer_version(latest: &str, current: &str) -> bool {
    let parse = |s: &str| -> Option<(u64, u64, u64)> {
        let trimmed = s.trim().trim_start_matches('v');
        let core = trimmed.split('-').next()?;
        let mut parts = core.split('.');
        let major = parts.next()?.parse().ok()?;
        let minor = parts.next()?.parse().ok()?;
        let patch = parts.next()?.parse().ok()?;
        Some((major, minor, patch))
    };

    match (parse(latest), parse(current)) {
        (Some(l), Some(c)) => l > c,
        _ => false,
    }
}

fn select_platform_asset<'a>(
    assets: &'a [ReleaseAsset],
    os: &str,
    arch: &str,
) -> Option<&'a ReleaseAsset> {
    match os {
        "linux" => {
            let deb_arch = match arch {
                "x86_64" => "amd64",
                "aarch64" => "arm64",
                other => other,
            };
            assets
                .iter()
                .find(|a| a.name.ends_with(&format!("_{deb_arch}.deb")))
                .or_else(|| assets.iter().find(|a| a.name.ends_with(".deb")))
        }
        "windows" => assets
            .iter()
            .find(|a| a.name.contains("gui") && a.name.ends_with(".exe"))
            .or_else(|| assets.iter().find(|a| a.name.ends_with(".exe"))),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_comparison_handles_v_prefix() {
        assert!(is_newer_version("v0.2.0", "0.1.0"));
        assert!(is_newer_version("1.0.0", "v0.9.9"));
        assert!(!is_newer_version("v0.1.0", "0.1.0"));
        assert!(!is_newer_version("0.1.0", "0.2.0"));
    }

    #[test]
    fn evaluates_release_json_and_picks_platform_asset() {
        let json = r#"{
            "tag_name": "v0.2.0",
            "html_url": "https://github.com/jack-thesparrow/logic-patcher/releases/tag/v0.2.0",
            "assets": [
                {
                    "name": "logic-patcher_0.2.0_amd64.deb",
                    "browser_download_url": "https://example.com/logic-patcher_0.2.0_amd64.deb"
                },
                {
                    "name": "logic-patcher-gui-windows-x86_64.exe",
                    "browser_download_url": "https://example.com/logic-patcher-gui-windows-x86_64.exe"
                }
            ]
        }"#;

        let linux = evaluate_release_json(json, "0.1.0", "linux", "x86_64").unwrap();
        assert_eq!(
            linux,
            UpdateStatus::Available {
                version: "v0.2.0".into(),
                release_url: "https://github.com/jack-thesparrow/logic-patcher/releases/tag/v0.2.0"
                    .into(),
                asset_url: Some("https://example.com/logic-patcher_0.2.0_amd64.deb".into()),
            }
        );

        let win = evaluate_release_json(json, "0.1.0", "windows", "x86_64").unwrap();
        assert_eq!(
            win,
            UpdateStatus::Available {
                version: "v0.2.0".into(),
                release_url: "https://github.com/jack-thesparrow/logic-patcher/releases/tag/v0.2.0"
                    .into(),
                asset_url: Some("https://example.com/logic-patcher-gui-windows-x86_64.exe".into()),
            }
        );

        let up_to_date = evaluate_release_json(json, "0.2.0", "linux", "x86_64").unwrap();
        assert_eq!(up_to_date, UpdateStatus::UpToDate);
    }
}
