//! Small shared building blocks for the pages.

use eframe::egui;
use egui::{
    Color32, CornerRadius, FontFamily, FontId, Margin, RichText, Stroke, TextureHandle,
};

use crate::app::{ACCENT, DANGER, WARNING};

/// Typeface used for names, headings and buttons.
pub fn semibold() -> FontFamily {
    FontFamily::Name("semibold".into())
}

pub fn strong_text(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text.into()).size(size).family(semibold())
}

/// Colours read on a dark page need more light; colours on white paper need
/// less. This keeps a single accent usable in both themes.
fn readable(color: Color32, dark: bool) -> Color32 {
    if dark {
        color.gamma_multiply(1.28)
    } else {
        color.gamma_multiply(0.82)
    }
}

pub fn accent_text(ui: &egui::Ui) -> Color32 {
    readable(ACCENT, ui.visuals().dark_mode)
}

pub fn card_fill(ui: &egui::Ui) -> Color32 {
    if ui.visuals().dark_mode {
        Color32::from_rgb(25, 27, 31)
    } else {
        Color32::WHITE
    }
}

pub fn card_stroke(ui: &egui::Ui) -> Color32 {
    if ui.visuals().dark_mode {
        Color32::from_rgb(41, 44, 50)
    } else {
        Color32::from_rgb(230, 226, 219)
    }
}

fn page_fill(ui: &egui::Ui) -> Color32 {
    if ui.visuals().dark_mode {
        Color32::from_rgb(17, 18, 21)
    } else {
        Color32::from_rgb(246, 244, 240)
    }
}

fn weak_text(ui: &egui::Ui) -> Color32 {
    if ui.visuals().dark_mode {
        Color32::from_rgb(148, 149, 155)
    } else {
        Color32::from_rgb(118, 113, 105)
    }
}

pub fn muted(ui: &egui::Ui) -> Color32 {
    weak_text(ui)
}

/// Surface for contextual selection toolbars that float above a list.
pub fn action_bar_frame(ui: &egui::Ui) -> egui::Frame {
    egui::Frame::new()
        .fill(if ui.visuals().dark_mode {
            Color32::from_rgb(29, 31, 36)
        } else {
            Color32::from_rgb(251, 249, 245)
        })
        .stroke(Stroke::new(1.0, card_stroke(ui)))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(14, 10))
}

pub fn card(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new()
        .fill(card_fill(ui))
        .stroke(Stroke::new(1.0, card_stroke(ui)))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::symmetric(16, 13))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui);
        });
    ui.add_space(8.0);
}

pub fn pill(ui: &mut egui::Ui, text: &str, color: Color32) {
    let dark = ui.visuals().dark_mode;
    egui::Frame::new()
        .fill(color.gamma_multiply(if dark { 0.20 } else { 0.10 }))
        .corner_radius(CornerRadius::same(5))
        .inner_margin(Margin::symmetric(6, 2))
        .show(ui, |ui| {
            ui.label(
                RichText::new(text)
                    .size(10.0)
                    .family(semibold())
                    .color(readable(color, dark)),
            );
        });
}

/// Quiet metadata marker: a small colour dot with upper-case text. Used for
/// package sources and scopes so cards do not turn into a wall of bubbles.
pub fn tag(ui: &mut egui::Ui, text: &str, color: Color32) {
    ui.horizontal(|ui| {
        ui.add_space(3.0);
        let (rect, _) = ui.allocate_exact_size(egui::vec2(7.0, 7.0), egui::Sense::hover());
        ui.painter().circle_filled(rect.center(), 3.0, color);
        ui.label(
            RichText::new(text.to_uppercase())
                .size(9.5)
                .family(semibold())
                .color(weak_text(ui)),
        );
    });
}

pub fn dim(ui: &mut egui::Ui, text: impl Into<String>) {
    ui.label(RichText::new(text.into()).size(12.5).color(weak_text(ui)));
}

pub fn small(ui: &mut egui::Ui, text: impl Into<String>) {
    ui.label(RichText::new(text.into()).size(11.0).color(weak_text(ui)));
}

pub fn section_title(ui: &mut egui::Ui, title: &str, description: &str) {
    ui.add_space(10.0);
    ui.label(strong_text(title, 15.0));
    if !description.is_empty() {
        ui.add_space(1.0);
        dim(ui, description);
    }
    ui.add_space(9.0);
}

fn banner(ui: &mut egui::Ui, text: &str, accent: Color32) {
    let dark = ui.visuals().dark_mode;
    let fill = if dark {
        Color32::from_rgb(25, 27, 31)
    } else {
        Color32::from_rgb(252, 250, 246)
    };
    egui::Frame::new()
        .fill(fill)
        .stroke(Stroke::new(1.0, card_stroke(ui)))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(14, 11))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (bar, _) =
                    ui.allocate_exact_size(egui::vec2(3.0, 17.0), egui::Sense::hover());
                ui.painter()
                    .rect_filled(bar, CornerRadius::same(2), accent);
                ui.add_space(5.0);
                ui.add(
                    egui::Label::new(
                        RichText::new(text)
                            .size(12.5)
                            .color(ui.visuals().text_color()),
                    )
                    .wrap(),
                );
            });
        });
    ui.add_space(10.0);
}

pub fn note(ui: &mut egui::Ui, text: &str) {
    banner(ui, text, ACCENT);
}

pub fn warning_banner(ui: &mut egui::Ui, text: &str) {
    banner(ui, text, WARNING);
}

pub fn error_banner(ui: &mut egui::Ui, text: &str) {
    banner(ui, text, DANGER);
}

pub fn loading(ui: &mut egui::Ui, text: &str) {
    ui.add_space(52.0);
    ui.vertical_centered(|ui| {
        ui.spinner();
        ui.add_space(10.0);
        dim(ui, text);
    });
    ui.add_space(52.0);
}

pub fn empty_state(
    ui: &mut egui::Ui,
    logo: Option<&TextureHandle>,
    title: &str,
    body: &str,
) {
    ui.add_space(56.0);
    ui.vertical_centered(|ui| {
        if let Some(texture) = logo {
            icon_tile(ui, Some(texture), "TuxUninstaller", 54.0);
        }
        ui.add_space(15.0);
        ui.label(strong_text(title, 17.0));
        ui.add_space(4.0);
        ui.label(
            RichText::new(body)
                .size(12.5)
                .color(weak_text(ui)),
        );
    });
    ui.add_space(56.0);
}

pub fn search_box(ui: &mut egui::Ui, value: &mut String, hint: &str, width: f32) {
    egui::Frame::new()
        .fill(card_fill(ui))
        .stroke(Stroke::new(1.0, card_stroke(ui)))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(10, 5))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let (rect, _) =
                    ui.allocate_exact_size(egui::vec2(13.0, 13.0), egui::Sense::hover());
                let center = rect.center() - egui::vec2(1.0, 1.0);
                let stroke = Stroke::new(1.4, weak_text(ui));
                ui.painter().circle_stroke(center, 4.2, stroke);
                ui.painter().line_segment(
                    [center + egui::vec2(3.0, 3.0), center + egui::vec2(6.2, 6.2)],
                    stroke,
                );
                ui.add(
                    egui::TextEdit::singleline(value)
                        .hint_text(hint)
                        .frame(egui::Frame::NONE)
                        .desired_width(width),
                );
            });
        });
}

/// Primary actions use ink instead of the accent. It keeps the screen calm and
/// lets the accent stay reserved for state and selection.
pub fn primary_button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    let dark = ui.visuals().dark_mode;
    let fill = if dark {
        Color32::from_rgb(238, 236, 231)
    } else {
        Color32::from_rgb(28, 29, 33)
    };
    let color = if dark {
        Color32::from_rgb(20, 21, 24)
    } else {
        Color32::WHITE
    };
    ui.add(
        egui::Button::new(
            RichText::new(text)
                .family(semibold())
                .size(12.5)
                .color(color),
        )
        .fill(fill)
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(8))
        .min_size(egui::vec2(0.0, 32.0)),
    )
}

/// Muted, outlined call to action used for destructive row actions.
pub fn danger_button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    let dark = ui.visuals().dark_mode;
    ui.add(
        egui::Button::new(
            RichText::new(text)
                .family(semibold())
                .size(12.0)
                .color(readable(DANGER, dark)),
        )
        .fill(Color32::TRANSPARENT)
        .stroke(Stroke::new(1.0, DANGER.gamma_multiply(0.42)))
        .corner_radius(CornerRadius::same(8))
        .min_size(egui::vec2(0.0, 30.0)),
    )
}

/// Solid red button for the final confirmation step in dialogs.
pub fn destructive_confirm_button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    ui.add(
        egui::Button::new(
            RichText::new(text)
                .family(semibold())
                .size(12.5)
                .color(Color32::WHITE),
        )
        .fill(DANGER.gamma_multiply(0.92))
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(8))
        .min_size(egui::vec2(0.0, 32.0)),
    )
}

pub fn subtle_button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    ui.add(
        egui::Button::new(
            RichText::new(text)
                .size(12.0)
                .color(ui.visuals().text_color()),
        )
        .fill(Color32::TRANSPARENT)
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(8))
        .min_size(egui::vec2(0.0, 30.0)),
    )
}

/// A compact square selection control used by the cache and leftover lists.
pub fn check_box(ui: &mut egui::Ui, checked: bool) -> bool {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(18.0, 18.0), egui::Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let radius = CornerRadius::same(5);
    if checked {
        ui.painter().rect_filled(rect, radius, ACCENT);
        let points = vec![
            egui::pos2(rect.left() + 4.3, rect.center().y - 0.2),
            egui::pos2(rect.center().x - 0.6, rect.bottom() - 4.4),
            egui::pos2(rect.right() - 3.7, rect.top() + 4.6),
        ];
        ui.painter()
            .add(egui::Shape::line(points, Stroke::new(1.8, Color32::WHITE)));
    } else {
        let border = if response.hovered() {
            if ui.visuals().dark_mode {
                Color32::from_rgb(110, 114, 122)
            } else {
                Color32::from_rgb(158, 152, 142)
            }
        } else if ui.visuals().dark_mode {
            Color32::from_rgb(80, 84, 92)
        } else {
            Color32::from_rgb(196, 190, 180)
        };
        ui.painter().rect(
            rect,
            radius,
            Color32::TRANSPARENT,
            Stroke::new(1.3, border),
            egui::StrokeKind::Inside,
        );
    }
    if response.clicked() {
        !checked
    } else {
        checked
    }
}

/// A sliding switch for settings rows. The knob eases between positions so
/// toggling feels physical rather than instant.
pub fn switch(ui: &mut egui::Ui, checked: bool) -> bool {
    let dark = ui.visuals().dark_mode;
    let id = ui.next_auto_id();
    let t = ui.ctx().animate_bool_with_time(id, checked, 0.13);
    let (rect, response) = ui.allocate_exact_size(egui::vec2(38.0, 21.0), egui::Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let off = if dark {
        Color32::from_rgb(58, 62, 69)
    } else {
        Color32::from_rgb(211, 205, 196)
    };
    let track = off.lerp_to_gamma(ACCENT, t);
    ui.painter()
        .rect_filled(rect, CornerRadius::same(11), track);
    let knob_x = egui::lerp(
        rect.left() + 11.0..=rect.right() - 11.0,
        t,
    );
    let knob = if dark {
        Color32::from_rgb(244, 242, 237)
    } else {
        Color32::WHITE
    };
    ui.painter().circle_filled(
        egui::pos2(knob_x, rect.center().y),
        8.0,
        knob,
    );
    if t > 0.02 {
        ui.ctx().request_repaint();
    }
    if response.clicked() {
        !checked
    } else {
        checked
    }
}

pub fn icon_tile(
    ui: &mut egui::Ui,
    texture: Option<&TextureHandle>,
    name: &str,
    size: f32,
) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::hover());
    let radius = CornerRadius::same((size * 0.24) as u8);
    match texture {
        Some(texture) => {
            egui::Image::new((texture.id(), egui::vec2(size, size)))
                .corner_radius(radius)
                .paint_at(ui, rect);
        }
        None => {
            let colors = [
                Color32::from_rgb(122, 113, 104),
                Color32::from_rgb(96, 110, 120),
                Color32::from_rgb(112, 101, 120),
                Color32::from_rgb(101, 113, 100),
                Color32::from_rgb(127, 107, 91),
                Color32::from_rgb(93, 106, 116),
            ];
            let hash = name
                .bytes()
                .fold(0u32, |acc, byte| acc.wrapping_mul(31).wrapping_add(byte as u32));
            let color = colors[(hash as usize) % colors.len()];
            ui.painter().rect_filled(rect, radius, color);
            let letter = name
                .chars()
                .find(|value| value.is_alphanumeric())
                .map(|value| value.to_uppercase().to_string())
                .unwrap_or_else(|| "?".to_string());
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                letter,
                FontId::new(size * 0.40, semibold()),
                Color32::from_rgb(244, 242, 237),
            );
        }
    }
}

pub fn source_color(source: crate::packages::Source) -> Color32 {
    use crate::packages::Source;
    match source {
        Source::System => Color32::from_rgb(126, 132, 140),
        Source::Flatpak => Color32::from_rgb(74, 132, 196),
        Source::Snap => Color32::from_rgb(148, 94, 176),
        Source::AppImage => ACCENT,
        Source::Local => Color32::from_rgb(176, 110, 62),
    }
}

pub fn page_background(ui: &egui::Ui) -> Color32 {
    page_fill(ui)
}
