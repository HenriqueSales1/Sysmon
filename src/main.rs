#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod cleaner;
mod collector;
mod gpu;
mod icons;
mod release_check;
mod settings;
mod shared;
mod sysutil;
mod tray;
mod ui;
mod ui_theme;
mod winget;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use eframe::egui;
use winit::platform::windows::{IconExtWindows, WindowExtWindows};

pub const WINDOW_TITLE: &str = "Sysmon";

   fn main() -> eframe::Result {
    if std::env::args().any(|a| a == "--window") {
        let (_window_lock, _) = tray::named_lock(r"Local\Sysmon.Window.InUse").map_err(app_error)?;
        return run_window();
    }
    let (_tray_lock, already_running) =
        tray::named_lock(r"Local\Sysmon.Tray.SingleInstance").map_err(app_error)?;
    if already_running {
        return Ok(());
    }
    tray::run().map_err(app_error)
}

fn app_error(error: std::io::Error) -> eframe::Error {
    eframe::Error::AppCreation(Box::new(error))
}

fn run_window() -> eframe::Result {
    let ctx = egui::Context::default();
    egui_extras::install_image_loaders(&ctx);
    ui_theme::install_fonts(&ctx);
    let state: shared::SharedState = Arc::new(Mutex::new(shared::Shared::default()));

    {
        let ctx = ctx.clone();
        collector::spawn(state.clone(), Duration::from_secs(1), move |_| ctx.request_repaint());
    }

    let start_tab = std::env::args().find_map(|a| a.strip_prefix("--tab=").map(str::to_string));

    let start_theme = std::env::args().find_map(|a| a.strip_prefix("--theme=").map(str::to_string));

    let (win_w, win_h) = settings::load_window_size()
        .map(|(w, h)| (w.max(ui_theme::MIN_WINDOW[0]), h.max(ui_theme::MIN_WINDOW[1])))
        .unwrap_or((ui_theme::DEFAULT_WINDOW[0], ui_theme::DEFAULT_WINDOW[1]));

    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icons/sysmon.png"))
        .expect("ícone da janela Sysmon incorporado");
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(WINDOW_TITLE)
            .with_inner_size([win_w, win_h])
            .with_min_inner_size(ui_theme::MIN_WINDOW)
            .with_icon(icon),
        ..Default::default()
    };

    eframe::run_native_ext(
        WINDOW_TITLE,
        options,
        Some(ctx),
        Box::new(move |cc| {
            if let Some(window) = cc.winit_window() {
                window.set_taskbar_icon(Some(winit::window::Icon::from_resource(1, None)?));
            }
            Ok(Box::new(ui::SysmonApp::new(state, start_tab.as_deref(), start_theme.as_deref())))
        }),
    )
}