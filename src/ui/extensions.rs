//! Extensions page.

use eframe::egui;
use egui::{Align, Layout};

use crate::app::{Page, PendingAction, TuxApp};
use crate::extensions::{ExtensionEntry, ExtensionKind};
use crate::theme::ui_palette;
use crate::ui::common::{
    card, danger_button, dim, empty_state, error_banner, icon_tile, loading, note, pill,
    primary_button, search_box, small, strong_text, subtle_button, tag,
};

impl TuxApp {
    pub(crate) fn ui_extensions(&mut self, ui: &mut egui::Ui) {
        let search_focus = self.take_search_focus(Page::Extensions);
        ui.horizontal(|ui| {
            search_box(
                ui,
                Page::Extensions.search_id(),
                &mut self.extensions.query,
                "Search extensions...",
                320.0,
                search_focus,
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                dim(ui, format!("{} extensions", self.extensions.items.len()));
            });
        });
        ui.add_space(8.0);
        note(
            ui,
            "GNOME Shell extensions are managed through the current session. Editor extensions (VS Code, VSCodium, Cursor and others) are removed from your home directory.",
        );

        if self.extensions.loading && self.extensions.items.is_empty() {
            loading(ui, "Scanning installed extensions...");
            return;
        }
        if let Some(error) = &self.extensions.error {
            error_banner(ui, error);
            if primary_button(ui, "Try again").clicked() {
                self.start_extension_scan();
            }
            return;
        }

        let query = self.extensions.query.to_lowercase();
        let indices: Vec<usize> = self
            .extensions
            .items
            .iter()
            .enumerate()
            .filter(|(_, entry)| {
                query.is_empty()
                    || format!("{} {} {}", entry.name, entry.description, entry.source)
                        .to_lowercase()
                        .contains(&query)
            })
            .map(|(index, _)| index)
            .collect();

        if indices.is_empty() {
            if self.extensions.items.is_empty() {
                empty_state(
                    ui,
                    self.icons.logo(ui.ctx()).as_ref(),
                    "No extensions found",
                    "GNOME Shell extensions and editor extensions are detected automatically.",
                );
            } else {
                empty_state(
                    ui,
                    self.icons.logo(ui.ctx()).as_ref(),
                    "No matches",
                    "Try a different search term.",
                );
            }
            return;
        }

        let mut pending: Option<PendingAction> = None;
        for index in indices {
            let entry = &self.extensions.items[index];
            let texture = if entry.kind == ExtensionKind::Gnome {
                self.icons.texture_first(
                    ui.ctx(),
                    &[
                        entry.icon.as_str(),
                        "application-x-addon",
                        "preferences-plugin",
                        "application-x-executable",
                    ],
                    None,
                )
            } else {
                self.icons.texture_first(
                    ui.ctx(),
                    &[
                        entry.icon.as_str(),
                        "text-editor",
                        "application-x-executable",
                    ],
                    None,
                )
            };
            let (toggle, remove) = extension_card(ui, entry, texture.as_ref());
            if toggle {
                pending = Some(PendingAction::ExtensionToggle(
                    entry.clone(),
                    !entry.enabled,
                ));
            }
            if remove {
                pending = Some(PendingAction::ExtensionRemove(entry.clone()));
            }
        }
        if let Some(action) = pending {
            self.request_action(action);
        }
    }
}

fn extension_card(
    ui: &mut egui::Ui,
    entry: &ExtensionEntry,
    texture: Option<&egui::TextureHandle>,
) -> (bool, bool) {
    let mut toggle = false;
    let mut remove = false;
    card(ui, |ui| {
        let colors = ui_palette(ui);
        ui.horizontal(|ui| {
            icon_tile(ui, texture, &entry.name, 38.0);
            ui.add_space(2.0);
            let content_width = (ui.available_width() - 200.0).max(240.0);
            ui.vertical(|ui| {
                ui.set_max_width(content_width);
                ui.horizontal(|ui| {
                    ui.label(strong_text(&entry.name, 14.5));
                    tag(
                        ui,
                        &format!("{} · {}", entry.source, entry.scope.label()),
                        if entry.kind == ExtensionKind::Gnome {
                            colors.info
                        } else {
                            colors.violet
                        },
                    );
                    if entry.kind == ExtensionKind::Gnome {
                        if entry.enabled {
                            pill(ui, "Enabled", colors.success);
                        } else {
                            pill(ui, "Disabled", colors.neutral);
                        }
                    }
                });
                if !entry.description.is_empty() {
                    dim(ui, shorten(&entry.description, 280));
                }
                let mut details = Vec::new();
                if !entry.version.is_empty() {
                    details.push(format!("Version: {}", entry.version));
                }
                if !entry.note.is_empty() {
                    details.push(entry.note.clone());
                }
                if !details.is_empty() {
                    small(ui, details.join("  ·  "));
                }
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if entry.can_remove && danger_button(ui, "Remove").clicked() {
                    remove = true;
                }
                if entry.can_toggle {
                    let label = if entry.enabled { "Disable" } else { "Enable" };
                    if subtle_button(ui, label).clicked() {
                        toggle = true;
                    }
                }
            });
        });
    });
    (toggle, remove)
}

/// Keep long extension descriptions readable without turning one card into a
/// full page of text.
fn shorten(text: &str, limit: usize) -> String {
    crate::util::shorten(text, limit)
}
