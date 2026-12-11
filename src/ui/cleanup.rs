//! Cleanup page.

use eframe::egui;
use egui::{Align, Color32, Layout};

use crate::app::{PendingAction, TuxApp};
use crate::cleanup::CleanupKind;
use crate::cleanup::{cleanup_summary, CleanupTarget};
use crate::ui::common::{
    action_bar_frame, card, check_box, danger_button, dim, empty_state, error_banner, icon_tile,
    loading, note, pill, primary_button, small, strong_text, subtle_button, tag,
};
use crate::util::human_size;

impl TuxApp {
    pub(crate) fn ui_cleanup(&mut self, ui: &mut egui::Ui) {
        let total: u64 = self.cleanup.targets.iter().map(|target| target.size).sum();
        ui.horizontal(|ui| {
            if subtle_button(ui, "Select all").clicked() {
                self.cleanup.selected = self
                    .cleanup
                    .targets
                    .iter()
                    .map(|target| target.key.clone())
                    .collect();
            }
            if subtle_button(ui, "Clear selection").clicked() {
                self.cleanup.selected.clear();
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                dim(
                    ui,
                    format!(
                        "{} targets · {} reclaimable",
                        self.cleanup.targets.len(),
                        human_size(total)
                    ),
                );
            });
        });
        ui.add_space(8.0);
        note(
            ui,
            "User caches can be recreated automatically. Emptying the trash and clearing package-manager caches is permanent. Installed programs are never removed here.",
        );

        if self.cleanup.loading && self.cleanup.targets.is_empty() {
            loading(ui, "Measuring caches and trash...");
            return;
        }
        if let Some(error) = &self.cleanup.error {
            error_banner(ui, error);
            if primary_button(ui, "Try again").clicked() {
                self.start_cleanup_scan();
            }
            return;
        }

        let selected_targets: Vec<CleanupTarget> = self
            .cleanup
            .targets
            .iter()
            .filter(|target| self.cleanup.selected.contains(&target.key))
            .cloned()
            .collect();
        if !selected_targets.is_empty() {
            let selected_size: u64 = selected_targets.iter().map(|target| target.size).sum();
            action_bar_frame(ui)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            strong_text(
                                format!(
                                    "{} selected · {}",
                                    selected_targets.len(),
                                    human_size(selected_size)
                                ),
                                13.5,
                            ),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if danger_button(ui, "Clean selected").clicked() {
                                self.cleanup.selected.clear();
                                self.request_action(PendingAction::Cleanup(
                                    selected_targets.clone(),
                                ));
                            }
                        });
                    });
                });
            ui.add_space(10.0);
        }

        if self.cleanup.targets.is_empty() {
            empty_state(
                ui,
                self.icons.logo(ui.ctx()).as_ref(),
                "Nothing to clean",
                "No sizable user caches, trash contents or package-manager caches were found.",
            );
            return;
        }

        let mut changes: Vec<(String, bool)> = Vec::new();
        for target in &self.cleanup.targets {
            let checked = self.cleanup.selected.contains(&target.key);
            let icon = match target.kind {
                CleanupKind::Trash => "user-trash",
                CleanupKind::Command => "drive-harddisk",
                CleanupKind::UserDir => "folder",
            };
            let texture = self
                .icons
                .texture_first(ui.ctx(), &[icon, "folder"], None);
            if let Some(value) = cleanup_card(ui, target, checked, texture.as_ref()) {
                changes.push((target.key.clone(), value));
            }
        }
        for (key, checked) in changes {
            if checked {
                self.cleanup.selected.insert(key);
            } else {
                self.cleanup.selected.remove(&key);
            }
        }
    }
}

fn cleanup_card(
    ui: &mut egui::Ui,
    target: &CleanupTarget,
    checked: bool,
    texture: Option<&egui::TextureHandle>,
) -> Option<bool> {
    let mut value = None;
    card(ui, |ui| {
        ui.horizontal(|ui| {
            let next = check_box(ui, checked);
            if next != checked {
                value = Some(next);
            }
            ui.add_space(4.0);
            icon_tile(ui, texture, &target.name, 32.0);
            ui.add_space(2.0);
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    ui.label(strong_text(&target.name, 14.5));
                    tag(
                        ui,
                        &target.category,
                        if target.category == "System caches" {
                            Color32::from_rgb(176, 124, 48)
                        } else {
                            Color32::from_rgb(88, 124, 168)
                        },
                    );
                    if target.requires_root {
                        pill(ui, "Admin", Color32::from_rgb(160, 130, 220));
                    }
                });
                dim(ui, cleanup_summary(target));
                small(ui, &target.path);
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(strong_text(human_size(target.size), 15.0));
            });
        });
    });
    value
}
