//! Startup page.

use eframe::egui;
use egui::{Align, Layout};

use crate::app::{Page, PendingAction, StartupFilter, TuxApp};
use crate::startup::{StartupEntry, StartupKind};
use crate::theme::ui_palette;
use crate::ui::common::{
    card, danger_button, dim, empty_state, error_banner, icon_tile, loading, note, pill,
    primary_button, search_box, segmented, small, strong_text, subtle_button, tag,
};

impl TuxApp {
    pub(crate) fn ui_startup(&mut self, ui: &mut egui::Ui) {
        let query = self.startup.query.to_lowercase();
        let filter = self.startup.filter;
        let indices: Vec<usize> = self
            .startup
            .items
            .iter()
            .enumerate()
            .filter(|(_, entry)| filter.matches(entry.enabled))
            .filter(|(_, entry)| {
                query.is_empty()
                    || format!("{} {} {}", entry.name, entry.description, entry.exec_line)
                        .to_lowercase()
                        .contains(&query)
            })
            .map(|(index, _)| index)
            .collect();

        let search_focus = self.take_search_focus(Page::Startup);
        ui.horizontal(|ui| {
            search_box(
                ui,
                Page::Startup.search_id(),
                &mut self.startup.query,
                "Search startup entries...",
                300.0,
                search_focus,
            );
            ui.add_space(2.0);
            let options = StartupFilter::ALL.map(|value| (value, value.label()));
            if let Some(chosen) = segmented(ui, self.startup.filter, &options) {
                self.startup.filter = chosen;
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let text = if filter == StartupFilter::All && query.is_empty() {
                    format!("{} entries", self.startup.items.len())
                } else {
                    format!("{} of {} entries", indices.len(), self.startup.items.len())
                };
                dim(ui, text);
            });
        });
        ui.add_space(8.0);
        note(
            ui,
            "Autostart entries start programs when you log in. User services are custom systemd units. System-wide entries can be disabled but not deleted.",
        );

        if self.startup.loading && self.startup.items.is_empty() {
            loading(ui, "Reading autostart entries and user services...");
            return;
        }
        if let Some(error) = &self.startup.error {
            error_banner(ui, error);
            if primary_button(ui, "Try again").clicked() {
                self.start_startup_scan();
            }
            return;
        }

        if indices.is_empty() {
            if self.startup.items.is_empty() {
                empty_state(
                    ui,
                    self.icons.logo(ui.ctx()).as_ref(),
                    "No startup entries",
                    "No XDG autostart entries or custom systemd user services were found.",
                );
            } else if query.is_empty() && filter != StartupFilter::All {
                let (title, body) = match filter {
                    StartupFilter::Enabled => (
                        "No active startup entries",
                        "Every entry in the list is currently disabled.",
                    ),
                    StartupFilter::Disabled => (
                        "No disabled startup entries",
                        "Every entry in the list is currently active.",
                    ),
                    StartupFilter::All => ("No matches", "Try a different search term."),
                };
                empty_state(ui, self.icons.logo(ui.ctx()).as_ref(), title, body);
            } else {
                empty_state(
                    ui,
                    self.icons.logo(ui.ctx()).as_ref(),
                    "No matches",
                    "Try a different search term or filter.",
                );
            }
            return;
        }

        let mut pending: Option<PendingAction> = None;
        for index in indices {
            let entry = &self.startup.items[index];
            let fallback = if entry.kind == StartupKind::Service {
                "system-run"
            } else {
                "application-x-executable"
            };
            let texture =
                self.icons
                    .texture_first(ui.ctx(), &[entry.icon.as_str(), fallback], None);
            let (toggle, delete) = startup_card(ui, entry, texture.as_ref());
            if toggle {
                pending = Some(PendingAction::StartupToggle(entry.clone(), !entry.enabled));
            }
            if delete {
                pending = Some(PendingAction::StartupDelete(entry.clone()));
            }
        }
        if let Some(action) = pending {
            self.request_action(action);
        }
    }
}

fn startup_card(
    ui: &mut egui::Ui,
    entry: &StartupEntry,
    texture: Option<&egui::TextureHandle>,
) -> (bool, bool) {
    let mut toggle = false;
    let mut delete = false;
    card(ui, |ui| {
        let colors = ui_palette(ui);
        ui.horizontal(|ui| {
            icon_tile(ui, texture, &entry.name, 38.0);
            ui.add_space(2.0);
            let content_width = (ui.available_width() - 180.0).max(240.0);
            ui.vertical(|ui| {
                ui.set_max_width(content_width);
                ui.horizontal(|ui| {
                    ui.label(strong_text(&entry.name, 14.5));
                    tag(
                        ui,
                        &format!(
                            "{} · {}",
                            if entry.kind == StartupKind::Service {
                                "Service"
                            } else {
                                "Autostart"
                            },
                            entry.scope.label()
                        ),
                        colors.info,
                    );
                    if entry.enabled {
                        pill(ui, "Enabled", colors.success);
                    } else {
                        pill(ui, "Disabled", colors.neutral);
                    }
                });
                if !entry.description.is_empty() {
                    dim(ui, &entry.description);
                }
                if !entry.exec_line.is_empty()
                    && entry.exec_line != entry.name
                    && entry.exec_line != entry.description
                {
                    small(ui, &entry.exec_line);
                }
                if !entry.note.is_empty() {
                    small(ui, &entry.note);
                }
            });
            let actions_width = 180.0;
            ui.add_space((ui.available_width() - actions_width).max(0.0));
            ui.allocate_ui_with_layout(
                egui::vec2(actions_width, 34.0),
                Layout::right_to_left(Align::Center),
                |ui| {
                    if entry.can_delete && danger_button(ui, "Remove").clicked() {
                        delete = true;
                    }
                    let label = if entry.enabled { "Disable" } else { "Enable" };
                    if subtle_button(ui, label).clicked() {
                        toggle = true;
                    }
                },
            );
        });
    });
    (toggle, delete)
}
