//! Optional, privacy-friendly check for newer TuxUninstaller releases on GitHub.
//!
//! This is deliberately separate from `crate::updates`, which inspects
//! installed system, Flatpak and Snap packages. This module only reads public
//! release metadata; it never downloads or installs anything.

use std::time::Duration;

use semver::Version;
use serde::Deserialize;

pub const RELEASES_PAGE: &str = "https://github.com/Loto-dev1/TuxUninstaller/releases";
pub const LATEST_RELEASE_API: &str =
    "https://api.github.com/repos/Loto-dev1/TuxUninstaller/releases/latest";
const RELEASES_LIST_API: &str =
    "https://api.github.com/repos/Loto-dev1/TuxUninstaller/releases?per_page=10";

/// Result of one successful check against the GitHub Releases API.
#[derive(Debug, Clone)]
pub struct AppUpdateCheck {
    pub current: String,
    pub latest: String,
    pub release_url: String,
    pub update_available: bool,
}

/// User-facing failure categories. Messages stay short and non-intrusive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AppUpdateError {
    Offline,
    RateLimited,
    NoRelease,
    Http(u16),
    InvalidResponse,
}

impl AppUpdateError {
    pub fn message(&self) -> String {
        match self {
            Self::Offline => {
                "Could not reach GitHub. Check your internet connection and try again.".to_string()
            }
            Self::RateLimited => {
                "GitHub's update service is rate-limited right now. Try again later.".to_string()
            }
            Self::NoRelease => "No published release was found on GitHub.".to_string(),
            Self::Http(code) => {
                format!("GitHub returned an unexpected response (HTTP {}).", code)
            }
            Self::InvalidResponse => {
                "GitHub returned release information that could not be read.".to_string()
            }
        }
    }
}

/// State shown in Settings and used to decide whether the startup banner is
/// visible.
#[derive(Debug, Clone, Default)]
pub enum AppUpdateStatus {
    #[default]
    Idle,
    Checking,
    UpToDate {
        current: String,
    },
    Available {
        current: String,
        latest: String,
        url: String,
    },
    Failed(AppUpdateError),
}

impl AppUpdateStatus {
    pub fn is_checking(&self) -> bool {
        matches!(self, Self::Checking)
    }

    pub fn available(&self) -> Option<(&str, &str, &str)> {
        match self {
            Self::Available {
                current,
                latest,
                url,
            } => Some((current, latest, url)),
            _ => None,
        }
    }
}

#[derive(Debug, Deserialize)]
struct GithubRelease {
    tag_name: String,
    #[serde(default)]
    html_url: Option<String>,
    #[serde(default)]
    draft: bool,
}

/// Format a release tag for display with a single leading `v`.
pub fn display_version(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.starts_with('v') || trimmed.starts_with('V') {
        trimmed.to_string()
    } else {
        format!("v{}", trimmed)
    }
}

/// Parse a release tag with an optional leading `v` as SemVer, including
/// pre-release identifiers (`2.0.0-beta.2` is older than `2.0.0-beta.3`).
pub fn parse_version(raw: &str) -> Option<Version> {
    let trimmed = raw.trim().trim_start_matches(['v', 'V']);
    Version::parse(trimmed).ok()
}

/// Return whether `latest` is a newer SemVer release than `current`.
#[cfg(test)]
pub fn is_newer(current: &str, latest: &str) -> Option<bool> {
    let current = parse_version(current)?;
    let latest = parse_version(latest)?;
    Some(latest > current)
}

fn user_agent() -> String {
    format!(
        "TuxUninstaller/{} (+https://github.com/Loto-dev1/TuxUninstaller)",
        env!("CARGO_PKG_VERSION")
    )
}

fn http_get(agent: &ureq::Agent, url: &str) -> Result<String, AppUpdateError> {
    let response = agent
        .get(url)
        .set("Accept", "application/vnd.github+json")
        .set("X-GitHub-Api-Version", "2022-11-28")
        .call();
    match response {
        Ok(response) => response
            .into_string()
            .map_err(|_| AppUpdateError::InvalidResponse),
        Err(ureq::Error::Status(code, _response)) => {
            if code == 429 || code == 403 {
                // Unauthenticated GitHub requests share a small hourly quota;
                // treat forbidden and throttled responses the same way.
                Err(AppUpdateError::RateLimited)
            } else if code == 404 {
                Err(AppUpdateError::NoRelease)
            } else {
                Err(AppUpdateError::Http(code))
            }
        }
        Err(ureq::Error::Transport(_)) => Err(AppUpdateError::Offline),
    }
}

fn fetch_release(agent: &ureq::Agent) -> Result<GithubRelease, AppUpdateError> {
    match http_get(agent, LATEST_RELEASE_API) {
        Ok(body) => serde_json::from_str(&body).map_err(|_| AppUpdateError::InvalidResponse),
        // GitHub's `releases/latest` endpoint ignores pre-releases. If a project
        // only has pre-releases published, fall back to the release list and
        // pick the highest SemVer entry instead of reporting "no release".
        Err(AppUpdateError::NoRelease) => {
            let body = http_get(agent, RELEASES_LIST_API)?;
            let releases: Vec<GithubRelease> =
                serde_json::from_str(&body).map_err(|_| AppUpdateError::InvalidResponse)?;
            releases
                .into_iter()
                .filter(|release| !release.draft)
                .filter_map(|release| {
                    parse_version(&release.tag_name).map(|version| (version, release))
                })
                .max_by(|left, right| left.0.cmp(&right.0))
                .map(|(_, release)| release)
                .ok_or(AppUpdateError::NoRelease)
        }
        Err(error) => Err(error),
    }
}

/// Check GitHub for the latest public TuxUninstaller release.
///
/// Network and TLS errors are mapped to concise, non-fatal categories so the
/// UI never shows raw transport diagnostics.
pub fn check_app_update() -> Result<AppUpdateCheck, AppUpdateError> {
    let current_raw = env!("CARGO_PKG_VERSION").to_string();
    let current = parse_version(&current_raw).ok_or(AppUpdateError::InvalidResponse)?;
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(6))
        .timeout_read(Duration::from_secs(8))
        .user_agent(&user_agent())
        .build();
    let release = fetch_release(&agent)?;
    let latest = parse_version(&release.tag_name).ok_or(AppUpdateError::InvalidResponse)?;
    let release_url = release
        .html_url
        .filter(|url| url.starts_with("https://github.com/Loto-dev1/TuxUninstaller/"))
        .unwrap_or_else(|| RELEASES_PAGE.to_string());
    Ok(AppUpdateCheck {
        current: current_raw,
        latest: release.tag_name.trim().to_string(),
        release_url,
        update_available: latest > current,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prerelease_versions_compare_without_false_updates() {
        assert_eq!(is_newer("2.0.0-beta.3", "v2.0.0-beta.2"), Some(false));
        assert_eq!(is_newer("2.0.0-beta.2", "v2.0.0-beta.3"), Some(true));
        assert_eq!(is_newer("2.0.0-beta.3", "2.0.0-beta.3"), Some(false));
        assert_eq!(is_newer("2.0.0-beta.9", "2.0.0-beta.10"), Some(true));
        assert_eq!(is_newer("2.0.0-beta.3", "2.0.0"), Some(true));
        assert_eq!(is_newer("2.0.0", "2.0.0-beta.4"), Some(false));
        assert_eq!(is_newer("2.0.0", "2.0.1"), Some(true));
        assert_eq!(is_newer("2.0.0", "not-a-version"), None);
    }

    #[test]
    fn display_version_adds_one_v_prefix() {
        assert_eq!(display_version("2.0.0-beta.3"), "v2.0.0-beta.3");
        assert_eq!(display_version("v2.0.0-beta.3"), "v2.0.0-beta.3");
    }

    #[test]
    fn parses_versions_with_or_without_v_prefix() {
        assert_eq!(
            parse_version("v2.0.0-beta.3").map(|value| value.to_string()),
            Some("2.0.0-beta.3".to_string())
        );
        assert_eq!(
            parse_version("2.0.0-beta.3").map(|value| value.to_string()),
            Some("2.0.0-beta.3".to_string())
        );
    }

    #[test]
    #[ignore = "requires network access to api.github.com"]
    fn live_github_release_check_works() {
        let result = check_app_update();
        assert!(result.is_ok(), "live check failed: {result:?}");
    }

    #[test]
    fn error_messages_are_clean_and_actionable() {
        assert!(AppUpdateError::Offline.message().contains("internet"));
        assert!(AppUpdateError::RateLimited
            .message()
            .contains("rate-limited"));
        assert!(AppUpdateError::NoRelease.message().contains("release"));
        assert!(AppUpdateError::Http(500).message().contains("500"));
    }
}
