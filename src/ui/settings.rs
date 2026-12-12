//! Settings page.

use eframe::egui;
use egui::{Align, Layout, RichText};

use crate::app::{open_known_folder, Dialog, PendingAction, TuxApp};
use crate::ui::common::{
    card, dim, icon_tile, muted, note, section_title, small, strong_text, subtle_button, switch,
};

impl TuxApp {
    pub(crate) fn ui_settings(&mut self, ui: &mut egui::Ui) {
        let mut rescan_apps = false;
        let mut reset_requested = false;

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
                    dim(ui, "Restore safety options to their defaults.");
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
                "System-critical packages, dependencies and entries that cannot be mapped to a package are read-only. Personal files go to the trash by default. No telemetry and no network service.",
            );
            ui.add_space(6.0);
            note(
                ui,
                "Administrator rights are requested only when a package manager, system Flatpak or Snap action needs them.",
            );
        });

        if rescan_apps {
            self.start_apps_scan();
        }
        if reset_requested {
            self.dialog = Some(Dialog::Confirm {
                title: "Reset settings?".to_string(),
                body: "Safety options return to their defaults. Your history and files stay unchanged.".to_string(),
                confirm: "Reset".to_string(),
                destructive: false,
                action: PendingAction::ResetSettings,
            });
        }
    }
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
    let tint = if ui.visuals().dark_mode {
        egui::Color32::from_white_alpha((7.0 * hover) as u8)
    } else {
        egui::Color32::from_black_alpha((4.0 * hover) as u8)
    };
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
