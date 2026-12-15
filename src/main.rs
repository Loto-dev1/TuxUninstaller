mod app;
mod app_updates;
mod cleanup;
mod detect;
mod extensions;
mod icons;
mod leftovers;
mod packages;
mod settings;
mod sound;
mod startup;
mod theme;
mod ui;
mod updates;
mod util;

use eframe::egui;

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("TuxUninstaller")
            .with_app_id("org.tuxuninstaller.TuxUninstaller")
            .with_inner_size([1140.0, 780.0])
            .with_min_inner_size([900.0, 600.0])
            .with_icon(app_icon()),
        ..Default::default()
    };
    eframe::run_native(
        "TuxUninstaller",
        options,
        Box::new(|cc| Ok(Box::new(app::TuxApp::new(cc)))),
    )
}

/// The window icon is the same artwork that ships with the desktop file, so
/// task bars and alt-tab show the correct mark on every platform.
pub(crate) fn app_icon() -> egui::IconData {
    const PNG: &[u8] = include_bytes!("../data/icon-128.png");
    if let Ok(image) = image::load_from_memory_with_format(PNG, image::ImageFormat::Png) {
        let image = image.to_rgba8();
        return egui::IconData {
            width: image.width(),
            height: image.height(),
            rgba: image.into_raw(),
        };
    }
    egui::IconData {
        width: 1,
        height: 1,
        rgba: vec![0, 0, 0, 0],
    }
}
