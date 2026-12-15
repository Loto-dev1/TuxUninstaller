//! History page.

use eframe::egui;
use egui::{Align, Layout, RichText};

use crate::app::{Dialog, Page, PendingAction, TuxApp};
use crate::settings::{pretty_time, HistoryEntry};
use crate::theme::ui_palette;
use crate::ui::common::strong_text;
use crate::ui::common::{
    card, dim, empty_state, error_banner, loading, note, pill, search_box, subtle_button,
};

impl TuxApp {
    pub(crate) fn ui_history(&mut self, ui: &mut egui::Ui) {
        let search_focus = self.take_search_focus(Page::History);
        let mut indices: Vec<usize> = Vec::new();
        ui.horizontal(|ui| {
            search_box(
                ui,
                Page::History.search_id(),
                &mut self.history.query,
                "Search history...",
                320.0,
                search_focus,
            );
            let query = self.history.query.to_lowercase();
            indices = self
                .history
                .entries
                .iter()
                .enumerate()
                .filter(|(_, entry)| history_matches(entry, &query))
                .map(|(index, _)| index)
                .collect();
            let text = if query.is_empty() {
                format!("{} activities", self.history.entries.len())
            } else {
                format!(
                    "{} of {} activities",
                    indices.len(),
                    self.history.entries.len()
                )
            };
            dim(ui, text);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if !self.history.entries.is_empty() && subtle_button(ui, "Clear history").clicked()
                {
                    self.request_action(PendingAction::ClearHistory);
                }
            });
        });
        ui.add_space(8.0);
        note(
            ui,
            "The history is stored only on this computer in ~/.local/state/tuxuninstaller.",
        );

        if self.history.loading && self.history.entries.is_empty() {
            loading(ui, "Loading history...");
            return;
        }
        if let Some(error) = &self.history.error {
            error_banner(ui, error);
            return;
        }
        if self.history.entries.is_empty() {
            empty_state(
                ui,
                self.icons.logo(ui.ctx()).as_ref(),
                "No activity yet",
                "Removals, cleanups, startup changes and updates will be logged here.",
            );
            return;
        }
        if indices.is_empty() {
            empty_state(
                ui,
                self.icons.logo(ui.ctx()).as_ref(),
                "No matching activity",
                "Try a different search term.",
            );
            return;
        }

        let mut details: Option<HistoryEntry> = None;
        for index in indices {
            let entry = &self.history.entries[index];
            if history_card(ui, entry) {
                details = Some(entry.clone());
            }
        }
        if let Some(entry) = details {
            self.dialog = Some(Dialog::Info {
                title: format!("{} · {}", action_label(&entry.action), entry.target),
                body: format!(
                    "Action: {}\nTarget: {}\nTime: {}\nStatus: {}\n\n{}",
                    action_label(&entry.action),
                    entry.target,
                    pretty_time(&entry.time),
                    if entry.success {
                        "Successful"
                    } else {
                        "Failed"
                    },
                    entry.detail
                ),
            });
        }
    }
}

pub(crate) fn action_label(action: &str) -> &'static str {
    match action {
        "uninstall" => "Application removed",
        "cleanup" => "Cleanup",
        "leftover" => "Leftover files removed",
        "update" => "Updates installed",
        "startup" => "Startup changed",
        "extension" => "Extension changed",
        "history" => "History changed",
        _ => "Activity",
    }
}

fn history_matches(entry: &HistoryEntry, query: &str) -> bool {
    query.is_empty()
        || format!(
            "{} {} {} {} {}",
            action_label(&entry.action),
            entry.action,
            entry.target,
            pretty_time(&entry.time),
            entry.detail
        )
        .to_lowercase()
        .contains(query)
}

fn history_card(ui: &mut egui::Ui, entry: &HistoryEntry) -> bool {
    let mut show_details = false;
    card(ui, |ui| {
        let colors = ui_palette(ui);
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    ui.label(strong_text(action_label(&entry.action), 14.0));
                    ui.label(
                        RichText::new(format!("· {}", entry.target))
                            .size(14.0)
                            .color(ui.visuals().weak_text_color()),
                    );
                    pill(
                        ui,
                        if entry.success { "Success" } else { "Failed" },
                        if entry.success {
                            colors.success
                        } else {
                            colors.danger
                        },
                    );
                });
                dim(ui, pretty_time(&entry.time));
                if !entry.detail.trim().is_empty() {
                    let first = entry.detail.lines().next().unwrap_or("");
                    let mut short: String = first.chars().take(160).collect();
                    if first.chars().count() > 160 {
                        short.push_str("...");
                    }
                    dim(ui, short);
                }
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if subtle_button(ui, "Details").clicked() {
                    show_details = true;
                }
            });
        });
    });
    show_details
}
