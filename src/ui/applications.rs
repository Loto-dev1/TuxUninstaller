//! Applications page.

use eframe::egui;
use egui::{Align, CornerRadius, Layout, Margin, RichText, Stroke};

use crate::app::{Page, PendingAction, SourceFilter, TuxApp};
use crate::packages::{uninstall_preview, AppEntry};
use crate::theme::ui_palette;
use crate::ui::common::{
    card, card_fill, danger_button, dim, empty_state, error_banner, icon_tile, loading, note, pill,
    primary_button, search_box, small, source_color, strong_text, subtle_button, tag,
};

struct RowAction {
    remove: bool,
    toggle: bool,
}

impl TuxApp {
    pub(crate) fn ui_applications(&mut self, ui: &mut egui::Ui) {
        let search_focus = self.take_search_focus(Page::Applications);
        ui.horizontal(|ui| {
            search_box(
                ui,
                Page::Applications.search_id(),
                &mut self.apps.query,
                "Search applications...",
                320.0,
                search_focus,
            );
            egui::ComboBox::from_id_salt("source_filter")
                .selected_text(self.apps.source.label())
                .show_ui(ui, |ui| {
                    for filter in SourceFilter::ALL {
                        ui.selectable_value(&mut self.apps.source, filter, filter.label());
                    }
                });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if !self.apps.items.is_empty() {
                    dim(
                        ui,
                        format!(
                            "{} applications",
                            self.apps
                                .items
                                .iter()
                                .filter(|app| !app.protected || self.settings.show_protected)
                                .count()
                        ),
                    );
                }
            });
        });

        if let Some(offer) = self.leftover_offer.clone() {
            match leftover_offer_banner(ui, &offer) {
                OfferChoice::Scan => {
                    self.leftover_offer = None;
                    self.leftovers.query = offer.query;
                    // A new scan should never inherit a previous selection.
                    self.leftovers.selected.clear();
                    self.navigate(Page::Leftovers);
                    self.start_leftover_scan();
                    return;
                }
                OfferChoice::Dismiss => self.leftover_offer = None,
                OfferChoice::None => {}
            }
        }
        ui.add_space(8.0);

        let mut description = String::from(
            "Only applications that belong to you and can be removed safely. System packages and dependencies are protected.",
        );
        if self.apps.hidden_protected > 0 && !self.settings.show_protected {
            description.push_str(&format!(
                " {} protected entries are hidden. Show them in Settings if needed.",
                self.apps.hidden_protected
            ));
        }
        for warning in &self.apps.warnings {
            description.push(' ');
            description.push_str(warning);
        }
        note(ui, &description);

        if self.apps.loading && self.apps.items.is_empty() {
            loading(ui, "Scanning installed applications...");
            return;
        }
        if let Some(error) = &self.apps.error {
            error_banner(ui, error);
            if primary_button(ui, "Try again").clicked() {
                self.start_apps_scan();
            }
            return;
        }

        let query = self.apps.query.to_lowercase();
        let show_protected = self.settings.show_protected;
        let indices: Vec<usize> = self
            .apps
            .items
            .iter()
            .enumerate()
            .filter(|(_, app)| !app.protected || show_protected)
            .filter(|(_, app)| self.apps.source.matches(app.source))
            .filter(|(_, app)| {
                if query.is_empty() {
                    return true;
                }
                let haystack = format!(
                    "{} {} {} {} {}",
                    app.name,
                    app.description,
                    app.package.clone().unwrap_or_default(),
                    app.source.label(),
                    app.version
                )
                .to_lowercase();
                haystack.contains(&query)
            })
            .map(|(index, _)| index)
            .collect();

        if indices.is_empty() {
            if self.apps.items.is_empty() {
                empty_state(
                    ui,
                    self.icons.logo(ui.ctx()).as_ref(),
                    "No applications found",
                    "No installed applications were detected. System components are never offered for removal.",
                );
            } else {
                empty_state(
                    ui,
                    self.icons.logo(ui.ctx()).as_ref(),
                    "No matches",
                    "Try a different search term or source filter.",
                );
            }
            return;
        }

        let mut expanded = self.apps.expanded.clone();
        let mut pending: Option<PendingAction> = None;
        for index in indices {
            let app = &self.apps.items[index];
            let is_expanded = expanded.as_deref() == Some(app.key.as_str());
            let base = std::path::Path::new(&app.desktop_file).parent();
            let texture = self.icons.texture(ui.ctx(), &app.icon, base);
            let action = application_card(ui, app, is_expanded, texture.as_ref());
            if action.toggle {
                expanded = if is_expanded {
                    None
                } else {
                    Some(app.key.clone())
                };
            }
            if action.remove {
                pending = Some(PendingAction::Uninstall(app.clone()));
            }
        }
        self.apps.expanded = expanded;
        if let Some(action) = pending {
            self.request_action(action);
        }
    }
}

fn application_card(
    ui: &mut egui::Ui,
    app: &AppEntry,
    expanded: bool,
    texture: Option<&egui::TextureHandle>,
) -> RowAction {
    let mut action = RowAction {
        remove: false,
        toggle: false,
    };
    let color = source_color(ui, app.source);
    card(ui, |ui| {
        let colors = ui_palette(ui);
        ui.horizontal(|ui| {
            icon_tile(ui, texture, &app.name, 38.0);
            ui.add_space(2.0);
            let content_width = (ui.available_width() - 200.0).max(260.0);
            ui.vertical(|ui| {
                ui.set_max_width(content_width);
                ui.horizontal(|ui| {
                    ui.label(strong_text(&app.name, 14.5));
                    tag(ui, app.source.label(), color);
                    if app.protected {
                        pill(ui, "Protected", colors.warning);
                    }
                    if app.dependency {
                        pill(ui, "Dependency", colors.violet);
                    }
                    if app.legacy {
                        tag(ui, "Launcher missing", colors.warning);
                    }
                });
                if !app.description.is_empty() {
                    dim(ui, &app.description);
                }
                let mut details = Vec::new();
                if let Some(package) = &app.package {
                    details.push(format!("Package: {}", package));
                }
                if !app.version.is_empty() {
                    details.push(format!("Version: {}", app.version));
                }
                if !app.size_text.is_empty() {
                    details.push(app.size_text.clone());
                }
                if !app.installation.is_empty() {
                    details.push(format!("Installation: {}", app.installation));
                }
                if !details.is_empty() {
                    small(ui, details.join("  ·  "));
                }
                if app.protected && !app.protected_reason.is_empty() {
                    small(ui, format!("Protected: {}", app.protected_reason));
                }
            });
            let actions_width = 190.0;
            ui.add_space((ui.available_width() - actions_width).max(0.0));
            ui.allocate_ui_with_layout(
                egui::vec2(actions_width, 34.0),
                Layout::right_to_left(Align::Center),
                |ui| {
                    if app.protected {
                        ui.label(
                            RichText::new("Not removable")
                                .size(11.5)
                                .color(ui.visuals().weak_text_color()),
                        );
                    } else if danger_button(ui, "Remove").clicked() {
                        action.remove = true;
                    }
                    if subtle_button(ui, if expanded { "Hide" } else { "Details" }).clicked() {
                        action.toggle = true;
                    }
                },
            );
        });

        if expanded {
            ui.add_space(8.0);
            ui.separator();
            ui.add_space(6.0);
            egui::Grid::new(format!("details_{}", app.key))
                .num_columns(2)
                .spacing([18.0, 6.0])
                .show(ui, |ui| {
                    detail_row(ui, "Source", app.source.label());
                    if let Some(package) = &app.package {
                        detail_row(ui, "Package", package);
                    }
                    if !app.version.is_empty() {
                        detail_row(ui, "Version", &app.version);
                    }
                    if !app.installation.is_empty() {
                        detail_row(ui, "Installation", &app.installation);
                    }
                    if !app.exec_line.is_empty() {
                        detail_row(ui, "Command", &app.exec_line);
                    }
                    if !app.desktop_file.is_empty() {
                        detail_row(ui, "Launcher", &app.desktop_file);
                    }
                    if !app.appimage_path.is_empty() {
                        detail_row(ui, "AppImage", &app.appimage_path);
                    }
                    if !app.protected_reason.is_empty() {
                        detail_row(ui, "Protection", &app.protected_reason);
                    }
                    let preview = uninstall_preview(app);
                    if !preview.is_empty() && !app.protected {
                        ui.label(
                            RichText::new("REMOVAL")
                                .size(9.0)
                                .family(crate::ui::common::semibold())
                                .color(crate::ui::common::muted(ui)),
                        );
                        ui.label(RichText::new(preview).monospace().size(11.5));
                        ui.end_row();
                    }
                });
        }
    });
    action
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum OfferChoice {
    None,
    Scan,
    Dismiss,
}

fn leftover_offer_banner(ui: &mut egui::Ui, offer: &crate::app::LeftoverScanOffer) -> OfferChoice {
    let mut choice = OfferChoice::None;
    let success = ui_palette(ui).success;
    egui::Frame::new()
        .fill(card_fill(ui))
        .stroke(Stroke::new(1.0, success.gamma_multiply(0.30)))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(14, 11))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (bar, _) =
                    ui.allocate_exact_size(egui::vec2(3.0, 32.0), egui::Sense::hover());
                ui.painter().rect_filled(bar, CornerRadius::same(2), success);
                ui.add_space(5.0);
                let content_width = (ui.available_width() - 310.0).max(220.0);
                ui.vertical(|ui| {
                    ui.set_max_width(content_width);
                    ui.label(strong_text("Application removed", 13.5));
                    ui.label(
                        RichText::new(format!(
                            "Look for files {} left behind. Nothing is selected or removed automatically.",
                            offer.app_name
                        ))
                        .size(12.5)
                        .color(crate::ui::common::muted(ui)),
                    );
                });
                let actions_width = 300.0;
                ui.add_space((ui.available_width() - actions_width).max(0.0));
                ui.allocate_ui_with_layout(
                    egui::vec2(actions_width, 34.0),
                    Layout::right_to_left(Align::Center),
                    |ui| {
                        if primary_button(ui, "Scan for leftovers").clicked() {
                            choice = OfferChoice::Scan;
                        }
                        if subtle_button(ui, "Dismiss").clicked() {
                            choice = OfferChoice::Dismiss;
                        }
                    },
                );
            });
        });
    ui.add_space(10.0);
    choice
}

fn detail_row(ui: &mut egui::Ui, label: &str, value: &str) {
    ui.label(
        RichText::new(label.to_uppercase())
            .size(9.0)
            .family(crate::ui::common::semibold())
            .color(crate::ui::common::muted(ui)),
    );
    ui.label(RichText::new(value).size(11.5));
    ui.end_row();
}
