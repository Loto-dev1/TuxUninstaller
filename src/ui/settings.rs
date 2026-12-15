//! Settings page.

use eframe::egui;
use egui::{Align, Color32, Layout, RichText};

use crate::app::{open_known_folder, Dialog, PendingAction, TuxApp};
use crate::app_updates::{display_version, AppUpdateStatus};
use crate::theme::{ui_palette, ThemeMode};
use crate::ui::common::{
    card, dim, icon_tile, link, muted, note, section_title, segmented, small, strong_text,
    subtle_button, switch,
};

impl TuxApp {
    pub(crate) fn ui_settings(&mut self, ui: &mut egui::Ui) {
        let mut rescan_apps = false;
        let mut reset_requested = false;
        let mut theme_changed: Option<ThemeMode> = None;
        let mut check_updates = false;
        let mut open_release: Option<String> = None;

        section_title(
            ui,
            "Appearance",
            "Choose how TuxUninstaller looks. System follows your desktop's color scheme.",
        );
        card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(strong_text("Theme", 13.5));
                    dim(
                        ui,
                        "System reads the XDG desktop portal color scheme, with a GTK fallback.",
                    );
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let options = ThemeMode::ALL.map(|mode| (mode, mode.label()));
                    if let Some(chosen) = segmented(ui, self.settings.theme, &options) {
                        theme_changed = Some(chosen);
                    }
                });
            });
        });

        section_title(
            ui,
            "Safety",
            "TuxUninstaller only performs actions that you explicitly confirm.",
        );
        card(ui, |ui| {
            if toggle_row(
                ui,
                &mut self.settings.use_trash,
                "Move user files to the trash",
                "Leftovers and extensions are moved to the trash instead of being deleted permanently.",
            ) {
                self.settings.save();
            }
            ui.separator();
            if toggle_row(
                ui,
                &mut self.settings.confirm_deletions,
                "Confirm destructive actions",
                "Show a confirmation dialog before removals and cleanups.",
            ) {
                self.settings.save();
            }
            ui.separator();
            if toggle_row(
                ui,
                &mut self.settings.show_protected,
                "Show system components",
                "Display protected system packages in the application list. They still cannot be removed.",
            ) {
                self.settings.save();
            }
            ui.separator();
            if toggle_row(
                ui,
                &mut self.settings.allow_dependencies,
                "Allow removing dependencies",
                "Advanced: also offer packages that were installed as a dependency. The package manager decides whether removal is safe.",
            ) {
                self.settings.save();
                rescan_apps = true;
            }
        });

        section_title(
            ui,
            "Feedback",
            "Optional sounds are synthesized locally and never downloaded.",
        );
        card(ui, |ui| {
            if toggle_row(
                ui,
                &mut self.settings.delete_sound,
                "Play a sound when an application is removed",
                "A short, playful plop after a successful uninstall. Sound files are generated on this machine.",
            ) {
                self.settings.save();
            }
            ui.separator();
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(strong_text("Preview", 13.5));
                    dim(ui, "Hear the sound before enabling it.");
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if subtle_button(ui, "Play sound").clicked() {
                        crate::sound::play_delete_sound();
                    }
                });
            });
        });

        section_title(
            ui,
            "App Updates",
            "Optional GitHub release check. TuxUninstaller never downloads or installs updates automatically.",
        );
        card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(strong_text("Manual update check", 13.5));
                    dim(
                        ui,
                        "Reads the latest public release from GitHub using your network connection.",
                    );
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let checking = self.app_update.status.is_checking();
                    if subtle_button(
                        ui,
                        if checking {
                            "Checking..."
                        } else {
                            "Check for updates now"
                        },
                    )
                    .clicked()
                        && !checking
                    {
                        check_updates = true;
                    }
                });
            });
            ui.add_space(6.0);
            let status = self.app_update.status.clone();
            if let Some(url) = update_status_row(ui, &status) {
                open_release = Some(url);
            }
            ui.separator();
            if toggle_row(
                ui,
                &mut self.settings.check_updates_on_startup,
                "Automatically check for updates on startup",
                "If a newer release exists, show a subtle dismissible banner. Nothing is downloaded or installed automatically.",
            ) {
                self.settings.save();
            }
        });

        section_title(ui, "System", "Detected distribution and packaging tools.");
        card(ui, |ui| {
            egui::Grid::new("system_info")
                .num_columns(2)
                .spacing([24.0, 8.0])
                .show(ui, |ui| {
                    info_row(ui, "Distribution", &self.env_summary);
                    info_row(ui, "Package manager", &self.pm_summary);
                    let extras = {
                        let env = crate::detect::environment();
                        let mut values = Vec::new();
                        if env.flatpak {
                            values.push("Flatpak");
                        }
                        if env.snap {
                            values.push("Snap");
                        }
                        if values.is_empty() {
                            "None detected".to_string()
                        } else {
                            values.join(", ")
                        }
                    };
                    info_row(ui, "Additional sources", &extras);
                    info_row(ui, "Privilege escalation", &self.privilege_summary);
                });
        });

        section_title(ui, "Maintenance", "Local configuration and activity data.");
        card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(strong_text("Configuration folder", 13.5));
                    small(ui, crate::util::app_config_dir().display().to_string());
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if subtle_button(ui, "Open").clicked() {
                        let path = crate::util::app_config_dir();
                        if let Err(err) = open_known_folder(&path) {
                            self.toast(err, crate::app::ToastKind::Error);
                        }
                    }
                });
            });
            ui.separator();
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(strong_text("History folder", 13.5));
                    small(ui, crate::util::app_state_dir().display().to_string());
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if subtle_button(ui, "Open").clicked() {
                        let path = crate::util::app_state_dir();
                        if let Err(err) = open_known_folder(&path) {
                            self.toast(err, crate::app::ToastKind::Error);
                        }
                    }
                });
            });
            ui.separator();
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(strong_text("Reset settings", 13.5));
                    dim(
                        ui,
                        "Restore safety options and appearance to their defaults.",
                    );
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if subtle_button(ui, "Reset").clicked() {
                        reset_requested = true;
                    }
                });
            });
        });

        section_title(ui, "About", "Version and safety principle.");
        card(ui, |ui| {
            ui.horizontal(|ui| {
                let logo = self.icons.logo(ui.ctx());
                icon_tile(ui, logo.as_ref(), "TuxUninstaller", 46.0);
                ui.add_space(4.0);
                ui.vertical(|ui| {
                    ui.label(strong_text(
                        format!("TuxUninstaller {}", env!("CARGO_PKG_VERSION")),
                        15.5,
                    ));
                    dim(ui, "Safe application removal for Linux");
                });
            });
            ui.add_space(8.0);
            ui.label(
                "System-critical packages, dependencies and entries that cannot be mapped to a package are read-only. Personal files go to the trash by default. No telemetry. The optional GitHub update check only runs when you ask or enable it.",
            );
            ui.add_space(6.0);
            note(
                ui,
                "Administrator rights are requested only when a package manager, system Flatpak or Snap action needs them.",
            );
        });

        if let Some(mode) = theme_changed {
            self.set_theme_mode(mode);
        }
        if check_updates {
            self.start_app_update_check();
        }
        if let Some(url) = open_release {
            if let Err(err) = crate::util::open_url(&url) {
                self.toast(err, crate::app::ToastKind::Error);
            }
        }
        if rescan_apps {
            self.start_apps_scan();
        }
        if reset_requested {
            self.dialog = Some(Dialog::Confirm {
                title: "Reset settings?".to_string(),
                body: "Safety options and appearance return to their defaults. Your history and files stay unchanged.".to_string(),
                confirm: "Reset".to_string(),
                destructive: false,
                action: PendingAction::ResetSettings,
            });
        }
    }
}

fn update_status_row(ui: &mut egui::Ui, status: &AppUpdateStatus) -> Option<String> {
    let colors = ui_palette(ui);
    match status {
        AppUpdateStatus::Idle => {
            dim(ui, "Not checked yet in this session.");
            None
        }
        AppUpdateStatus::Checking => {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(
                    RichText::new("Checking GitHub for the latest release...")
                        .size(12.5)
                        .color(colors.text_muted),
                );
            });
            None
        }
        AppUpdateStatus::UpToDate { current } => {
            ui.horizontal(|ui| {
                status_dot(ui, colors.success);
                ui.label(
                    RichText::new(format!(
                        "You are up to date ({}).",
                        display_version(current)
                    ))
                    .size(12.5),
                );
            });
            None
        }
        AppUpdateStatus::Available {
            current,
            latest,
            url,
        } => {
            let mut open = None;
            ui.horizontal_wrapped(|ui| {
                status_dot(ui, colors.accent);
                ui.label(
                    RichText::new(format!(
                        "Version {} is available. You have {}.",
                        display_version(latest),
                        display_version(current)
                    ))
                    .size(12.5),
                );
                if link(ui, "View on GitHub Releases").clicked() {
                    open = Some(url.clone());
                }
            });
            open
        }
        AppUpdateStatus::Failed(error) => {
            ui.horizontal_wrapped(|ui| {
                status_dot(ui, colors.warning);
                ui.label(
                    RichText::new(error.message())
                        .size(12.5)
                        .color(colors.text_muted),
                );
            });
            None
        }
    }
}

fn status_dot(ui: &mut egui::Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(9.0, 9.0), egui::Sense::hover());
    ui.painter().circle_filled(rect.center(), 3.5, color);
}

fn toggle_row(ui: &mut egui::Ui, value: &mut bool, title: &str, description: &str) -> bool {
    let mut changed = false;
    let row_id = ui.scope_id().with(("settings_row", title));
    let previous: Option<egui::Rect> = ui.data(|data| data.get_temp(row_id.with("rect")));
    let hovered = previous
        .map(|rect| ui.rect_contains_pointer(rect))
        .unwrap_or(false);
    let hover = ui
        .ctx()
        .animate_bool_with_time(row_id.with("hover"), hovered, 0.12);
    let tint = ui_palette(ui).elevated.gamma_multiply(hover);
    let inner = egui::Frame::new()
        .fill(tint)
        .corner_radius(egui::CornerRadius::same(8))
        .inner_margin(egui::Margin::symmetric(8, 5))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(strong_text(title, 13.5));
                    dim(ui, description);
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let next = switch(ui, *value);
                    if next != *value {
                        *value = next;
                        changed = true;
                    }
                });
            });
        });
    ui.data_mut(|data| data.insert_temp(row_id.with("rect"), inner.response.rect));
    changed
}

fn info_row(ui: &mut egui::Ui, label: &str, value: &str) {
    ui.label(RichText::new(label).size(12.5).color(muted(ui)));
    ui.label(RichText::new(value).size(12.5));
    ui.end_row();
}
