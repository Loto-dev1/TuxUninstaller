//! Small shared building blocks for the pages.

use eframe::egui;
use egui::{Color32, CornerRadius, FontFamily, FontId, Margin, RichText, Stroke, TextureHandle};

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
    let corner = CornerRadius::same(12);
    let inner = egui::Frame::new()
        .fill(card_fill(ui))
        .stroke(Stroke::new(1.0, card_stroke(ui)))
        .corner_radius(corner)
        .inner_margin(Margin::symmetric(16, 13))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui);
        });

    // A gentle animated outline makes cards feel responsive without turning
    // every list entry into a coloured button.
    let response = inner.response;
    let hover =
        ui.ctx()
            .animate_bool_with_time(response.id.with("card_hover"), response.hovered(), 0.14);
    if hover > 0.01 {
        let hot = if ui.visuals().dark_mode {
            Color32::from_rgb(74, 78, 85)
        } else {
            Color32::from_rgb(202, 193, 179)
        };
        let color = card_stroke(ui).lerp_to_gamma(hot, hover);
        ui.painter().rect_stroke(
            response.rect.shrink(0.5),
            corner,
            Stroke::new(1.0, color),
            egui::StrokeKind::Inside,
        );
    }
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
                let (bar, _) = ui.allocate_exact_size(egui::vec2(3.0, 17.0), egui::Sense::hover());
                ui.painter().rect_filled(bar, CornerRadius::same(2), accent);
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

pub fn empty_state(ui: &mut egui::Ui, logo: Option<&TextureHandle>, title: &str, body: &str) {
    ui.add_space(56.0);
    ui.vertical_centered(|ui| {
        if let Some(texture) = logo {
            icon_tile(ui, Some(texture), "TuxUninstaller", 54.0);
        }
        ui.add_space(15.0);
        ui.label(strong_text(title, 17.0));
        ui.add_space(4.0);
        ui.label(RichText::new(body).size(12.5).color(weak_text(ui)));
    });
    ui.add_space(56.0);
}

pub fn search_box(ui: &mut egui::Ui, value: &mut String, hint: &str, width: f32) {
    let mut inner_response = None;
    let frame = egui::Frame::new()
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
                let edit = egui::TextEdit::singleline(value)
                    .hint_text(hint)
                    .frame(egui::Frame::NONE)
                    .desired_width(width);
                inner_response = Some(ui.add(edit));
            });
        });

    let response = frame.response;
    let hover =
        ui.ctx()
            .animate_bool_with_time(response.id.with("search_hover"), response.hovered(), 0.12);
    let focused = inner_response
        .map(|response| response.has_focus())
        .unwrap_or(false);
    let focus = ui
        .ctx()
        .animate_bool_with_time(response.id.with("search_focus"), focused, 0.12);

    let base = card_stroke(ui);
    let hover_color = if ui.visuals().dark_mode {
        Color32::from_rgb(72, 76, 84)
    } else {
        Color32::from_rgb(204, 197, 186)
    };
    let ring = ACCENT.gamma_multiply(0.62);
    let color = base
        .lerp_to_gamma(hover_color, hover)
        .lerp_to_gamma(ring, focus);
    let rect = response.rect;
    ui.painter().rect_stroke(
        rect.shrink(0.5),
        CornerRadius::same(8),
        Stroke::new(1.0 + 0.35 * focus, color),
        egui::StrokeKind::Inside,
    );
}

/// A compact segmented selector used for list filters. Returns the newly
/// picked option, if the user clicked a different segment.
pub fn segmented<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    current: T,
    options: &[(T, &str)],
) -> Option<T> {
    if options.is_empty() {
        return None;
    }
    let dark = ui.visuals().dark_mode;
    let normal = FontId::new(11.5, FontFamily::Proportional);
    let selected_font = FontId::new(11.5, semibold());
    let padding = 10.0;
    let gap = 2.0;
    let outer_pad = 2.0;
    let height = 26.0;

    let widths: Vec<f32> = options
        .iter()
        .map(|(_, label)| {
            let normal_width = ui
                .painter()
                .layout_no_wrap((*label).to_owned(), normal.clone(), Color32::WHITE)
                .size()
                .x;
            let selected_width = ui
                .painter()
                .layout_no_wrap((*label).to_owned(), selected_font.clone(), Color32::WHITE)
                .size()
                .x;
            normal_width.max(selected_width) + padding * 2.0
        })
        .collect();
    let total_width = widths.iter().sum::<f32>()
        + gap * (options.len().saturating_sub(1)) as f32
        + outer_pad * 2.0;
    let (group_rect, _) = ui.allocate_exact_size(
        egui::vec2(total_width.ceil(), height + outer_pad * 2.0),
        egui::Sense::hover(),
    );

    let track_fill = if dark {
        Color32::from_rgb(31, 33, 38)
    } else {
        Color32::from_rgb(234, 230, 222)
    };
    ui.painter()
        .rect_filled(group_rect, CornerRadius::same(9), track_fill);

    let mut picked = None;
    let mut x = group_rect.left() + outer_pad;
    for (index, ((value, label), width)) in options.iter().zip(widths).enumerate() {
        let rect = egui::Rect::from_min_size(
            egui::pos2(x, group_rect.top() + outer_pad),
            egui::vec2(width, height),
        );
        let id = ui.next_auto_id().with(("segment", index));
        let response = ui.interact(rect, id, egui::Sense::click());
        let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
        let hover =
            ui.ctx()
                .animate_bool_with_time(id.with("segment_hover"), response.hovered(), 0.12);
        let selected = *value == current;
        let focus =
            ui.ctx()
                .animate_bool_with_time(id.with("segment_focus"), response.has_focus(), 0.12);
        if selected {
            ui.painter().rect(
                rect,
                CornerRadius::same(7),
                card_fill(ui),
                Stroke::new(1.0, card_stroke(ui)),
                egui::StrokeKind::Inside,
            );
        } else if hover > 0.01 {
            let tint = if dark {
                Color32::from_white_alpha((6.0 * hover) as u8)
            } else {
                Color32::from_black_alpha((5.0 * hover) as u8)
            };
            ui.painter().rect_filled(rect, CornerRadius::same(7), tint);
        }
        let text_color = if selected {
            ui.visuals().strong_text_color()
        } else if hover > 0.5 {
            ui.visuals().text_color()
        } else {
            weak_text(ui)
        };
        let font = if selected {
            selected_font.clone()
        } else {
            normal.clone()
        };
        let galley = ui
            .painter()
            .layout_no_wrap((*label).to_owned(), font, text_color);
        let position = rect.center() - galley.size() * 0.5;
        ui.painter().galley(position, galley, text_color);
        if focus > 0.01 {
            ui.painter().rect_stroke(
                rect.shrink(1.0),
                CornerRadius::same(7),
                Stroke::new(1.0, ACCENT.gamma_multiply(0.55 * focus)),
                egui::StrokeKind::Inside,
            );
        }
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::RadioButton, true, selected, *label)
        });
        if response.clicked() && !selected {
            picked = Some(*value);
        }
        x += width + gap;
    }
    picked
}

/// Colour set for the shared painted button. Keeping the fills separate from
/// the geometry lets the call sites stay short and readable.
struct ButtonColors {
    fill: Color32,
    hover_fill: Color32,
    stroke: Color32,
    hover_stroke: Color32,
    text: Color32,
    hover_text: Color32,
}

/// Shared painted button so every call site gets the same smooth hover and
/// pressed feedback regardless of its colour scheme.
fn painted_button(
    ui: &mut egui::Ui,
    text: &str,
    font: FontId,
    height: f32,
    padding_x: f32,
    colors: ButtonColors,
) -> egui::Response {
    let ButtonColors {
        fill: base_fill,
        hover_fill,
        stroke: base_stroke,
        hover_stroke,
        text: base_text,
        hover_text,
    } = colors;
    let enabled = ui.is_enabled();
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font, base_text);
    let size = egui::vec2((galley.size().x + padding_x * 2.0).ceil(), height);
    let sense = if enabled {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(size, sense);
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let hover = if enabled {
        ui.ctx()
            .animate_bool_with_time(response.id.with("hover"), response.hovered(), 0.11)
    } else {
        0.0
    };
    let focus =
        ui.ctx()
            .animate_bool_with_time(response.id.with("focus"), response.has_focus(), 0.11);
    let pressed = enabled && response.is_pointer_button_down_on();
    let fill = if pressed {
        base_fill.gamma_multiply(0.88)
    } else {
        base_fill.lerp_to_gamma(hover_fill, hover)
    };
    let stroke = base_stroke.lerp_to_gamma(hover_stroke, hover);
    let color = base_text.lerp_to_gamma(hover_text, hover);
    let fill = if enabled {
        fill
    } else {
        fill.gamma_multiply(0.5)
    };
    let stroke = if enabled {
        stroke
    } else {
        stroke.gamma_multiply(0.5)
    };
    let color = if enabled {
        color
    } else {
        color.gamma_multiply(0.5)
    };
    ui.painter().rect(
        rect,
        CornerRadius::same(8),
        fill,
        Stroke::new(1.0, stroke),
        egui::StrokeKind::Inside,
    );
    let text_pos = rect.center() - galley.size() * 0.5;
    ui.painter().galley(text_pos, galley, color);
    if focus > 0.01 {
        // Keyboard users need to see which control will react to Enter/Space.
        ui.painter().rect_stroke(
            rect.expand(2.0),
            CornerRadius::same(10),
            Stroke::new(1.2, ACCENT.gamma_multiply(0.55 * focus)),
            egui::StrokeKind::Middle,
        );
    }
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, text));
    response
}

/// Primary actions use ink instead of the accent. It keeps the screen calm and
/// lets the accent stay reserved for state and selection.
pub fn primary_button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    let dark = ui.visuals().dark_mode;
    let base_fill = if dark {
        Color32::from_rgb(238, 236, 231)
    } else {
        Color32::from_rgb(28, 29, 33)
    };
    let hover_fill = if dark {
        Color32::WHITE
    } else {
        Color32::from_rgb(48, 51, 58)
    };
    let color = if dark {
        Color32::from_rgb(20, 21, 24)
    } else {
        Color32::WHITE
    };
    painted_button(
        ui,
        text,
        FontId::new(12.5, semibold()),
        32.0,
        14.0,
        ButtonColors {
            fill: base_fill,
            hover_fill,
            stroke: Color32::TRANSPARENT,
            hover_stroke: Color32::TRANSPARENT,
            text: color,
            hover_text: color,
        },
    )
}

/// Muted, outlined call to action used for destructive row actions.
pub fn danger_button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    let dark = ui.visuals().dark_mode;
    let text_color = readable(DANGER, dark);
    let hover_fill = DANGER.gamma_multiply(if dark { 0.16 } else { 0.08 });
    painted_button(
        ui,
        text,
        FontId::new(12.0, semibold()),
        30.0,
        12.0,
        ButtonColors {
            fill: Color32::TRANSPARENT,
            hover_fill,
            stroke: DANGER.gamma_multiply(0.42),
            hover_stroke: DANGER.gamma_multiply(0.78),
            text: text_color,
            hover_text: text_color,
        },
    )
}

/// Solid red button for the final confirmation step in dialogs.
pub fn destructive_confirm_button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    painted_button(
        ui,
        text,
        FontId::new(12.5, semibold()),
        32.0,
        14.0,
        ButtonColors {
            fill: DANGER.gamma_multiply(0.92),
            hover_fill: DANGER,
            stroke: Color32::TRANSPARENT,
            hover_stroke: Color32::TRANSPARENT,
            text: Color32::WHITE,
            hover_text: Color32::WHITE,
        },
    )
}

pub fn subtle_button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    let dark = ui.visuals().dark_mode;
    painted_button(
        ui,
        text,
        FontId::new(12.0, FontFamily::Proportional),
        30.0,
        10.0,
        ButtonColors {
            fill: Color32::TRANSPARENT,
            hover_fill: if dark {
                Color32::from_white_alpha(9)
            } else {
                Color32::from_black_alpha(6)
            },
            stroke: Color32::TRANSPARENT,
            hover_stroke: Color32::TRANSPARENT,
            text: ui.visuals().text_color(),
            hover_text: ui.visuals().strong_text_color(),
        },
    )
}

/// A compact square selection control used by the cache and leftover lists.
pub fn check_box(ui: &mut egui::Ui, checked: bool) -> bool {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(18.0, 18.0), egui::Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let radius = CornerRadius::same(5);
    let hover = ui.ctx().animate_bool_with_time(
        response.id.with("checkbox_hover"),
        response.hovered(),
        0.12,
    );
    if checked {
        let fill = ACCENT.lerp_to_gamma(ACCENT.gamma_multiply(1.10), hover);
        ui.painter().rect_filled(rect, radius, fill);
        let points = vec![
            egui::pos2(rect.left() + 4.3, rect.center().y - 0.2),
            egui::pos2(rect.center().x - 0.6, rect.bottom() - 4.4),
            egui::pos2(rect.right() - 3.7, rect.top() + 4.6),
        ];
        ui.painter()
            .add(egui::Shape::line(points, Stroke::new(1.8, Color32::WHITE)));
    } else {
        let base = if ui.visuals().dark_mode {
            Color32::from_rgb(80, 84, 92)
        } else {
            Color32::from_rgb(196, 190, 180)
        };
        let hot = if ui.visuals().dark_mode {
            Color32::from_rgb(118, 122, 130)
        } else {
            Color32::from_rgb(156, 149, 138)
        };
        let border = base.lerp_to_gamma(hot, hover);
        let tint = if ui.visuals().dark_mode {
            Color32::from_white_alpha((6.0 * hover) as u8)
        } else {
            Color32::from_black_alpha((4.0 * hover) as u8)
        };
        ui.painter().rect(
            rect,
            radius,
            tint,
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
    let hover = ui
        .ctx()
        .animate_bool_with_time(id.with("switch_hover"), response.hovered(), 0.12);
    let off = if dark {
        Color32::from_rgb(58, 62, 69)
    } else {
        Color32::from_rgb(211, 205, 196)
    };
    let off_hover = if dark {
        Color32::from_rgb(72, 76, 84)
    } else {
        Color32::from_rgb(198, 191, 181)
    };
    let track = off.lerp_to_gamma(off_hover, hover).lerp_to_gamma(ACCENT, t);
    ui.painter()
        .rect_filled(rect, CornerRadius::same(11), track);
    if hover > 0.01 {
        ui.painter().rect_stroke(
            rect.expand(2.5),
            CornerRadius::same(13),
            Stroke::new(
                1.0,
                ACCENT.gamma_multiply(if dark { 0.42 * hover } else { 0.30 * hover }),
            ),
            egui::StrokeKind::Middle,
        );
    }
    let knob_x = egui::lerp(rect.left() + 11.0..=rect.right() - 11.0, t);
    let knob = if dark {
        Color32::from_rgb(244, 242, 237)
    } else {
        Color32::WHITE
    };
    ui.painter()
        .circle_filled(egui::pos2(knob_x, rect.center().y), 8.0 + 0.4 * hover, knob);
    if t > 0.02 || hover > 0.02 {
        ui.ctx().request_repaint();
    }
    if response.clicked() {
        !checked
    } else {
        checked
    }
}

pub fn icon_tile(ui: &mut egui::Ui, texture: Option<&TextureHandle>, name: &str, size: f32) {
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
            let hash = name.bytes().fold(0u32, |acc, byte| {
                acc.wrapping_mul(31).wrapping_add(byte as u32)
            });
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
