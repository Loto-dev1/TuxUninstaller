//! Application icon discovery, decoding and texture caching.
//!
//! Icons are read from the standard freedesktop icon theme locations, including
//! Flatpak and Snap export directories. SVG icons are rasterised in-process so
//! no external tool is needed.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions};

use crate::util::{data_home, home};

const ICON_PX: u32 = 96;
const PER_FRAME_BUDGET: usize = 8;

pub struct IconCache {
    entries: HashMap<String, Option<TextureHandle>>,
    logo: Option<Option<TextureHandle>>,
    budget: usize,
}

impl Default for IconCache {
    fn default() -> Self {
        Self::new()
    }
}

impl IconCache {
    pub fn new() -> Self {
        Self {
            entries: HashMap::new(),
            logo: None,
            budget: PER_FRAME_BUDGET,
        }
    }

    /// Allow a fixed number of new decodes per frame so a long list fills in
    /// smoothly instead of blocking the first paint.
    pub fn begin_frame(&mut self) {
        self.budget = PER_FRAME_BUDGET;
    }

    pub fn texture(
        &mut self,
        ctx: &egui::Context,
        name: &str,
        base_dir: Option<&Path>,
    ) -> Option<TextureHandle> {
        let name = name.trim();
        if name.is_empty() {
            return None;
        }
        let key = match base_dir {
            Some(dir) => format!("{}|{}", dir.display(), name),
            None => name.to_string(),
        };
        if let Some(cached) = self.entries.get(&key) {
            return cached.clone();
        }
        if self.budget == 0 {
            ctx.request_repaint();
            return None;
        }
        self.budget = self.budget.saturating_sub(1);
        let texture = resolve_icon(name, base_dir).and_then(|path| load_texture(ctx, &path));
        self.entries.insert(key, texture.clone());
        texture
    }

    /// Try several icon names in order, which lets callers express a
    /// fallback chain (for example an editor icon when an extension has none).
    pub fn texture_first(
        &mut self,
        ctx: &egui::Context,
        names: &[&str],
        base_dir: Option<&Path>,
    ) -> Option<TextureHandle> {
        for name in names {
            if name.trim().is_empty() {
                continue;
            }
            if let Some(texture) = self.texture(ctx, name, base_dir) {
                return Some(texture);
            }
        }
        None
    }

    /// The bundled application mark, used in the sidebar and empty states.
    pub fn logo(&mut self, ctx: &egui::Context) -> Option<TextureHandle> {
        if let Some(cached) = &self.logo {
            return cached.clone();
        }
        let texture = decode_png(
            include_bytes!("../data/org.tuxuninstaller.TuxUninstaller.png"),
            96,
        )
        .map(|image| upload(ctx, "tuxuninstaller-logo", image));
        self.logo = Some(texture.clone());
        texture
    }
}

fn upload(ctx: &egui::Context, key: &str, image: ColorImage) -> TextureHandle {
    ctx.load_texture(key.to_string(), image, TextureOptions::LINEAR)
}

fn decode_png(bytes: &[u8], size: u32) -> Option<ColorImage> {
    let image = image::load_from_memory_with_format(bytes, image::ImageFormat::Png).ok()?;
    let image = image.thumbnail(size, size).to_rgba8();
    Some(ColorImage::from_rgba_unmultiplied(
        [image.width() as usize, image.height() as usize],
        image.as_raw(),
    ))
}

fn load_texture(ctx: &egui::Context, path: &Path) -> Option<TextureHandle> {
    let bytes = std::fs::read(path).ok()?;
    let extension = path
        .extension()
        .map(|value| value.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let image = match extension.as_str() {
        "png" => decode_png(&bytes, ICON_PX)?,
        "svg" => render_svg(&bytes, ICON_PX)?,
        _ => return None,
    };
    let key = format!("icon:{}", path.display());
    Some(upload(ctx, &key, image))
}

fn render_svg(bytes: &[u8], size: u32) -> Option<ColorImage> {
    let tree = usvg::Tree::from_data(
        bytes,
        &usvg::Options::default(),
        &usvg::Resolvers::default(),
    )
    .ok()?;
    let source = tree.size();
    if source.width() <= 0.0 || source.height() <= 0.0 {
        return None;
    }
    let scale = (size as f32 / source.width()).min(size as f32 / source.height());
    let offset_x = (size as f32 - source.width() * scale) / 2.0;
    let offset_y = (size as f32 - source.height() * scale) / 2.0;
    let mut pixmap = tiny_skia::Pixmap::new(size, size)?;
    let transform =
        tiny_skia::Transform::from_translate(offset_x, offset_y).pre_scale(scale, scale);
    resvg::render(&tree, transform, &mut pixmap.as_mut());
    let rgba = pixmap.take();
    let buffer = image::RgbaImage::from_raw(size, size, rgba)?;
    Some(ColorImage::from_rgba_unmultiplied(
        [size as usize, size as usize],
        buffer.as_raw(),
    ))
}

/// Resolve an icon name or path to a real file.
pub fn resolve_icon(name: &str, base_dir: Option<&Path>) -> Option<PathBuf> {
    let name = name.trim();
    if name.is_empty() {
        return None;
    }

    let direct = Path::new(name);
    if direct.is_absolute() {
        if direct.is_file() {
            return Some(direct.to_path_buf());
        }
        if direct.extension().is_none() {
            for ext in ["png", "svg"] {
                let candidate = direct.with_extension(ext);
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    } else if let Some(dir) = base_dir {
        let candidate = dir.join(direct);
        if candidate.is_file() {
            return Some(candidate);
        }
        if candidate.extension().is_none() {
            for ext in ["png", "svg"] {
                let candidate = candidate.with_extension(ext);
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }

    let file = Path::new(name)
        .file_name()
        .map(|value| value.to_string_lossy().to_string())
        .unwrap_or_else(|| name.to_string());
    let stem = file
        .strip_suffix(".png")
        .or_else(|| file.strip_suffix(".svg"))
        .or_else(|| file.strip_suffix(".xpm"))
        .unwrap_or(&file)
        .to_string();

    let size_dirs = ["128x128", "96x96", "64x64", "48x48", "256x256", "32x32"];
    let size_numbers = ["128", "96", "64", "48", "256", "32"];

    for root in icon_roots() {
        for theme in theme_order(&root) {
            let theme_dir = root.join(&theme);
            if !theme_dir.is_dir() {
                continue;
            }
            // Icons live in several category folders. Applications first,
            // then the generic folders used for add-ons, folders and actions.
            const CATEGORIES: [&str; 7] = [
                "apps",
                "mimetypes",
                "places",
                "preferences",
                "legacy",
                "actions",
                "status",
            ];
            // freedesktop layout: hicolor/128x128/apps/name.png
            for size in size_dirs {
                for category in CATEGORIES {
                    for ext in ["png", "svg"] {
                        let candidate = theme_dir
                            .join(size)
                            .join(category)
                            .join(format!("{stem}.{ext}"));
                        if candidate.is_file() {
                            return Some(candidate);
                        }
                    }
                }
            }
            // KDE layout: breeze/apps/64/name.svg, oxygen/base/64x64/...
            for size in size_numbers {
                for category in CATEGORIES {
                    for ext in ["png", "svg"] {
                        let candidate = theme_dir
                            .join(category)
                            .join(size)
                            .join(format!("{stem}.{ext}"));
                        if candidate.is_file() {
                            return Some(candidate);
                        }
                    }
                }
            }
            for category in CATEGORIES {
                for ext in ["svg", "png"] {
                    let candidate = theme_dir
                        .join("scalable")
                        .join(category)
                        .join(format!("{stem}.{ext}"));
                    if candidate.is_file() {
                        return Some(candidate);
                    }
                }
            }
            // Oxygen uses a "base" level below the theme name.
            for variant in ["base", "base+dark"] {
                let variant_dir = theme_dir.join(variant);
                if !variant_dir.is_dir() {
                    continue;
                }
                for size in size_numbers {
                    for category in CATEGORIES {
                        for ext in ["png", "svg"] {
                            let candidate = variant_dir
                                .join(format!("{size}x{size}"))
                                .join(category)
                                .join(format!("{stem}.{ext}"));
                            if candidate.is_file() {
                                return Some(candidate);
                            }
                        }
                    }
                }
            }
        }
        // Snap places a hicolor tree directly below its export folder, while
        // most pixmap-only applications use /usr/share/pixmaps.
        for ext in ["png", "svg"] {
            let candidate = root.join("pixmaps").join(format!("{stem}.{ext}"));
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }

    for ext in ["png", "svg"] {
        let candidate = Path::new("/usr/share/pixmaps").join(format!("{stem}.{ext}"));
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn icon_roots() -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = Vec::new();
    let mut push = |path: PathBuf| {
        if path.is_dir() && !roots.contains(&path) {
            roots.push(path);
        }
    };
    push(data_home().join("icons"));
    push(home().join(".icons"));
    if let Ok(value) = std::env::var("XDG_DATA_DIRS") {
        for entry in value.split(':').filter(|entry| !entry.is_empty()) {
            push(Path::new(entry).join("icons"));
        }
    }
    push(PathBuf::from("/usr/local/share/icons"));
    push(PathBuf::from("/usr/share/icons"));
    push(PathBuf::from("/var/lib/flatpak/exports/share/icons"));
    push(data_home().join("flatpak/exports/share/icons"));
    push(PathBuf::from("/var/lib/snapd/desktop/icons"));
    roots
}

fn theme_order(root: &Path) -> Vec<String> {
    let mut themes: Vec<String> = Vec::new();
    if let Some(current) = current_theme() {
        themes.push(current);
    }
    for name in [
        "hicolor",
        "Adwaita",
        "breeze",
        "breeze-dark",
        "Papirus",
        "Papirus-Dark",
        "Yaru",
        "elementary",
        "locolor",
        "Oxygen",
    ] {
        if !themes.iter().any(|item| item == name) {
            themes.push(name.to_string());
        }
    }
    if let Ok(entries) = std::fs::read_dir(root) {
        for entry in entries.flatten() {
            if entry.path().is_dir() {
                let name = entry.file_name().to_string_lossy().to_string();
                if !themes.iter().any(|item| item == &name) {
                    themes.push(name);
                }
            }
        }
    }
    themes
}

fn current_theme() -> Option<String> {
    if let Ok(value) = std::env::var("GTK_THEME") {
        let value = value.split(':').next().unwrap_or("").trim().to_string();
        if !value.is_empty() {
            return Some(value);
        }
    }
    let config = std::env::var("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| home().join(".config"));
    for file in ["gtk-4.0/settings.ini", "gtk-3.0/settings.ini"] {
        if let Some(value) = ini_value(&config.join(file), "gtk-icon-theme-name") {
            return Some(value);
        }
    }
    if let Some(value) = ini_value(&config.join("kdeglobals"), "Theme") {
        return Some(value);
    }
    None
}

fn ini_value(path: &Path, key: &str) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    for line in text.lines() {
        let line = line.trim();
        if let Some((name, value)) = line.split_once('=') {
            if name.trim().eq_ignore_ascii_case(key) {
                let value = value.trim().trim_matches('"').to_string();
                if !value.is_empty() {
                    return Some(value);
                }
            }
        }
    }
    None
}
