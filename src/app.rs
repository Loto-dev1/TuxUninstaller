//! Application state, navigation, background jobs and dialogs.

use std::collections::HashSet;
use std::path::Path;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui;
use egui::{Align, Align2, Color32, CornerRadius, FontId, Layout, Margin, RichText, Stroke};

use crate::cleanup::{run_cleanup, CleanupTarget};
use crate::detect::{environment, pm_label};
use crate::extensions::{remove_extension, set_extension_enabled, ExtensionEntry};
use crate::icons::IconCache;
use crate::leftovers::{delete_leftovers, Leftover};
use crate::packages::{
    scan_applications, uninstall_application_with, uninstall_cleanup_paths, uninstall_preview,
    AppEntry, ScanResult, Source,
};
use crate::settings::{add_history, clear_history, load_history, HistoryEntry, Settings};
use crate::startup::{
    delete_autostart, list_startup_entries, set_autostart_enabled, set_service_enabled,
    StartupEntry, StartupKind,
};
use crate::ui::common::{
    accent_text, destructive_confirm_button, icon_tile, muted, page_background, primary_button,
    semibold, strong_text, subtle_button,
};
use crate::updates::{check_updates, update_all, UpdateEntry, UpdateResult};
use crate::util::{ensure_dir, euid, has, human_size, open_path};
/// A warm copper accent, used for selection and state rather than for every
/// button. It reads well on both paper-white and charcoal surfaces.
pub const ACCENT: Color32 = Color32::from_rgb(177, 96, 28);
pub const SUCCESS: Color32 = Color32::from_rgb(63, 125, 92);
pub const DANGER: Color32 = Color32::from_rgb(190, 63, 74);
pub const WARNING: Color32 = Color32::from_rgb(178, 124, 32);

fn accent_text_of(dark: bool) -> Color32 {
    if dark {
        ACCENT.gamma_multiply(1.28)
    } else {
        ACCENT.gamma_multiply(0.82)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Applications,
    Startup,
    Extensions,
    Leftovers,
    Cleanup,
    Updates,
    History,
    Settings,
}

impl Page {
    pub const ALL: [Page; 8] = [
        Page::Applications,
        Page::Startup,
        Page::Extensions,
        Page::Leftovers,
        Page::Cleanup,
        Page::Updates,
        Page::History,
        Page::Settings,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Self::Applications => "applications",
            Self::Startup => "startup",
            Self::Extensions => "extensions",
            Self::Leftovers => "leftovers",
            Self::Cleanup => "cleanup",
            Self::Updates => "updates",
            Self::History => "history",
            Self::Settings => "settings",
        }
    }

    pub fn from_key(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|page| page.key() == value)
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Applications => "Applications",
            Self::Startup => "Startup",
            Self::Extensions => "Extensions",
            Self::Leftovers => "Leftovers",
            Self::Cleanup => "Cleanup",
            Self::Updates => "Updates",
            Self::History => "History",
            Self::Settings => "Settings",
        }
    }

    pub fn subtitle(self) -> &'static str {
        match self {
            Self::Applications => "Installed programs and safe removal",
            Self::Startup => "Autostart entries and user services",
            Self::Extensions => "GNOME Shell and editor extensions",
            Self::Leftovers => "User data left behind by removed applications",
            Self::Cleanup => "Caches and trash that can be reclaimed safely",
            Self::Updates => "Available system, Flatpak and Snap updates",
            Self::History => "What TuxUninstaller changed on your system",
            Self::Settings => "Safety options and system information",
        }
    }

    pub fn has_refresh(self) -> bool {
        !matches!(self, Self::Settings)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SourceFilter {
    #[default]
    All,
    System,
    Flatpak,
    Snap,
    AppImage,
    Local,
}

impl SourceFilter {
    pub const ALL: [SourceFilter; 6] = [
        SourceFilter::All,
        SourceFilter::System,
        SourceFilter::Flatpak,
        SourceFilter::Snap,
        SourceFilter::AppImage,
        SourceFilter::Local,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All sources",
            Self::System => "System",
            Self::Flatpak => "Flatpak",
            Self::Snap => "Snap",
            Self::AppImage => "AppImage",
            Self::Local => "Local",
        }
    }

    pub(crate) fn matches(self, source: Source) -> bool {
        match self {
            Self::All => true,
            Self::System => source == Source::System,
            Self::Flatpak => source == Source::Flatpak,
            Self::Snap => source == Source::Snap,
            Self::AppImage => source == Source::AppImage,
            Self::Local => source == Source::Local,
        }
    }
}

#[derive(Default)]
pub struct AppListState {
    pub items: Vec<AppEntry>,
    pub hidden_protected: usize,
    pub warnings: Vec<String>,
    pub loading: bool,
    pub loaded: bool,
    pub error: Option<String>,
    pub query: String,
    pub source: SourceFilter,
    pub expanded: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum StartupFilter {
    #[default]
    All,
    Enabled,
    Disabled,
}

impl StartupFilter {
    pub const ALL: [Self; 3] = [Self::All, Self::Enabled, Self::Disabled];

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Enabled => "Active",
            Self::Disabled => "Disabled",
        }
    }

    pub fn matches(self, enabled: bool) -> bool {
        match self {
            Self::All => true,
            Self::Enabled => enabled,
            Self::Disabled => !enabled,
        }
    }
}

#[derive(Default)]
pub struct StartupState {
    pub items: Vec<StartupEntry>,
    pub loading: bool,
    pub loaded: bool,
    pub error: Option<String>,
    pub query: String,
    pub filter: StartupFilter,
}

#[derive(Default)]
pub struct ExtensionState {
    pub items: Vec<ExtensionEntry>,
    pub loading: bool,
    pub loaded: bool,
    pub error: Option<String>,
    pub query: String,
}

#[derive(Default)]
pub struct LeftoverState {
    pub items: Vec<Leftover>,
    pub loading: bool,
    pub loaded: bool,
    pub error: Option<String>,
    pub query: String,
    pub show_all: bool,
    pub selected: HashSet<String>,
}

#[derive(Default)]
pub struct CleanupState {
    pub targets: Vec<CleanupTarget>,
    pub loading: bool,
    pub loaded: bool,
    pub error: Option<String>,
    pub selected: HashSet<String>,
}

#[derive(Default)]
pub struct UpdateState {
    pub entries: Vec<UpdateEntry>,
    pub errors: Vec<String>,
    pub checked_at: String,
    pub loading: bool,
    pub loaded: bool,
    pub error: Option<String>,
    pub installing: bool,
}

#[derive(Default)]
pub struct HistoryState {
    pub entries: Vec<HistoryEntry>,
    pub loading: bool,
    pub loaded: bool,
    pub error: Option<String>,
}

pub enum Msg {
    Apps(Result<ScanResult, String>),
    Startup(Result<Vec<StartupEntry>, String>),
    Extensions(Result<Vec<ExtensionEntry>, String>),
    Leftovers(Result<Vec<Leftover>, String>),
    Cleanup(Result<Vec<CleanupTarget>, String>),
    Updates(Result<UpdateResult, String>),
    History(Result<Vec<HistoryEntry>, String>),
    Action {
        page: Page,
        label: String,
        result: Result<String, String>,
    },
}

pub enum Dialog {
    Confirm {
        title: String,
        body: String,
        confirm: String,
        destructive: bool,
        action: PendingAction,
    },
    Password {
        action: PendingAction,
        input: String,
    },
    Info {
        title: String,
        body: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastKind {
    Success,
    Error,
}

pub struct Toast {
    pub text: String,
    pub kind: ToastKind,
    pub at: Instant,
}

pub enum PendingAction {
    Uninstall(AppEntry),
    StartupToggle(StartupEntry, bool),
    StartupDelete(StartupEntry),
    ExtensionToggle(ExtensionEntry, bool),
    ExtensionRemove(ExtensionEntry),
    Leftovers(Vec<Leftover>),
    Cleanup(Vec<CleanupTarget>),
    UpdateAll(Vec<UpdateEntry>),
    ClearHistory,
    ResetSettings,
}

impl PendingAction {
    fn page(&self) -> Page {
        match self {
            Self::Uninstall(_) => Page::Applications,
            Self::StartupToggle(_, _) | Self::StartupDelete(_) => Page::Startup,
            Self::ExtensionToggle(_, _) | Self::ExtensionRemove(_) => Page::Extensions,
            Self::Leftovers(_) => Page::Leftovers,
            Self::Cleanup(_) => Page::Cleanup,
            Self::UpdateAll(_) => Page::Updates,
            Self::ClearHistory => Page::History,
            Self::ResetSettings => Page::Settings,
        }
    }

    fn is_destructive(&self) -> bool {
        !matches!(
            self,
            Self::StartupToggle(_, _) | Self::ExtensionToggle(_, _)
        )
    }

    fn requires_root(&self) -> bool {
        match self {
            Self::Uninstall(app) => match app.source {
                Source::System => true,
                Source::Snap => true,
                Source::Flatpak => app.installation == "system",
                Source::AppImage | Source::Local => false,
            },
            Self::Cleanup(targets) => targets.iter().any(|target| target.requires_root),
            Self::UpdateAll(entries) => {
                let env = environment();
                entries.iter().any(|entry| {
                    entry.source == "Snap"
                        || (entry.source == "Flatpak" && entry.installation == "system")
                        || env
                            .primary_pm
                            .map(|pm| entry.source == pm_label(pm))
                            .unwrap_or(false)
                })
            }
            _ => false,
        }
    }

    fn title(&self) -> String {
        match self {
            Self::Uninstall(app) => format!("Remove {}?", app.name),
            Self::StartupToggle(entry, _) => entry.name.clone(),
            Self::StartupDelete(entry) => format!("Remove autostart entry \"{}\"?", entry.name),
            Self::ExtensionToggle(entry, _) => entry.name.clone(),
            Self::ExtensionRemove(entry) => format!("Remove extension \"{}\"?", entry.name),
            Self::Leftovers(_) => "Remove leftover folders?".to_string(),
            Self::Cleanup(_) => "Run cleanup?".to_string(),
            Self::UpdateAll(entries) => format!("Install {} updates?", entries.len()),
            Self::ClearHistory => "Clear history?".to_string(),
            Self::ResetSettings => "Reset settings?".to_string(),
        }
    }

    fn body(&self, use_trash: bool) -> String {
        match self {
            Self::Uninstall(app) => {
                let mut body = if let Some(package) = &app.package {
                    format!(
                        "The {} package \"{}\" will be removed with the official package manager.\n\nCommand:\n{}",
                        app.source.label(),
                        package,
                        uninstall_preview(app)
                    )
                } else {
                    format!("This entry will be removed:\n\n{}", uninstall_preview(app))
                };

                let cleanup = uninstall_cleanup_paths(app);
                if !cleanup.is_empty() {
                    body.push_str(&format!(
                        "\n\n{} personal app data item(s) will be {}:\n",
                        cleanup.len(),
                        if use_trash {
                            "moved to the trash"
                        } else {
                            "deleted permanently"
                        }
                    ));
                    for path in cleanup.iter().take(8) {
                        body.push_str(&format!("  \u{2022} {}\n", pretty_user_path(path)));
                    }
                    if cleanup.len() > 8 {
                        body.push_str(&format!("  ... and {} more\n", cleanup.len() - 8));
                    }
                }

                body.push_str(match app.source {
                    Source::System => "\n\nThe package manager removes the installed program and unneeded dependencies from system directories. TuxUninstaller only touches the user-owned files listed above. Protected packages and system components are never removed.",
                    Source::Flatpak | Source::Snap => "\n\nThe sandboxed application is removed by its official tool. Personal data listed above is handled separately and only for this application.",
                    Source::AppImage => "\n\nOnly this AppImage and its own user files are removed. Other applications and system folders are not touched.",
                    Source::Local => "\n\nOnly this launcher, its local program file and the user folders listed above are touched. Files in /usr, /opt or other system locations are never deleted directly.",
                });
                body
            }
            Self::StartupDelete(_) => {
                "The entry is moved to the trash and will no longer start at login.".to_string()
            }
            Self::ExtensionRemove(entry) => format!(
                "\"{}\" is moved to the trash. You can restore it from there if needed.",
                entry.name
            ),
            Self::StartupToggle(_, _) | Self::ExtensionToggle(_, _) => String::new(),
            Self::Leftovers(items) => {
                let total: u64 = items.iter().map(|item| item.size).sum();
                format!(
                    "{} folders with a total of {} will be {}.",
                    items.len(),
                    human_size(total),
                    if use_trash {
                        "moved to the trash"
                    } else {
                        "deleted permanently"
                    }
                )
            }
            Self::Cleanup(targets) => {
                let total: u64 = targets.iter().map(|target| target.size).sum();
                format!(
                    "{} selected targets with a total of {} will be cleaned. Caches are recreated automatically; files in the trash are deleted permanently. Installed programs are not affected.",
                    targets.len(),
                    human_size(total)
                )
            }
            Self::UpdateAll(entries) => {
                let sources: HashSet<&str> =
                    entries.iter().map(|entry| entry.source.as_str()).collect();
                format!(
                    "The official update commands will run for: {}.\n\nAdministrator authentication may be requested. Do not close the application while updates are running.",
                    sources.into_iter().collect::<Vec<_>>().join(", ")
                )
            }
            Self::ClearHistory => {
                "All logged activities are removed. Installed applications and your files stay unchanged."
                    .to_string()
            }
            Self::ResetSettings => {
                "Safety options return to their defaults. Your history and files stay unchanged."
                    .to_string()
            }
        }
    }

    fn confirm_label(&self) -> &'static str {
        match self {
            Self::Uninstall(_) => "Remove",
            Self::StartupDelete(_) => "Remove entry",
            Self::ExtensionRemove(_) => "Remove extension",
            Self::Leftovers(_) => "Remove",
            Self::Cleanup(_) => "Run cleanup",
            Self::UpdateAll(_) => "Install updates",
            Self::ClearHistory => "Clear history",
            Self::ResetSettings => "Reset",
            Self::StartupToggle(_, _) | Self::ExtensionToggle(_, _) => "Apply",
        }
    }

    fn success_label(&self) -> &'static str {
        match self {
            Self::Uninstall(_) => "Application removed",
            Self::StartupToggle(_, _) | Self::StartupDelete(_) => "Startup entry updated",
            Self::ExtensionToggle(_, _) | Self::ExtensionRemove(_) => "Extension updated",
            Self::Leftovers(_) => "Leftovers removed",
            Self::Cleanup(_) => "Cleanup finished",
            Self::UpdateAll(_) => "Updates installed",
            Self::ClearHistory => "History cleared",
            Self::ResetSettings => "Settings reset",
        }
    }
}

pub struct TuxApp {
    pub settings: Settings,
    pub page: Page,
    pub apps: AppListState,
    pub startup: StartupState,
    pub extensions: ExtensionState,
    pub leftovers: LeftoverState,
    pub cleanup: CleanupState,
    pub updates: UpdateState,
    pub history: HistoryState,
    pub dialog: Option<Dialog>,
    pub toast: Option<Toast>,
    pub busy: usize,
    pub env_summary: String,
    pub pm_summary: String,
    pub privilege_summary: String,
    pub icons: IconCache,
    style_applied: bool,
    icon_sent: bool,
    shown_page: Option<Page>,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    ctx: egui::Context,
}

impl TuxApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let settings = Settings::load();
        let page = Page::from_key(&settings.last_page).unwrap_or(Page::Applications);
        let env = environment();
        let (tx, rx) = channel();
        let mut app = Self {
            page,
            settings,
            apps: AppListState::default(),
            startup: StartupState::default(),
            extensions: ExtensionState::default(),
            leftovers: LeftoverState::default(),
            cleanup: CleanupState::default(),
            updates: UpdateState::default(),
            history: HistoryState::default(),
            dialog: None,
            toast: None,
            busy: 0,
            env_summary: env.summary(),
            pm_summary: env
                .primary_pm
                .map(|pm| pm_label(pm).to_string())
                .unwrap_or_else(|| "No supported package manager".to_string()),
            privilege_summary: match env.privileged {
                Some("pkexec") => "pkexec (Polkit)".to_string(),
                Some("sudo") => "sudo (password)".to_string(),
                _ => "Unavailable".to_string(),
            },
            icons: IconCache::new(),
            style_applied: false,
            icon_sent: false,
            shown_page: None,
            tx,
            rx,
            ctx: cc.egui_ctx.clone(),
        };
        app.apply_style();
        app
    }

    fn spawn<F>(&self, job: F)
    where
        F: FnOnce() -> Msg + Send + 'static,
    {
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let message = job();
            let _ = tx.send(message);
            ctx.request_repaint();
        });
    }

    pub fn navigate(&mut self, page: Page) {
        if self.page != page {
            self.page = page;
            self.settings.last_page = page.key().to_string();
            self.settings.save();
        }
    }

    pub fn toast(&mut self, text: impl Into<String>, kind: ToastKind) {
        self.toast = Some(Toast {
            text: text.into(),
            kind,
            at: Instant::now(),
        });
    }

    // -- scanning ---------------------------------------------------------

    pub fn start_apps_scan(&mut self) {
        if self.apps.loading {
            return;
        }
        self.apps.loading = true;
        self.apps.error = None;
        let settings = self.settings.clone();
        self.spawn(move || Msg::Apps(Ok(scan_applications(&settings))));
    }

    pub fn start_startup_scan(&mut self) {
        if self.startup.loading {
            return;
        }
        self.startup.loading = true;
        self.startup.error = None;
        self.spawn(move || Msg::Startup(Ok(list_startup_entries())));
    }

    pub fn start_extension_scan(&mut self) {
        if self.extensions.loading {
            return;
        }
        self.extensions.loading = true;
        self.extensions.error = None;
        self.spawn(move || Msg::Extensions(Ok(crate::extensions::list_extensions())));
    }

    pub fn start_leftover_scan(&mut self) {
        if self.leftovers.loading {
            return;
        }
        self.leftovers.loading = true;
        self.leftovers.error = None;
        self.spawn(move || Msg::Leftovers(Ok(crate::leftovers::scan_leftovers())));
    }

    pub fn start_cleanup_scan(&mut self) {
        if self.cleanup.loading {
            return;
        }
        self.cleanup.loading = true;
        self.cleanup.error = None;
        self.spawn(move || Msg::Cleanup(Ok(crate::cleanup::list_cleanup_targets())));
    }

    pub fn start_update_check(&mut self) {
        if self.updates.loading {
            return;
        }
        self.updates.loading = true;
        self.updates.error = None;
        self.spawn(move || Msg::Updates(Ok(check_updates())));
    }

    pub fn start_history_load(&mut self) {
        if self.history.loading {
            return;
        }
        self.history.loading = true;
        self.history.error = None;
        self.spawn(move || Msg::History(Ok(load_history(500))));
    }

    pub fn refresh_page(&mut self, page: Page) {
        match page {
            Page::Applications => self.start_apps_scan(),
            Page::Startup => self.start_startup_scan(),
            Page::Extensions => self.start_extension_scan(),
            Page::Leftovers => self.start_leftover_scan(),
            Page::Cleanup => self.start_cleanup_scan(),
            Page::Updates => self.start_update_check(),
            Page::History => self.start_history_load(),
            Page::Settings => {}
        }
    }

    pub fn ensure_page_loaded(&mut self, page: Page) {
        match page {
            Page::Applications if !self.apps.loaded && !self.apps.loading => self.start_apps_scan(),
            Page::Startup if !self.startup.loaded && !self.startup.loading => {
                self.start_startup_scan()
            }
            Page::Extensions if !self.extensions.loaded && !self.extensions.loading => {
                self.start_extension_scan()
            }
            Page::Leftovers if !self.leftovers.loaded && !self.leftovers.loading => {
                self.start_leftover_scan()
            }
            Page::Cleanup if !self.cleanup.loaded && !self.cleanup.loading => {
                self.start_cleanup_scan()
            }
            Page::Updates if !self.updates.loaded && !self.updates.loading => {
                self.start_update_check()
            }
            Page::History if !self.history.loaded && !self.history.loading => {
                self.start_history_load()
            }
            _ => {}
        }
    }

    // -- actions ----------------------------------------------------------

    pub fn request_action(&mut self, action: PendingAction) {
        if self.settings.confirm_deletions && action.is_destructive() {
            self.dialog = Some(Dialog::Confirm {
                title: action.title(),
                body: action.body(self.settings.use_trash),
                confirm: action.confirm_label().to_string(),
                destructive: action.is_destructive(),
                action,
            });
        } else {
            self.begin_action(action);
        }
    }

    pub fn begin_action(&mut self, action: PendingAction) {
        if matches!(action, PendingAction::ResetSettings) {
            self.reset_settings();
            return;
        }
        if action.requires_root() && euid() != 0 && !has("pkexec") {
            if has("sudo") {
                self.dialog = Some(Dialog::Password {
                    action,
                    input: String::new(),
                });
            } else {
                self.dialog = Some(Dialog::Info {
                    title: "Authentication unavailable".to_string(),
                    body: "This action needs administrator rights, but neither pkexec (Polkit) nor sudo was found. Install polkit or run TuxUninstaller from a terminal with sudo."
                        .to_string(),
                });
            }
            return;
        }
        self.run_action(action, None);
    }

    fn run_action(&mut self, action: PendingAction, password: Option<String>) {
        self.dialog = None;
        self.busy += 1;
        let settings = self.settings.clone();
        self.spawn(move || {
            let page = action.page();
            let label = action.success_label().to_string();
            let result = execute_action(action, &settings, password.as_deref());
            Msg::Action {
                page,
                label,
                result,
            }
        });
    }

    fn reset_settings(&mut self) {
        self.settings.reset();
        self.style_applied = false;
        self.dialog = None;
        self.toast("Settings reset.", ToastKind::Success);
        self.start_apps_scan();
        if self.page == Page::Leftovers {
            self.start_leftover_scan();
        }
    }

    fn handle(&mut self, message: Msg) {
        match &message {
            Msg::Apps(_) => self.apps.loading = false,
            Msg::Startup(_) => self.startup.loading = false,
            Msg::Extensions(_) => self.extensions.loading = false,
            Msg::Leftovers(_) => self.leftovers.loading = false,
            Msg::Cleanup(_) => self.cleanup.loading = false,
            Msg::Updates(_) => self.updates.loading = false,
            Msg::History(_) => self.history.loading = false,
            Msg::Action { .. } => {}
        }
        match message {
            Msg::Apps(result) => match result {
                Ok(scan) => {
                    self.apps.items = scan.apps;
                    self.apps.hidden_protected = scan.hidden_protected;
                    self.apps.warnings = scan.warnings;
                    self.apps.error = None;
                    self.apps.loaded = true;
                }
                Err(err) => self.apps.error = Some(err),
            },
            Msg::Startup(result) => match result {
                Ok(items) => {
                    self.startup.items = items;
                    self.startup.error = None;
                    self.startup.loaded = true;
                }
                Err(err) => self.startup.error = Some(err),
            },
            Msg::Extensions(result) => match result {
                Ok(items) => {
                    self.extensions.items = items;
                    self.extensions.error = None;
                    self.extensions.loaded = true;
                }
                Err(err) => self.extensions.error = Some(err),
            },
            Msg::Leftovers(result) => match result {
                Ok(items) => {
                    self.leftovers
                        .selected
                        .retain(|key| items.iter().any(|item| &item.key == key));
                    self.leftovers.items = items;
                    self.leftovers.error = None;
                    self.leftovers.loaded = true;
                }
                Err(err) => self.leftovers.error = Some(err),
            },
            Msg::Cleanup(result) => match result {
                Ok(targets) => {
                    self.cleanup
                        .selected
                        .retain(|key| targets.iter().any(|target| &target.key == key));
                    self.cleanup.targets = targets;
                    self.cleanup.error = None;
                    self.cleanup.loaded = true;
                }
                Err(err) => self.cleanup.error = Some(err),
            },
            Msg::Updates(result) => match result {
                Ok(updates) => {
                    self.updates.entries = updates.entries;
                    self.updates.errors = updates.errors;
                    self.updates.checked_at = updates.checked_at;
                    self.updates.error = None;
                    self.updates.loaded = true;
                }
                Err(err) => self.updates.error = Some(err),
            },
            Msg::History(result) => match result {
                Ok(entries) => {
                    self.history.entries = entries;
                    self.history.error = None;
                    self.history.loaded = true;
                }
                Err(err) => self.history.error = Some(err),
            },
            Msg::Action {
                page,
                label,
                result,
            } => {
                self.busy = self.busy.saturating_sub(1);
                match result {
                    Ok(detail) => {
                        let text = if detail.trim().is_empty() {
                            label
                        } else {
                            format!("{} - {}", label, first_line(&detail))
                        };
                        self.toast(text, ToastKind::Success);
                    }
                    Err(err) => {
                        self.dialog = Some(Dialog::Info {
                            title: "Action failed".to_string(),
                            body: err,
                        });
                    }
                }
                if page == Page::Updates {
                    self.updates.installing = false;
                }
                self.refresh_page(page);
            }
        }
    }

    // -- styling ----------------------------------------------------------

    fn apply_style(&mut self) {
        if self.style_applied {
            return;
        }
        self.style_applied = true;
        let ctx = &self.ctx;
        install_fonts(ctx);
        let mut visuals = egui::Visuals::light();
        visuals.panel_fill = Color32::from_rgb(246, 244, 240);
        visuals.window_fill = Color32::WHITE;
        visuals.extreme_bg_color = Color32::from_rgb(239, 235, 228);
        visuals.faint_bg_color = Color32::from_rgb(241, 237, 231);
        visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, Color32::from_rgb(35, 33, 30));
        visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, Color32::from_rgb(74, 70, 64));
        visuals.widgets.inactive.weak_bg_fill = Color32::WHITE;
        visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, Color32::from_rgb(221, 216, 207));
        visuals.widgets.hovered.weak_bg_fill = Color32::from_rgb(246, 242, 234);
        visuals.widgets.hovered.bg_fill = Color32::from_rgb(246, 242, 234);
        visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, Color32::from_rgb(197, 189, 176));
        visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, Color32::from_rgb(26, 25, 22));
        visuals.widgets.hovered.expansion = 0.5;
        visuals.widgets.active.weak_bg_fill = ACCENT;
        visuals.widgets.active.bg_fill = ACCENT;
        visuals.widgets.active.bg_stroke = Stroke::new(1.0, ACCENT);
        visuals.widgets.active.fg_stroke = Stroke::new(1.0, Color32::from_rgb(35, 33, 30));
        visuals.window_stroke = Stroke::new(1.0, Color32::from_rgb(216, 211, 202));
        visuals.selection.bg_fill = ACCENT.gamma_multiply(0.24);
        visuals.selection.stroke = Stroke::new(1.0, ACCENT);
        visuals.hyperlink_color = accent_text_of(false);
        visuals.widgets.noninteractive.corner_radius = CornerRadius::same(8);
        visuals.widgets.inactive.corner_radius = CornerRadius::same(8);
        visuals.widgets.hovered.corner_radius = CornerRadius::same(8);
        visuals.widgets.active.corner_radius = CornerRadius::same(8);
        visuals.menu_corner_radius = CornerRadius::same(10);
        visuals.window_corner_radius = CornerRadius::same(14);
        visuals.window_shadow = egui::epaint::Shadow {
            offset: [0, 8],
            blur: 28,
            spread: 0,
            color: Color32::from_black_alpha(45),
        };
        visuals.popup_shadow = egui::epaint::Shadow {
            offset: [0, 5],
            blur: 18,
            spread: 0,
            color: Color32::from_black_alpha(35),
        };
        let theme = egui::Theme::Light;
        ctx.set_theme(theme);
        ctx.set_visuals_of(theme, visuals);

        let mut style = (*ctx.style_of(theme)).clone();
        style.animation_time = 0.14;
        style.spacing.item_spacing = egui::vec2(8.0, 6.0);
        style.spacing.button_padding = egui::vec2(12.0, 6.0);
        style.spacing.interact_size = egui::vec2(40.0, 32.0);
        style.spacing.window_margin = Margin::same(16);
        style
            .text_styles
            .insert(egui::TextStyle::Heading, FontId::new(21.0, semibold()));
        style.text_styles.insert(
            egui::TextStyle::Body,
            FontId::new(13.5, egui::FontFamily::Proportional),
        );
        style.text_styles.insert(
            egui::TextStyle::Button,
            FontId::new(13.0, egui::FontFamily::Proportional),
        );
        style.text_styles.insert(
            egui::TextStyle::Small,
            FontId::new(11.0, egui::FontFamily::Proportional),
        );
        style.text_styles.insert(
            egui::TextStyle::Monospace,
            FontId::new(12.0, egui::FontFamily::Monospace),
        );
        ctx.set_style_of(theme, style);
    }

    // -- top level UI -----------------------------------------------------

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        let dark = ui.visuals().dark_mode;
        let fill = if dark {
            Color32::from_rgb(13, 14, 16)
        } else {
            Color32::from_rgb(239, 236, 230)
        };
        egui::Panel::left("sidebar")
            .exact_size(226.0)
            .resizable(false)
            .frame(
                egui::Frame::new()
                    .fill(fill)
                    .inner_margin(Margin::symmetric(13, 18)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    if let Some(logo) = self.icons.logo(ui.ctx()) {
                        icon_tile(ui, Some(&logo), "TuxUninstaller", 36.0);
                    }
                    ui.add_space(3.0);
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new("TuxUninstaller")
                                .size(14.0)
                                .family(semibold()),
                        );
                        ui.label(
                            RichText::new("Application cleaner")
                                .size(10.5)
                                .color(muted(ui)),
                        );
                    });
                });
                ui.add_space(24.0);

                nav_group(ui, "MANAGE");
                for page in [
                    Page::Applications,
                    Page::Startup,
                    Page::Extensions,
                    Page::Leftovers,
                ] {
                    if self.nav_item(ui, page) {
                        self.navigate(page);
                    }
                }
                ui.add_space(18.0);
                nav_group(ui, "MAINTAIN");
                for page in [Page::Cleanup, Page::Updates, Page::History, Page::Settings] {
                    if self.nav_item(ui, page) {
                        self.navigate(page);
                    }
                }

                ui.with_layout(Layout::bottom_up(Align::LEFT), |ui| {
                    ui.add_space(2.0);
                    ui.horizontal(|ui| {
                        let (rect, _) =
                            ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
                        ui.painter().circle_filled(rect.center(), 3.5, SUCCESS);
                        ui.label(
                            RichText::new("Runs locally. No telemetry.")
                                .size(10.5)
                                .color(muted(ui)),
                        );
                    });
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(format!("Privileges · {}", self.privilege_summary))
                            .size(10.5)
                            .color(muted(ui)),
                    );
                    ui.add_space(8.0);
                    ui.separator();
                });
            });
    }

    /// One navigation row, drawn by hand so selection can carry a slim marker
    /// instead of looking like a coloured web button.
    fn nav_item(&mut self, ui: &mut egui::Ui, page: Page) -> bool {
        let selected = self.page == page;
        let dark = ui.visuals().dark_mode;
        let (rect, response) =
            ui.allocate_exact_size(egui::vec2(ui.available_width(), 34.0), egui::Sense::click());
        let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
        if selected || response.hovered() {
            let fill = if selected {
                ACCENT.gamma_multiply(if dark { 0.22 } else { 0.11 })
            } else if dark {
                Color32::from_white_alpha(7)
            } else {
                Color32::from_black_alpha(5)
            };
            ui.painter().rect_filled(rect, CornerRadius::same(8), fill);
        }
        if selected {
            let bar = egui::Rect::from_min_size(
                rect.left_top() + egui::vec2(0.0, 8.5),
                egui::vec2(3.0, 17.0),
            );
            ui.painter().rect_filled(bar, CornerRadius::same(2), ACCENT);
        }
        let color = if selected {
            accent_text(ui)
        } else if response.hovered() {
            ui.visuals().strong_text_color()
        } else {
            ui.visuals().text_color()
        };
        let icon_rect = egui::Rect::from_center_size(
            egui::pos2(rect.left() + 22.0, rect.center().y),
            egui::vec2(16.0, 16.0),
        );
        crate::ui::nav_icons::paint(ui.painter(), page, icon_rect, color);
        let font = if selected {
            FontId::new(12.8, semibold())
        } else {
            FontId::new(12.8, egui::FontFamily::Proportional)
        };
        ui.painter().text(
            egui::pos2(rect.left() + 39.0, rect.center().y),
            Align2::LEFT_CENTER,
            page.title(),
            font,
            color,
        );
        response.clicked()
    }

    fn header(&mut self, ui: &mut egui::Ui) {
        let fill = page_background(ui);
        egui::Panel::top("page_header")
            .frame(
                egui::Frame::new()
                    .fill(fill)
                    .inner_margin(Margin::symmetric(26, 0)),
            )
            .show(ui, |ui| {
                ui.add_space(19.0);
                centered_content(ui, 1080.0, |ui| {
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.label(strong_text(self.page.title(), 21.0));
                            ui.add_space(1.0);
                            ui.label(
                                RichText::new(self.page.subtitle())
                                    .size(12.5)
                                    .color(muted(ui)),
                            );
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if self.page.has_refresh() {
                                let busy = match self.page {
                                    Page::Applications => self.apps.loading,
                                    Page::Startup => self.startup.loading,
                                    Page::Extensions => self.extensions.loading,
                                    Page::Leftovers => self.leftovers.loading,
                                    Page::Cleanup => self.cleanup.loading,
                                    Page::Updates => self.updates.loading,
                                    Page::History => self.history.loading,
                                    Page::Settings => false,
                                };
                                if busy {
                                    ui.spinner();
                                } else if subtle_button(ui, "Refresh").clicked() {
                                    self.refresh_page(self.page);
                                }
                            }
                            if self.busy > 0 {
                                ui.spinner();
                                ui.label(RichText::new("Working...").size(11.0).color(muted(ui)));
                            }
                        });
                    });
                });
                ui.add_space(16.0);
                let y = ui.cursor().top();
                ui.painter().hline(
                    ui.max_rect().x_range(),
                    y,
                    Stroke::new(
                        1.0,
                        if ui.visuals().dark_mode {
                            Color32::from_rgb(34, 36, 41)
                        } else {
                            Color32::from_rgb(230, 226, 219)
                        },
                    ),
                );
                ui.add_space(1.0);
            });
    }

    fn toast_overlay(&mut self, ctx: &egui::Context) {
        let Some(toast) = &self.toast else {
            return;
        };
        if toast.at.elapsed() > Duration::from_secs(5) {
            self.toast = None;
            return;
        }
        let dark = ctx.theme() == egui::Theme::Dark;
        let fill = if dark {
            Color32::from_rgb(30, 32, 37)
        } else {
            Color32::WHITE
        };
        let stroke = if dark {
            Color32::from_rgb(55, 59, 66)
        } else {
            Color32::from_rgb(226, 222, 214)
        };
        let dot = match toast.kind {
            ToastKind::Success => SUCCESS,
            ToastKind::Error => DANGER,
        };
        let text = toast.text.clone();
        egui::Area::new(egui::Id::unique("toast"))
            .anchor(Align2::RIGHT_BOTTOM, egui::vec2(-20.0, -20.0))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(fill)
                    .stroke(Stroke::new(1.0, stroke))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(Margin::symmetric(15, 11))
                    .shadow(egui::epaint::Shadow {
                        offset: [0, 6],
                        blur: 22,
                        spread: 0,
                        color: Color32::from_black_alpha(if dark { 110 } else { 40 }),
                    })
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let (rect, _) =
                                ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
                            ui.painter().circle_filled(rect.center(), 4.0, dot);
                            ui.add_space(2.0);
                            ui.label(RichText::new(text).size(12.5));
                        });
                    });
            });
        ctx.request_repaint_after(Duration::from_millis(120));
    }

    fn show_dialog(&mut self, ctx: &egui::Context) {
        let Some(dialog) = self.dialog.take() else {
            return;
        };
        let dark = ctx.theme() == egui::Theme::Dark;
        let fill = if dark {
            Color32::from_rgb(28, 30, 35)
        } else {
            Color32::WHITE
        };
        let frame = egui::Frame::new()
            .fill(fill)
            .stroke(Stroke::new(
                1.0,
                if dark {
                    Color32::from_rgb(58, 62, 69)
                } else {
                    Color32::from_rgb(223, 218, 210)
                },
            ))
            .corner_radius(CornerRadius::same(14))
            .inner_margin(Margin::same(22))
            .shadow(egui::epaint::Shadow {
                offset: [0, 10],
                blur: 34,
                spread: 0,
                color: Color32::from_black_alpha(if dark { 120 } else { 45 }),
            });

        match dialog {
            Dialog::Confirm {
                title,
                body,
                confirm,
                destructive,
                action,
            } => {
                let mut confirmed = false;
                let mut cancelled = false;
                egui::Modal::new(egui::Id::unique("confirm"))
                    .frame(frame)
                    .show(ctx, |ui| {
                        ui.set_width(460.0);
                        ui.label(strong_text(title.as_str(), 18.0));
                        ui.add_space(7.0);
                        egui::ScrollArea::vertical()
                            .id_salt("confirm_body")
                            .max_height(360.0)
                            .show(ui, |ui| {
                                ui.label(RichText::new(body.as_str()).size(13.0));
                            });
                        ui.add_space(18.0);
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let clicked = if destructive {
                                destructive_confirm_button(ui, &confirm).clicked()
                            } else {
                                primary_button(ui, &confirm).clicked()
                            };
                            if clicked {
                                confirmed = true;
                            }
                            if subtle_button(ui, "Cancel").clicked() {
                                cancelled = true;
                            }
                        });
                    });
                if confirmed {
                    self.begin_action(action);
                } else if !cancelled {
                    self.dialog = Some(Dialog::Confirm {
                        title,
                        body,
                        confirm,
                        destructive,
                        action,
                    });
                }
            }
            Dialog::Password { action, input } => {
                let mut input = input;
                let mut submitted = false;
                let mut cancelled = false;
                egui::Modal::new(egui::Id::unique("password")).frame(frame).show(ctx, |ui| {
                    ui.set_width(420.0);
                    ui.label(strong_text("Administrator password", 18.0));
                    ui.add_space(7.0);
                    ui.label(
                        RichText::new(
                            "Polkit (pkexec) is not available. Enter your sudo password to continue. It is passed directly to sudo and is not stored.",
                        )
                        .size(13.0),
                    );
                    ui.add_space(12.0);
                    let response = ui.add(
                        egui::TextEdit::singleline(&mut input)
                            .password(true)
                            .hint_text("Password")
                            .desired_width(f32::INFINITY),
                    );
                    if response.lost_focus() && ui.input(|value| value.key_pressed(egui::Key::Enter))
                    {
                        submitted = true;
                    }
                    if input.is_empty() {
                        ui.label(
                            RichText::new("A password is required.")
                                .small()
                                .color(WARNING),
                        );
                    }
                    ui.add_space(14.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let enabled = !input.is_empty();
                        if ui
                            .add_enabled_ui(enabled, |ui| primary_button(ui, "Continue"))
                            .inner
                            .clicked()
                        {
                            submitted = true;
                        }
                        if subtle_button(ui, "Cancel").clicked() {
                            cancelled = true;
                        }
                    });
                });
                if submitted && !input.is_empty() {
                    self.run_action(action, Some(input));
                } else if !cancelled {
                    self.dialog = Some(Dialog::Password { action, input });
                }
            }
            Dialog::Info { title, body } => {
                let mut close = false;
                egui::Modal::new(egui::Id::unique("info"))
                    .frame(frame)
                    .show(ctx, |ui| {
                        ui.set_width(540.0);
                        ui.label(strong_text(title.as_str(), 18.0));
                        ui.add_space(9.0);
                        egui::ScrollArea::vertical()
                            .max_height(320.0)
                            .show(ui, |ui| {
                                ui.label(RichText::new(body.as_str()).size(13.0).monospace());
                            });
                        ui.add_space(14.0);
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if primary_button(ui, "Close").clicked() {
                                close = true;
                            }
                        });
                    });
                if !close {
                    self.dialog = Some(Dialog::Info { title, body });
                }
            }
        }
    }
}

impl eframe::App for TuxApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if !self.icon_sent {
            self.icon_sent = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Icon(Some(std::sync::Arc::new(
                crate::app_icon(),
            ))));
        }
        self.apply_style();
        self.icons.begin_frame();
        while let Ok(message) = self.rx.try_recv() {
            self.handle(message);
        }
        self.ensure_page_loaded(self.page);

        self.sidebar(ui);
        self.header(ui);
        let fill = page_background(ui);
        egui::CentralPanel::default_margins()
            .frame(
                egui::Frame::new()
                    .fill(fill)
                    .inner_margin(Margin::symmetric(26, 18)),
            )
            .show(ui, |ui| {
                let mut scroll = egui::ScrollArea::vertical()
                    .id_salt(("page_scroll", self.page.key()))
                    .auto_shrink([false, false]);
                if self.shown_page != Some(self.page) {
                    self.shown_page = Some(self.page);
                    scroll = scroll.vertical_scroll_offset(0.0);
                }
                scroll.show(ui, |ui| {
                    centered_content(ui, 1080.0, |ui| match self.page {
                        Page::Applications => self.ui_applications(ui),
                        Page::Startup => self.ui_startup(ui),
                        Page::Extensions => self.ui_extensions(ui),
                        Page::Leftovers => self.ui_leftovers(ui),
                        Page::Cleanup => self.ui_cleanup(ui),
                        Page::Updates => self.ui_updates(ui),
                        Page::History => self.ui_history(ui),
                        Page::Settings => self.ui_settings(ui),
                    });
                });
            });
        self.show_dialog(&ctx);
        self.toast_overlay(&ctx);

        let busy = self.busy > 0
            || self.apps.loading
            || self.startup.loading
            || self.extensions.loading
            || self.leftovers.loading
            || self.cleanup.loading
            || self.updates.loading
            || self.history.loading;
        if busy || self.toast.is_some() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }
}

/// Keep long lists readable on wide screens and align the page header with
/// the centered content below it.
fn centered_content(ui: &mut egui::Ui, max_width: f32, add: impl FnOnce(&mut egui::Ui)) {
    let available = ui.available_width();
    let width = available.min(max_width);
    let offset = ((available - width) * 0.5).max(0.0);
    ui.horizontal_top(|ui| {
        let spacing = ui.spacing().item_spacing.x;
        ui.spacing_mut().item_spacing.x = 0.0;
        if offset > spacing {
            ui.add_space(offset - spacing);
        }
        ui.spacing_mut().item_spacing.x = spacing;
        ui.vertical(|ui| {
            ui.set_width(width);
            add(ui);
        });
    });
}

fn nav_group(ui: &mut egui::Ui, label: &str) {
    ui.add_space(5.0);
    ui.label(
        RichText::new(label)
            .size(9.0)
            .family(semibold())
            .color(muted(ui)),
    );
    ui.add_space(6.0);
}

fn pretty_user_path(path: &Path) -> String {
    let home = crate::util::home();
    match path.strip_prefix(&home) {
        Ok(rest) if !rest.as_os_str().is_empty() => format!("~/{}", rest.display()),
        _ => path.display().to_string(),
    }
}

fn first_line(text: &str) -> String {
    let line = text
        .lines()
        .find(|line| !line.trim().is_empty())
        .unwrap_or("");
    let mut shortened: String = line.chars().take(120).collect();
    if line.chars().count() > 120 {
        shortened.push_str("...");
    }
    shortened
}

fn execute_action(
    action: PendingAction,
    settings: &Settings,
    password: Option<&str>,
) -> Result<String, String> {
    match action {
        PendingAction::Uninstall(app) => {
            let name = app.name.clone();
            let result = uninstall_application_with(&app, password, settings.use_trash);
            if result.is_ok() && settings.delete_sound {
                crate::sound::play_delete_sound();
            }
            let (success, detail) = match &result {
                Ok(detail) => (true, detail.clone()),
                Err(detail) => (false, detail.clone()),
            };
            add_history("uninstall", &name, &detail, success);
            result
        }
        PendingAction::StartupToggle(entry, enabled) => {
            let result = if entry.kind == StartupKind::Service {
                set_service_enabled(&entry, enabled)
            } else {
                set_autostart_enabled(&entry, enabled)
            };
            let (success, detail) = match &result {
                Ok(detail) => (true, detail.clone()),
                Err(detail) => (false, detail.clone()),
            };
            add_history("startup", &entry.name, &detail, success);
            result
        }
        PendingAction::StartupDelete(entry) => {
            let result = delete_autostart(&entry);
            let (success, detail) = match &result {
                Ok(detail) => (true, detail.clone()),
                Err(detail) => (false, detail.clone()),
            };
            add_history("startup", &entry.name, &detail, success);
            result
        }
        PendingAction::ExtensionToggle(entry, enabled) => {
            let result = set_extension_enabled(&entry, enabled);
            let (success, detail) = match &result {
                Ok(detail) => (true, detail.clone()),
                Err(detail) => (false, detail.clone()),
            };
            add_history("extension", &entry.name, &detail, success);
            result
        }
        PendingAction::ExtensionRemove(entry) => {
            let result = remove_extension(&entry);
            let (success, detail) = match &result {
                Ok(detail) => (true, detail.clone()),
                Err(detail) => (false, detail.clone()),
            };
            add_history("extension", &entry.name, &detail, success);
            result
        }
        PendingAction::Leftovers(items) => {
            let count = items.len();
            let (removed, errors, freed) = delete_leftovers(&items, settings.use_trash);
            let detail = if errors.is_empty() {
                format!("{} folders, {} freed", removed, human_size(freed))
            } else {
                format!(
                    "{} of {} folders removed. {}",
                    removed,
                    count,
                    errors.join(" | ")
                )
            };
            add_history(
                "leftover",
                &format!("{} folders", count),
                &detail,
                removed > 0 || count == 0,
            );
            if errors.is_empty() {
                Ok(detail)
            } else {
                Err(detail)
            }
        }
        PendingAction::Cleanup(targets) => {
            let count = targets.len();
            let (cleaned, errors, freed) = run_cleanup(&targets, password);
            let detail = if errors.is_empty() {
                format!("{} targets, {} freed", cleaned, human_size(freed))
            } else {
                format!(
                    "{} of {} targets cleaned. {}",
                    cleaned,
                    count,
                    errors.join(" | ")
                )
            };
            add_history("cleanup", "System cleanup", &detail, errors.is_empty());
            if errors.is_empty() {
                Ok(detail)
            } else {
                Err(detail)
            }
        }
        PendingAction::UpdateAll(entries) => {
            let count = entries.len();
            let (ok, messages) = update_all(&entries, password);
            let detail = messages.join("\n");
            add_history("update", &format!("{} updates", count), &detail, ok);
            if ok {
                Ok(format!("{} updates installed", count))
            } else {
                Err(detail)
            }
        }
        PendingAction::ClearHistory => match clear_history() {
            true => Ok("History cleared".to_string()),
            false => Err("The history file could not be removed.".to_string()),
        },
        PendingAction::ResetSettings => Ok("Settings reset".to_string()),
    }
}

// Kept here so the page modules can share small helpers without importing
// private items of this module.
pub(crate) fn open_known_folder(path: &Path) -> Result<(), String> {
    ensure_dir(path)?;
    open_path(path)
}

/// Inter is bundled so the interface looks identical on every distribution,
/// independent of the installed desktop fonts.
fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        "inter".to_owned(),
        Arc::new(egui::FontData::from_static(include_bytes!(
            "../assets/fonts/Inter-Regular.ttf"
        ))),
    );
    fonts.font_data.insert(
        "inter-semibold".to_owned(),
        Arc::new(egui::FontData::from_static(include_bytes!(
            "../assets/fonts/Inter-SemiBold.ttf"
        ))),
    );
    fonts
        .families
        .entry(egui::FontFamily::Proportional)
        .or_default()
        .insert(0, "inter".to_owned());
    fonts.families.insert(
        egui::FontFamily::Name("semibold".into()),
        vec!["inter-semibold".to_owned(), "inter".to_owned()],
    );
    ctx.set_fonts(fonts);
}
