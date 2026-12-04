#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod cleaner;
mod collector;
mod fsclean;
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

pub const WINDOW_TITLE: &str = "Sysmon";

   fn main() -> eframe::Result {
    if std::env::args().any(|a| a == "--window") {
        return run_window();
    }
    if tray::already_running() {
        return Ok(());
    }
    tray::run()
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
        Box::new(move |_cc| Ok(Box::new(ui::SysmonApp::new(state, start_tab.as_deref(), start_theme.as_deref())))),
    )
}