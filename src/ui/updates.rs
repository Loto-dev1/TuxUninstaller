//! Updates page.

use std::collections::BTreeMap;

use eframe::egui;
use egui::{Align, Color32, Layout};

use crate::app::{PendingAction, TuxApp, ACCENT};
use crate::settings::pretty_time;
use crate::ui::common::{
    card, dim, empty_state, error_banner, loading, note, primary_button, strong_text,
    subtle_button, tag, warning_banner,
};
use crate::updates::UpdateEntry;

impl TuxApp {
    pub(crate) fn ui_updates(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if subtle_button(ui, "Check again").clicked() {
                self.start_update_check();
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if !self.updates.entries.is_empty() {
                    if self.updates.installing {
                        ui.spinner();
                    } else if primary_button(
                        ui,
                        &format!("Install all ({})", self.updates.entries.len()),
                    )
                    .clicked()
                    {
                        self.updates.installing = true;
                        self.request_action(PendingAction::UpdateAll(
                            self.updates.entries.clone(),
                        ));
                    }
                }
                if !self.updates.checked_at.is_empty() {
                    dim(
                        ui,
                        format!("Last checked: {}", pretty_time(&self.updates.checked_at)),
                    );
                }
            });
        });
        ui.add_space(8.0);
        note(
            ui,
            "Updates are installed with the official package manager commands for each source. No third-party update service is used.",
        );

        if self.updates.loading && self.updates.entries.is_empty() {
            loading(ui, "Checking all update sources...");
            return;
        }
        if let Some(error) = &self.updates.error {
            error_banner(ui, error);
            return;
        }
        if !self.updates.errors.is_empty() {
            warning_banner(
                ui,
                &format!(
                    "Some sources could not be checked: {}",
                    self.updates.errors.join(" | ")
                ),
            );
        }

        if self.updates.entries.is_empty() {
            empty_state(
                ui,
                self.icons.logo(ui.ctx()).as_ref(),
                "System is up to date",
                "No package, Flatpak or Snap updates were found.",
            );
            return;
        }

        let mut groups: BTreeMap<&str, Vec<&UpdateEntry>> = BTreeMap::new();
        for entry in &self.updates.entries {
            groups.entry(entry.source.as_str()).or_default().push(entry);
        }
        for (source, entries) in groups {
            ui.label(strong_text(display_source(source), 15.0));
            ui.add_space(4.0);
            for entry in entries {
                update_card(ui, entry);
            }
            ui.add_space(8.0);
        }
    }
}

fn display_source(source: &str) -> String {
    let mut chars = source.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

fn update_card(ui: &mut egui::Ui, entry: &UpdateEntry) {
    card(ui, |ui| {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    ui.label(strong_text(&entry.name, 14.0));
                    if !entry.repo.is_empty() {
                        tag(ui, &entry.repo, Color32::from_rgb(120, 138, 158));
                    }
                    if !entry.installation.is_empty() {
                        tag(
                            ui,
                            &entry.installation,
                            if entry.installation == "system" {
                                ACCENT
                            } else {
                                Color32::from_rgb(88, 124, 168)
                            },
                        );
                    }
                });
                let version = match (entry.current.is_empty(), entry.new_version.is_empty()) {
                    (false, false) => format!("{}  →  {}", entry.current, entry.new_version),
                    (_, false) => format!("Version {}", entry.new_version),
                    (false, true) => format!("Installed version {}", entry.current),
                    _ => "Version information unavailable".to_string(),
                };
                if !version.is_empty() {
                    dim(ui, version);
                }
            });
        });
    });
}
