//! Distribution and package-manager detection.

use std::fs;
use std::sync::OnceLock;

use crate::util::{has, which};

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct Environment {
    pub distro_name: String,
    pub distro_like: Vec<String>,
    pub pretty_name: String,
    pub kernel: String,
    pub desktop: String,
    pub managers: Vec<&'static str>,
    pub flatpak: bool,
    pub snap: bool,
    pub primary_pm: Option<&'static str>,
    pub privileged: Option<&'static str>,
}

pub const PM_PRIORITY: [&str; 7] = ["pacman", "apt", "dnf", "zypper", "apk", "xbps", "emerge"];

pub fn pm_label(pm: &str) -> &'static str {
    match pm {
        "pacman" => "pacman (Arch)",
        "apt" => "APT (Debian/Ubuntu)",
        "dnf" => "DNF (Fedora)",
        "zypper" => "Zypper (openSUSE)",
        "apk" => "apk (Alpine)",
        "xbps" => "XBPS (Void)",
        "emerge" => "Portage (Gentoo)",
        "flatpak" => "Flatpak",
        "snap" => "Snap",
        _ => "Unknown",
    }
}

fn pm_binary(pm: &str) -> &'static str {
    match pm {
        "pacman" => "pacman",
        "apt" => "apt-get",
        "dnf" => "dnf",
        "zypper" => "zypper",
        "apk" => "apk",
        "xbps" => "xbps-install",
        "emerge" => "emerge",
        _ => "",
    }
}

fn parse_os_release() -> Vec<(String, String)> {
    let mut values = Vec::new();
    for candidate in ["/etc/os-release", "/usr/lib/os-release"] {
        let Ok(text) = fs::read_to_string(candidate) else {
            continue;
        };
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            values.push((
                key.trim().to_string(),
                value
                    .trim()
                    .trim_matches('"')
                    .trim_matches('\'')
                    .to_string(),
            ));
        }
        break;
    }
    values
}

fn lookup<'a>(values: &'a [(String, String)], key: &str) -> &'a str {
    values
        .iter()
        .find(|(candidate, _)| candidate == key)
        .map(|(_, value)| value.as_str())
        .unwrap_or("")
}

static ENV: OnceLock<Environment> = OnceLock::new();

pub fn environment() -> &'static Environment {
    ENV.get_or_init(|| {
        let values = parse_os_release();
        let managers: Vec<&'static str> = PM_PRIORITY
            .iter()
            .copied()
            .filter(|pm| has(pm_binary(pm)))
            .collect();
        let primary_pm = managers.first().copied();
        Environment {
            distro_name: lookup(&values, "NAME").to_string(),
            managers,
            distro_like: lookup(&values, "ID_LIKE")
                .split_whitespace()
                .map(str::to_string)
                .collect(),
            pretty_name: {
                let pretty = lookup(&values, "PRETTY_NAME");
                if pretty.is_empty() {
                    lookup(&values, "NAME").to_string()
                } else {
                    pretty.to_string()
                }
            },
            kernel: read_kernel(),
            desktop: std::env::var("XDG_CURRENT_DESKTOP")
                .or_else(|_| std::env::var("DESKTOP_SESSION"))
                .unwrap_or_default(),
            flatpak: has("flatpak"),
            snap: has("snap"),
            primary_pm,
            privileged: if has("pkexec") {
                Some("pkexec")
            } else if has("sudo") {
                Some("sudo")
            } else {
                None
            },
        }
    })
}

fn read_kernel() -> String {
    fs::read_to_string("/proc/sys/kernel/osrelease")
        .map(|text| text.trim().to_string())
        .unwrap_or_else(|_| "Linux".to_string())
}

impl Environment {
    pub fn summary(&self) -> String {
        let mut bits = vec![self.pretty_name.clone()];
        if let Some(pm) = self.primary_pm {
            bits.push(pm_label(pm).to_string());
        }
        bits.join(" · ")
    }

    #[allow(dead_code)]
    pub fn is_gnome(&self) -> bool {
        self.desktop.to_lowercase().contains("gnome")
            || self.desktop.to_lowercase().contains("unity")
            || which("gnome-shell").is_some()
    }
}
