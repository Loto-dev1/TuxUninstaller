//! Leftovers page.

use eframe::egui;
use egui::{Align, Layout, RichText};

use crate::app::{Page, PendingAction, TuxApp};
use crate::leftovers::{leftover_summary, Leftover};
use crate::theme::ui_palette;
use crate::ui::common::{
    action_bar_frame, card, check_box, danger_button, dim, empty_state, error_banner, icon_tile,
    loading, muted, note, pill, primary_button, search_box, small, strong_text, subtle_button,
    switch, tag,
};
use crate::util::human_size;

impl TuxApp {
    pub(crate) fn ui_leftovers(&mut self, ui: &mut egui::Ui) {
        let search_focus = self.take_search_focus(Page::Leftovers);
        ui.horizontal(|ui| {
            search_box(
                ui,
                Page::Leftovers.search_id(),
                &mut self.leftovers.query,
                "Search folders...",
                300.0,
                search_focus,
            );
            ui.add_space(4.0);
            let next = switch(ui, self.leftovers.show_all);
            if next != self.leftovers.show_all {
                self.leftovers.show_all = next;
            }
            ui.add_space(2.0);
            ui.label(
                RichText::new("Show folders that may still be in use")
                    .size(12.5)
                    .color(muted(ui)),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let orphans: Vec<&Leftover> = self
                    .leftovers
                    .items
                    .iter()
                    .filter(|item| item.likely_orphan)
                    .collect();
                let size: u64 = orphans.iter().map(|item| item.size).sum();
                dim(
                    ui,
                    format!("{} likely orphans · {}", orphans.len(), human_size(size)),
                );
            });
        });
        ui.add_space(8.0);
        note(
            ui,
            "Only top-level folders in ~/.config, ~/.local/share, ~/.var/app and ~/snap are listed. Folders that might still belong to an installed application are hidden by default.",
        );

        if self.leftovers.loading && self.leftovers.items.is_empty() {
            loading(ui, "Looking for leftover files...");
            return;
        }
        if let Some(error) = &self.leftovers.error {
            error_banner(ui, error);
            if primary_button(ui, "Try again").clicked() {
                self.start_leftover_scan();
            }
            return;
        }

        let selected_items: Vec<Leftover> = self
            .leftovers
            .items
            .iter()
            .filter(|item| self.leftovers.selected.contains(&item.key))
            .cloned()
            .collect();
        if !selected_items.is_empty() {
            action_bar(ui, self, &selected_items);
        }

        let query = self.leftovers.query.to_lowercase();
        let show_all = self.leftovers.show_all;
        let indices: Vec<usize> = self
            .leftovers
            .items
            .iter()
            .enumerate()
            .filter(|(_, item)| show_all || item.likely_orphan)
            .filter(|(_, item)| item_matches(item, &query))
            .map(|(index, _)| index)
            .collect();

        if indices.is_empty() {
            if self.leftovers.items.is_empty() {
                empty_state(
                    ui,
                    self.icons.logo(ui.ctx()).as_ref(),
                    "Nothing left behind",
                    "No user data folders without a matching application were found.",
                );
            } else if !query.is_empty() {
                empty_state(
                    ui,
                    self.icons.logo(ui.ctx()).as_ref(),
                    "No matching folders",
                    if self.leftovers.show_all {
                        "Try a different search term."
                    } else {
                        "Nothing matches this search. Folders that may still be in use are hidden; enable the option above to inspect them."
                    },
                );
            } else {
                empty_state(
                    ui,
                    self.icons.logo(ui.ctx()).as_ref(),
                    "No orphaned folders",
                    "All remaining folders may still belong to installed applications. Enable the option above to inspect them.",
                );
            }
            return;
        }

        let mut selection_changes: Vec<(String, bool)> = Vec::new();
        for index in indices {
            let item = &self.leftovers.items[index];
            let checked = self.leftovers.selected.contains(&item.key);
            let texture = self
                .icons
                .texture_first(ui.ctx(), &["folder", "folder-open"], None);
            let toggled = leftover_card(ui, item, checked, texture.as_ref());
            if let Some(value) = toggled {
                selection_changes.push((item.key.clone(), value));
            }
        }
        for (key, checked) in selection_changes {
            if checked {
                self.leftovers.selected.insert(key);
            } else {
                self.leftovers.selected.remove(&key);
            }
        }
    }
}

/// Search folder names and paths, with a compact fallback so `foo-bar` also
/// matches `FooBar` and reverse-DNS paths keep working.
fn item_matches(item: &Leftover, query: &str) -> bool {
    if query.is_empty() {
        return true;
    }
    let haystack = format!("{} {} {}", item.name, item.kind, item.path).to_lowercase();
    if haystack.contains(query) {
        return true;
    }
    let compact_query = compact(query);
    !compact_query.is_empty() && compact(&haystack).contains(&compact_query)
}

fn compact(value: &str) -> String {
    value
        .chars()
        .filter(|ch| ch.is_alphanumeric())
        .flat_map(|ch| ch.to_lowercase())
        .collect()
}

fn action_bar(ui: &mut egui::Ui, app: &mut TuxApp, selected: &[Leftover]) {
    let total: u64 = selected.iter().map(|item| item.size).sum();
    action_bar_frame(ui).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(strong_text(
                format!("{} selected · {}", selected.len(), human_size(total)),
                13.5,
            ));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let label = if app.settings.use_trash {
                    "Move to trash"
                } else {
                    "Delete permanently"
                };
                let clicked = if app.settings.use_trash {
                    primary_button(ui, label).clicked()
                } else {
                    danger_button(ui, label).clicked()
                };
                if clicked {
                    app.leftovers.selected.clear();
                    app.request_action(PendingAction::Leftovers(selected.to_vec()));
                }
                if subtle_button(ui, "Clear selection").clicked() {
                    app.leftovers.selected.clear();
                }
            });
        });
    });
    ui.add_space(10.0);
}

fn leftover_card(
    ui: &mut egui::Ui,
    item: &Leftover,
    checked: bool,
    texture: Option<&egui::TextureHandle>,
) -> Option<bool> {
    let mut value = None;
    card(ui, |ui| {
        let colors = ui_palette(ui);
        let tag_color = if item.likely_orphan {
            colors.accent
        } else {
            colors.warning
        };
        ui.horizontal(|ui| {
            let next = check_box(ui, checked);
            if next != checked {
                value = Some(next);
            }
            ui.add_space(4.0);
            icon_tile(ui, texture, &item.name, 32.0);
            ui.add_space(2.0);
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    ui.label(strong_text(&item.name, 14.5));
                    tag(ui, &item.kind, tag_color);
                    if !item.likely_orphan {
                        pill(ui, "May be in use", colors.warning);
                    }
                });
                dim(ui, leftover_summary(item));
                if !item.match_note.is_empty() {
                    small(ui, &item.match_note);
                }
                small(ui, &item.path);
            });
        });
    });
    value
}
