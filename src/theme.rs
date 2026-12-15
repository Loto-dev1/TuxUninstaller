//! Theme preference, colour palettes and Linux desktop theme detection.

use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

use eframe::egui;
use egui::{Color32, CornerRadius, Stroke};
use serde::{Deserialize, Serialize};

/// User-selectable theme preference, persisted in the settings file.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    #[default]
    System,
    Light,
    Dark,
}

impl ThemeMode {
    pub const ALL: [Self; 3] = [Self::System, Self::Light, Self::Dark];

    pub fn label(self) -> &'static str {
        match self {
            Self::System => "System",
            Self::Light => "Light",
            Self::Dark => "Dark",
        }
    }

    /// Resolve the preference to a concrete egui theme.
    pub fn resolve(self, system: egui::Theme) -> egui::Theme {
        match self {
            Self::System => system,
            Self::Light => egui::Theme::Light,
            Self::Dark => egui::Theme::Dark,
        }
    }
}

/// All colours used by the interface. Keeping them in one place makes both
/// themes consistent and lets us validate contrast in tests.
#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub dark: bool,
    pub canvas: Color32,
    pub sidebar: Color32,
    pub panel: Color32,
    pub elevated: Color32,
    pub border: Color32,
    pub border_strong: Color32,
    pub text: Color32,
    pub text_muted: Color32,
    pub accent: Color32,
    pub accent_hover: Color32,
    pub accent_text: Color32,
    pub on_accent: Color32,
    pub success: Color32,
    pub warning: Color32,
    pub danger: Color32,
    pub danger_hover: Color32,
    pub on_danger: Color32,
    pub info: Color32,
    pub violet: Color32,
    pub neutral: Color32,
    pub primary_button: Color32,
    pub primary_button_hover: Color32,
    pub primary_button_text: Color32,
    pub switch_off: Color32,
    pub switch_off_hover: Color32,
    pub switch_knob: Color32,
    pub checkbox_border: Color32,
    pub checkbox_border_hover: Color32,
    pub track: Color32,
    pub action_bar: Color32,
    pub banner_fill: Color32,
    pub input_fill: Color32,
    pub card_hover_border: Color32,
    pub overlay_fill: Color32,
    pub shadow_alpha: u8,
}

const LIGHT: Palette = Palette {
    dark: false,
    canvas: Color32::from_rgb(0xF6, 0xF7, 0xF9),
    sidebar: Color32::from_rgb(0xEE, 0xF1, 0xF5),
    panel: Color32::from_rgb(0xFF, 0xFF, 0xFF),
    elevated: Color32::from_rgb(0xF1, 0xF4, 0xF8),
    border: Color32::from_rgb(0xDC, 0xE1, 0xE8),
    border_strong: Color32::from_rgb(0xC5, 0xCD, 0xD8),
    text: Color32::from_rgb(0x1E, 0x24, 0x30),
    text_muted: Color32::from_rgb(0x58, 0x62, 0x73),
    accent: Color32::from_rgb(0xB1, 0x60, 0x1C),
    accent_hover: Color32::from_rgb(0xC3, 0x6A, 0x1F),
    accent_text: Color32::from_rgb(0x91, 0x4F, 0x17),
    on_accent: Color32::from_rgb(0xFF, 0xFF, 0xFF),
    success: Color32::from_rgb(0x15, 0x80, 0x3D),
    warning: Color32::from_rgb(0xB4, 0x53, 0x09),
    danger: Color32::from_rgb(0xDC, 0x26, 0x26),
    danger_hover: Color32::from_rgb(0xB9, 0x1C, 0x1C),
    on_danger: Color32::from_rgb(0xFF, 0xFF, 0xFF),
    info: Color32::from_rgb(0x1D, 0x6F, 0xA5),
    violet: Color32::from_rgb(0x6D, 0x4A, 0xA8),
    neutral: Color32::from_rgb(0x6B, 0x72, 0x80),
    primary_button: Color32::from_rgb(0x1E, 0x24, 0x30),
    primary_button_hover: Color32::from_rgb(0x35, 0x3E, 0x4E),
    primary_button_text: Color32::from_rgb(0xFF, 0xFF, 0xFF),
    switch_off: Color32::from_rgb(0xCB, 0xD2, 0xDC),
    switch_off_hover: Color32::from_rgb(0xB7, 0xC0, 0xCD),
    switch_knob: Color32::from_rgb(0xFF, 0xFF, 0xFF),
    checkbox_border: Color32::from_rgb(0xB9, 0xC2, 0xCE),
    checkbox_border_hover: Color32::from_rgb(0x8F, 0x9B, 0xAA),
    track: Color32::from_rgb(0xE7, 0xEB, 0xF1),
    action_bar: Color32::from_rgb(0xF8, 0xFA, 0xFC),
    banner_fill: Color32::from_rgb(0xFF, 0xFF, 0xFF),
    input_fill: Color32::from_rgb(0xFF, 0xFF, 0xFF),
    card_hover_border: Color32::from_rgb(0xAA, 0xB6, 0xC4),
    overlay_fill: Color32::from_rgb(0xFF, 0xFF, 0xFF),
    shadow_alpha: 40,
};

const DARK: Palette = Palette {
    dark: true,
    canvas: Color32::from_rgb(0x12, 0x14, 0x17),
    sidebar: Color32::from_rgb(0x1A, 0x1D, 0x23),
    panel: Color32::from_rgb(0x1A, 0x1D, 0x23),
    elevated: Color32::from_rgb(0x23, 0x27, 0x30),
    border: Color32::from_rgb(0x2C, 0x31, 0x3C),
    border_strong: Color32::from_rgb(0x3B, 0x43, 0x52),
    text: Color32::from_rgb(0xEC, 0xEE, 0xF2),
    text_muted: Color32::from_rgb(0x9B, 0xA1, 0xAE),
    accent: Color32::from_rgb(0xE3, 0x7B, 0x24),
    accent_hover: Color32::from_rgb(0xF0, 0x8A, 0x2E),
    accent_text: Color32::from_rgb(0xE3, 0x7B, 0x24),
    // Dark ink on the warm accent reads better than white here and keeps
    // checkmarks and selected controls above AA contrast.
    on_accent: Color32::from_rgb(0x12, 0x14, 0x17),
    success: Color32::from_rgb(0x22, 0xC5, 0x5E),
    warning: Color32::from_rgb(0xF5, 0x9E, 0x0B),
    danger: Color32::from_rgb(0xEF, 0x44, 0x44),
    danger_hover: Color32::from_rgb(0xF8, 0x71, 0x71),
    on_danger: Color32::from_rgb(0x12, 0x14, 0x17),
    info: Color32::from_rgb(0x5F, 0xB3, 0xD9),
    violet: Color32::from_rgb(0xB3, 0x9D, 0xDB),
    neutral: Color32::from_rgb(0x9B, 0xA1, 0xAE),
    primary_button: Color32::from_rgb(0xEC, 0xEE, 0xF2),
    primary_button_hover: Color32::from_rgb(0xFF, 0xFF, 0xFF),
    primary_button_text: Color32::from_rgb(0x12, 0x14, 0x17),
    switch_off: Color32::from_rgb(0x3A, 0x40, 0x4D),
    switch_off_hover: Color32::from_rgb(0x4A, 0x52, 0x62),
    switch_knob: Color32::from_rgb(0xEC, 0xEE, 0xF2),
    checkbox_border: Color32::from_rgb(0x4A, 0x52, 0x62),
    checkbox_border_hover: Color32::from_rgb(0x6B, 0x76, 0x89),
    track: Color32::from_rgb(0x23, 0x27, 0x30),
    action_bar: Color32::from_rgb(0x23, 0x27, 0x30),
    banner_fill: Color32::from_rgb(0x1A, 0x1D, 0x23),
    input_fill: Color32::from_rgb(0x12, 0x14, 0x17),
    card_hover_border: Color32::from_rgb(0x3B, 0x43, 0x52),
    overlay_fill: Color32::from_rgb(0x1A, 0x1D, 0x23),
    shadow_alpha: 120,
};

pub fn palette(dark: bool) -> &'static Palette {
    if dark {
        &DARK
    } else {
        &LIGHT
    }
}

pub fn ui_palette(ui: &egui::Ui) -> &'static Palette {
    palette(ui.visuals().dark_mode)
}

impl Palette {
    /// Build the egui visuals for this palette.
    pub fn visuals(&self) -> egui::Visuals {
        let mut visuals = if self.dark {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        };
        visuals.dark_mode = self.dark;
        visuals.panel_fill = self.canvas;
        visuals.window_fill = self.overlay_fill;
        visuals.extreme_bg_color = self.input_fill;
        visuals.text_edit_bg_color = Some(self.input_fill);
        visuals.faint_bg_color = self.elevated;
        visuals.weak_text_color = Some(self.text_muted);
        visuals.warn_fg_color = self.warning;
        visuals.error_fg_color = self.danger;
        visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, self.text);
        visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, self.border);
        visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, self.text);
        visuals.widgets.inactive.weak_bg_fill = self.panel;
        visuals.widgets.inactive.bg_fill = self.panel;
        visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, self.border);
        visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, self.text);
        visuals.widgets.hovered.weak_bg_fill = self.elevated;
        visuals.widgets.hovered.bg_fill = self.elevated;
        visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, self.border_strong);
        visuals.widgets.hovered.expansion = 0.5;
        visuals.widgets.active.fg_stroke = Stroke::new(1.0, self.on_accent);
        visuals.widgets.active.weak_bg_fill = self.accent;
        visuals.widgets.active.bg_fill = self.accent;
        visuals.widgets.active.bg_stroke = Stroke::new(1.0, self.accent);
        visuals.widgets.open.fg_stroke = Stroke::new(1.0, self.text);
        visuals.widgets.open.weak_bg_fill = self.elevated;
        visuals.widgets.open.bg_fill = self.elevated;
        visuals.widgets.open.bg_stroke = Stroke::new(1.0, self.border_strong);
        visuals.window_stroke = Stroke::new(1.0, self.border);
        visuals.selection.bg_fill = self
            .accent
            .gamma_multiply(if self.dark { 0.32 } else { 0.22 });
        visuals.selection.stroke = Stroke::new(1.0, self.accent);
        visuals.hyperlink_color = self.accent_text;
        visuals.widgets.noninteractive.corner_radius = CornerRadius::same(8);
        visuals.widgets.inactive.corner_radius = CornerRadius::same(8);
        visuals.widgets.hovered.corner_radius = CornerRadius::same(8);
        visuals.widgets.active.corner_radius = CornerRadius::same(8);
        visuals.menu_corner_radius = CornerRadius::same(10);
        visuals.window_corner_radius = CornerRadius::same(14);
        visuals.window_shadow = egui::epaint::Shadow {
            offset: [0, 8],
            blur: 28,
            spread: 0,
            color: Color32::from_black_alpha(self.shadow_alpha.saturating_add(10)),
        };
        visuals.popup_shadow = egui::epaint::Shadow {
            offset: [0, 5],
            blur: 18,
            spread: 0,
            color: Color32::from_black_alpha(self.shadow_alpha.saturating_sub(20)),
        };
        visuals
    }
}

/// Detect the desktop colour scheme. Prefers the XDG Desktop Portal
/// `org.freedesktop.appearance` `color-scheme` setting and falls back to the
/// GTK configuration when the portal is unavailable.
pub fn detect_system_theme() -> egui::Theme {
    if let Some(theme) = detect_portal_theme() {
        return theme;
    }
    if let Some(theme) = detect_gtk_theme() {
        return theme;
    }
    egui::Theme::Light
}

fn run_with_timeout(args: &[&str], timeout: Duration) -> Option<String> {
    let args: Vec<String> = args.iter().map(|value| value.to_string()).collect();
    if args.is_empty() {
        return None;
    }
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let output = Command::new(&args[0])
            .args(&args[1..])
            .env("LC_ALL", "C.UTF-8")
            .env("LANG", "C.UTF-8")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .output();
        let text = output.ok().and_then(|output| {
            if !output.status.success() {
                return None;
            }
            Some(String::from_utf8_lossy(&output.stdout).into_owned())
        });
        let _ = tx.send(text);
    });
    rx.recv_timeout(timeout).ok().flatten()
}

fn detect_portal_theme() -> Option<egui::Theme> {
    let output = run_with_timeout(
        &[
            "gdbus",
            "call",
            "--session",
            "--dest",
            "org.freedesktop.portal.Desktop",
            "--object-path",
            "/org/freedesktop/portal/desktop",
            "--method",
            "org.freedesktop.portal.Settings.Read",
            "org.freedesktop.appearance",
            "color-scheme",
        ],
        Duration::from_millis(900),
    )?;
    parse_portal_color_scheme(&output)
}

/// Parse the gdbus reply for `org.freedesktop.appearance` `color-scheme`.
/// 0 = no preference, 1 = prefer dark, 2 = prefer light.
fn parse_portal_color_scheme(output: &str) -> Option<egui::Theme> {
    let after = output.split("uint32").nth(1)?;
    let digits: String = after
        .trim_start()
        .chars()
        .take_while(|ch| ch.is_ascii_digit())
        .collect();
    match digits.as_str() {
        "1" => Some(egui::Theme::Dark),
        "2" => Some(egui::Theme::Light),
        _ => None,
    }
}

fn gtk_settings_paths() -> Vec<PathBuf> {
    let config = crate::util::config_home();
    vec![
        config.join("gtk-4.0").join("settings.ini"),
        config.join("gtk-3.0").join("settings.ini"),
    ]
}

fn detect_gtk_theme() -> Option<egui::Theme> {
    if let Ok(value) = std::env::var("GTK_THEME") {
        let lower = value.trim().to_ascii_lowercase();
        if !lower.is_empty() {
            if lower.contains("dark") {
                return Some(egui::Theme::Dark);
            }
            if lower.contains("light") {
                return Some(egui::Theme::Light);
            }
        }
    }
    for path in gtk_settings_paths() {
        if let Ok(text) = std::fs::read_to_string(path) {
            if let Some(theme) = parse_gtk_settings(&text) {
                return Some(theme);
            }
        }
    }
    // GNOME stores the preference in GSettings; this is still a GTK fallback
    // for systems where the portal service is not running.
    if let Some(output) = run_with_timeout(
        &[
            "gsettings",
            "get",
            "org.gnome.desktop.interface",
            "color-scheme",
        ],
        Duration::from_millis(700),
    ) {
        let lower = output.to_ascii_lowercase();
        if lower.contains("prefer-dark") {
            return Some(egui::Theme::Dark);
        }
        if lower.contains("prefer-light") || lower.contains("default") {
            return Some(egui::Theme::Light);
        }
    }
    if let Some(output) = run_with_timeout(
        &[
            "gsettings",
            "get",
            "org.gnome.desktop.interface",
            "gtk-theme",
        ],
        Duration::from_millis(700),
    ) {
        let lower = output.to_ascii_lowercase();
        if lower.contains("dark") {
            return Some(egui::Theme::Dark);
        }
        if !lower.trim().is_empty() {
            return Some(egui::Theme::Light);
        }
    }
    None
}

fn parse_gtk_settings(text: &str) -> Option<egui::Theme> {
    let mut prefer_dark: Option<bool> = None;
    let mut theme_name = String::new();
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        let value = value.trim();
        match key {
            "gtk-application-prefer-dark-theme" => {
                prefer_dark = match value.to_ascii_lowercase().as_str() {
                    "1" | "true" | "yes" => Some(true),
                    "0" | "false" | "no" => Some(false),
                    _ => None,
                };
            }
            "gtk-theme-name" => theme_name = value.to_string(),
            _ => {}
        }
    }
    if prefer_dark == Some(true) {
        return Some(egui::Theme::Dark);
    }
    if theme_name.to_ascii_lowercase().contains("dark") {
        return Some(egui::Theme::Dark);
    }
    if let Some(value) = prefer_dark {
        return Some(if value {
            egui::Theme::Dark
        } else {
            egui::Theme::Light
        });
    }
    if !theme_name.trim().is_empty() {
        return Some(egui::Theme::Light);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn luminance(color: Color32) -> f32 {
        fn channel(value: u8) -> f32 {
            let value = value as f32 / 255.0;
            if value <= 0.04045 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        }
        let [r, g, b, _] = color.to_array();
        0.2126 * channel(r) + 0.7152 * channel(g) + 0.0722 * channel(b)
    }

    fn contrast(foreground: Color32, background: Color32) -> f32 {
        let a = luminance(foreground);
        let b = luminance(background);
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn dark_palette_matches_specification() {
        let p = palette(true);
        assert_eq!(p.canvas, Color32::from_rgb(0x12, 0x14, 0x17));
        assert_eq!(p.sidebar, Color32::from_rgb(0x1A, 0x1D, 0x23));
        assert_eq!(p.panel, Color32::from_rgb(0x1A, 0x1D, 0x23));
        assert_eq!(p.elevated, Color32::from_rgb(0x23, 0x27, 0x30));
        assert_eq!(p.border, Color32::from_rgb(0x2C, 0x31, 0x3C));
        assert_eq!(p.text, Color32::from_rgb(0xEC, 0xEE, 0xF2));
        assert_eq!(p.text_muted, Color32::from_rgb(0x9B, 0xA1, 0xAE));
        assert_eq!(p.accent, Color32::from_rgb(0xE3, 0x7B, 0x24));
        assert_eq!(p.accent_hover, Color32::from_rgb(0xF0, 0x8A, 0x2E));
        assert_eq!(p.success, Color32::from_rgb(0x22, 0xC5, 0x5E));
        assert_eq!(p.warning, Color32::from_rgb(0xF5, 0x9E, 0x0B));
        assert_eq!(p.danger, Color32::from_rgb(0xEF, 0x44, 0x44));
        let light = palette(false);
        assert_eq!(light.accent, Color32::from_rgb(0xB1, 0x60, 0x1C));
        assert_eq!(light.accent_hover, Color32::from_rgb(0xC3, 0x6A, 0x1F));
    }

    #[test]
    fn both_themes_have_readable_contrast() {
        for dark in [false, true] {
            let p = palette(dark);
            for surface in [p.canvas, p.panel, p.elevated] {
                assert!(
                    contrast(p.text, surface) >= 7.0,
                    "primary text contrast failed on {surface:?} (dark={dark})"
                );
                assert!(
                    contrast(p.text_muted, surface) >= 4.5,
                    "secondary text contrast failed on {surface:?} (dark={dark})"
                );
            }
            assert!(
                contrast(p.accent_text, p.canvas) >= 4.5,
                "accent text contrast failed (dark={dark})"
            );
            assert!(
                contrast(p.accent_text, p.panel) >= 4.5,
                "accent text contrast on cards failed (dark={dark})"
            );
            assert!(
                contrast(p.on_accent, p.accent) >= 4.0,
                "text on accent failed (dark={dark})"
            );
            assert!(
                contrast(p.primary_button_text, p.primary_button) >= 7.0,
                "primary button contrast failed (dark={dark})"
            );
            assert!(
                contrast(p.on_danger, p.danger) >= 4.5,
                "danger button contrast failed (dark={dark})"
            );
            for semantic in [p.success, p.warning, p.danger] {
                assert!(
                    contrast(semantic, p.panel) >= 4.4,
                    "semantic contrast failed for {semantic:?} (dark={dark})"
                );
            }
        }
    }

    #[test]
    fn portal_color_scheme_parser() {
        assert_eq!(
            parse_portal_color_scheme("(<<uint32 1>>,)\n"),
            Some(egui::Theme::Dark)
        );
        assert_eq!(
            parse_portal_color_scheme("(<<uint32 2>>,)\n"),
            Some(egui::Theme::Light)
        );
        assert_eq!(parse_portal_color_scheme("(<<uint32 0>>,)\n"), None);
        assert_eq!(parse_portal_color_scheme("garbage"), None);
    }

    #[test]
    fn gtk_settings_parser_prefers_dark_and_theme_names() {
        assert_eq!(
            parse_gtk_settings(
                "[Settings]\ngtk-application-prefer-dark-theme=true\ngtk-theme-name=Adwaita\n"
            ),
            Some(egui::Theme::Dark)
        );
        assert_eq!(
            parse_gtk_settings("[Settings]\ngtk-theme-name=Adwaita-dark\n"),
            Some(egui::Theme::Dark)
        );
        assert_eq!(
            parse_gtk_settings(
                "[Settings]\ngtk-application-prefer-dark-theme=false\ngtk-theme-name=Breeze\n"
            ),
            Some(egui::Theme::Light)
        );
    }
}
