//! Persistent settings and the local action history.

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

use crate::theme::ThemeMode;
use crate::util::{app_config_dir, app_state_dir, history_file, write_atomic};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub use_trash: bool,
    pub confirm_deletions: bool,
    pub show_protected: bool,
    pub allow_dependencies: bool,
    pub delete_sound: bool,
    pub theme: ThemeMode,
    pub check_updates_on_startup: bool,
    pub last_page: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            use_trash: true,
            confirm_deletions: true,
            show_protected: false,
            allow_dependencies: false,
            delete_sound: false,
            theme: ThemeMode::System,
            check_updates_on_startup: false,
            last_page: "applications".to_string(),
        }
    }
}

impl Settings {
    pub fn path() -> PathBuf {
        app_config_dir().join("settings.json")
    }

    pub fn load() -> Self {
        let Ok(text) = fs::read_to_string(Self::path()) else {
            return Self::default();
        };
        serde_json::from_str(&text).unwrap_or_default()
    }

    pub fn save(&self) {
        if let Ok(text) = serde_json::to_vec_pretty(self) {
            let _ = write_atomic(&Self::path(), &text);
        }
    }

    pub fn reset(&mut self) {
        *self = Self::default();
        self.save();
    }
}

/// Turn the stored UTC timestamp into a compact, readable form.
pub fn pretty_time(value: &str) -> String {
    let bytes = value.as_bytes();
    if bytes.len() >= 16 {
        format!("{} {}", &value[..10], &value[11..16])
    } else if value.is_empty() {
        "-".to_string()
    } else {
        value.to_string()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub time: String,
    pub action: String,
    pub target: String,
    #[serde(default)]
    pub detail: String,
    #[serde(default = "default_true")]
    pub success: bool,
}

fn default_true() -> bool {
    true
}

pub fn add_history(action: &str, target: &str, detail: &str, success: bool) {
    let entry = HistoryEntry {
        time: timestamp(),
        action: action.to_string(),
        target: target.to_string(),
        detail: detail.chars().take(2000).collect(),
        success,
    };
    let _ = fs::create_dir_all(app_state_dir());
    if let Ok(mut line) = serde_json::to_string(&entry) {
        line.push('\n');
        use std::io::Write;
        if let Ok(mut file) = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(history_file())
        {
            let _ = file.write_all(line.as_bytes());
        }
    }
}

pub fn load_history(limit: usize) -> Vec<HistoryEntry> {
    let Ok(text) = fs::read_to_string(history_file()) else {
        return Vec::new();
    };
    let mut entries: Vec<HistoryEntry> = text
        .lines()
        .filter_map(|line| serde_json::from_str::<HistoryEntry>(line).ok())
        .collect();
    if entries.len() > limit {
        entries = entries.split_off(entries.len() - limit);
    }
    entries.reverse();
    entries
}

pub fn clear_history() -> bool {
    fs::remove_file(history_file()).is_ok() || !history_file().exists()
}

pub fn timestamp() -> String {
    // A compact, sortable UTC timestamp; no extra time crate needed.
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let (year, month, day, hour, minute, second) = civil_from_unix(now);
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
        year, month, day, hour, minute, second
    )
}

fn civil_from_unix(secs: u64) -> (i64, u32, u32, u32, u32, u32) {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    let year = if m <= 2 { y + 1 } else { y };
    (
        year,
        m as u32,
        d as u32,
        (rem / 3600) as u32,
        ((rem % 3600) / 60) as u32,
        (rem % 60) as u32,
    )
}
