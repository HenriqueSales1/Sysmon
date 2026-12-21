#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod cleaner;
#[path = "../../../app/tauri/src/collector.rs"]
mod collector;
mod diagnostics;
#[path = "../../../app/tauri/src/disk.rs"]
mod disk;
#[path = "../../../app/tauri/src/gpu.rs"]
mod gpu;
mod icons;
#[path = "../../../app/tauri/src/pdh.rs"]
mod pdh;
mod release_check;
#[path = "../../../app/tauri/src/releases.rs"]
mod releases;
#[path = "../../../app/tauri/src/settings.rs"]
mod settings;
#[path = "../../../app/tauri/src/shared.rs"]
mod shared;
#[path = "../../../app/tauri/src/sysutil.rs"]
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
const WINDOW_LOCK: &str = r"Local\Sysmon.Window.InUse";
const TRAY_LOCK: &str = r"Local\Sysmon.Tray.SingleInstance";

fn main() -> eframe::Result {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.iter().any(|arg| arg == "--panel") {
        diagnostics::startup("painel", "iniciando painel");
        let replace = args.iter().any(|arg| arg == "--replace-panel");
        for _ in 0..if replace { 30 } else { 1 } {
            let (lock, already_running) = tray::named_lock(WINDOW_LOCK).inspect_err(|err| {
                diagnostics::startup("painel", format_args!("falha no controle de instância: {err}"));
            }).map_err(app_error)?;
            if !already_running {
                diagnostics::startup("painel", "inicializando interface egui/glow");
                return run_window().inspect_err(|err| {
                    diagnostics::startup("painel", format_args!("falha ao iniciar ou executar a interface: {err}"));
                });
            }
            drop(lock);
            if replace {
                std::thread::sleep(Duration::from_millis(100));
            }
        }
        diagnostics::startup("painel", "outra instância já possui o painel");
        return Ok(());
    }
    let open = args.iter().any(|arg| arg == "--window").then(|| ui::panel_options(&args));
    if open.is_some() {
        diagnostics::startup("inicializador", "abertura solicitada via --window");
    }
    for _ in 0..30 {
        let (lock, already_running) = tray::named_lock(TRAY_LOCK).inspect_err(|err| {
            diagnostics::startup("inicializador", format_args!("falha no controle de instância da bandeja: {err}"));
        }).map_err(app_error)?;
        if !already_running {
            diagnostics::startup("bandeja", "iniciando bandeja");
            return tray::run(open).inspect_err(|err| {
                diagnostics::startup("bandeja", format_args!("falha na bandeja: {err}"));
            }).map_err(app_error);
        }
        drop(lock);
        if open.is_none_or(tray::request_open) {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    diagnostics::startup("inicializador", "tempo esgotado ao enviar pedido à bandeja existente");
    Err(app_error(std::io::Error::new(
        std::io::ErrorKind::TimedOut, "A bandeja do Sysmon não respondeu.",
    )))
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
        collector::spawn(state.clone(), Duration::from_secs(1), true, move |_| ctx.request_repaint());
    }

    let start_tab = std::env::args().find_map(|a| a.strip_prefix("--tab=").map(str::to_string));

    let start_theme = std::env::args().find_map(|a| a.strip_prefix("--theme=").map(str::to_string));

    let (win_w, win_h) = settings::load_window_size()
        .map(|(w, h)| (w.max(ui_theme::MIN_WINDOW[0]), h.max(ui_theme::MIN_WINDOW[1])))
        .unwrap_or((ui_theme::DEFAULT_WINDOW[0], ui_theme::DEFAULT_WINDOW[1]));

    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../../../assets/icons/sysmon.png"))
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
                match winit::window::Icon::from_resource(1, None) {
                    Ok(icon) => window.set_taskbar_icon(Some(icon)),
                    Err(err) => diagnostics::startup("painel", format_args!("ícone de tarefa indisponível: {err}")),
                }
            }
            Ok(Box::new(ui::SysmonApp::new(state, start_tab.as_deref(), start_theme.as_deref())))
        }),
    )
}
