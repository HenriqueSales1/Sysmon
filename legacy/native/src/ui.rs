use std::collections::{HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use eframe::egui::{
    self, pos2, vec2, Align, Align2, Color32, CornerRadius, FontId, Layout, Margin, Rect,
    RichText, Sense, Shape, Stroke, StrokeKind, TextStyle, Theme, ThemePreference, Vec2,
};

use crate::cleaner::{self, Category, CleanerHandle, Status as CleanStatus};
use crate::collector::{ProcInfo, Snapshot};
use crate::cleaner::fmt_bytes;
use crate::gpu::AdapterId;
use crate::release_check::{ReleaseCheck, ResultKind, RELEASES_URL};
use crate::{icons, settings};
use crate::shared::{History, SharedState, HISTORY, WANT_PROCESSES};
use crate::sysutil;
use crate::ui_theme::{self as design, Palette};
use crate::winget::{self, Status, WingetHandle};

static LIGHT_MODE: AtomicBool = AtomicBool::new(false);

fn pal() -> &'static Palette {
    if LIGHT_MODE.load(Ordering::Relaxed) { &design::LIGHT } else { &design::DARK }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Performance,
    Processes,
    Updates,
    Cleanup,
}

impl Tab {
    const ALL: [Tab; 4] = [Tab::Performance, Tab::Processes, Tab::Updates, Tab::Cleanup];

    fn label(self) -> &'static str {
        match self {
            Tab::Performance => "Desempenho",
            Tab::Processes => "Processos",
            Tab::Updates => "Gerenciador de pacotes",
            Tab::Cleanup => "Limpeza",
        }
    }

         fn icon(self) -> icons::Icon {
        match self {
            Self::Performance => icons::ACTIVITY,
            Self::Processes => icons::LIST,
            Self::Updates => icons::PACKAGE_SEARCH,
            Self::Cleanup => icons::TRASH,
        }
    }

    fn key(self) -> &'static str {
        match self {
            Tab::Performance => "desempenho",
            Tab::Processes => "processos",
            Tab::Updates => "atualizacoes",
            Tab::Cleanup => "limpeza",
        }
    }

    fn from_key(s: &str) -> Option<Self> {
        Tab::ALL.into_iter().find(|t| t.key() == s.trim())
    }


}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ThemeChoice {
    System,
    Dark,
    Light,
}

impl ThemeChoice {
    fn from_str(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "sistema" | "system" | "auto" => Some(Self::System),
            "escuro" | "dark" => Some(Self::Dark),
            "claro" | "light" => Some(Self::Light),
            _ => None,
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::System => "sistema",
            Self::Dark => "escuro",
            Self::Light => "claro",
        }
    }

    fn preference(self) -> ThemePreference {
        match self {
            Self::System => ThemePreference::System,
            Self::Dark => ThemePreference::Dark,
            Self::Light => ThemePreference::Light,
        }
    }
}

pub fn panel_options(args: &[String]) -> usize {
    let tab = args.iter().find_map(|arg| arg.strip_prefix("--tab=")).and_then(Tab::from_key);
    let theme = args.iter().find_map(|arg| arg.strip_prefix("--theme=")).and_then(ThemeChoice::from_str);
    let tab = tab.and_then(|tab| Tab::ALL.iter().position(|item| *item == tab))
        .map_or(0, |index| index + 1);
    let theme = match theme {
        None => 0,
        Some(ThemeChoice::System) => 1,
        Some(ThemeChoice::Dark) => 2,
        Some(ThemeChoice::Light) => 3,
    };
    tab | (theme << 8)
}

pub fn panel_args(options: usize) -> impl Iterator<Item = String> {
    let tab = (options & 0xff).checked_sub(1).and_then(|index| Tab::ALL.get(index));
    let theme = match options >> 8 {
        1 => Some(ThemeChoice::System),
        2 => Some(ThemeChoice::Dark),
        3 => Some(ThemeChoice::Light),
        _ => None,
    };
    tab.map(|tab| format!("--tab={}", tab.key())).into_iter()
        .chain(theme.map(|theme| format!("--theme={}", theme.as_str())))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Confirm {
    None,
    Clean,
    CloseBrowsers,
    Orphans,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ProcCol {
    Name,
    Cpu,
    Mem,
}

pub struct SysmonApp {
    shared: SharedState,
    winget: WingetHandle,
    updates_only: bool,
    package_search: String,
    review_selection: bool,
    selected_packages: HashSet<(String, String)>,
    confirm_uninstall: bool,
    release_check: ReleaseCheck,
    tab: Tab,
    saved_tab: Tab,
    saved_cores: bool,
    last_size: Option<(f32, f32)>,
    size_dirty_at: Option<f64>,
    styled_for: Option<Theme>,
    sidebar_collapsed: bool,
    theme_choice: ThemeChoice,
    theme_applied: Option<ThemeChoice>,
    cpu_cores_view: bool,
    selected_gpu: Option<AdapterId>,
    selected_disk: Option<u32>,
    proc_col: ProcCol,
    proc_desc: bool,
    proc_filter: String,
    cleaner: CleanerHandle,
    cats: Vec<Category>,
    selected: Vec<bool>,
    orphan_sel: HashSet<PathBuf>,
    confirm: Confirm,
    elevated: bool,
    cleanmgr_drive: String,
}

impl SysmonApp {
    pub fn new(shared: SharedState, start_tab: Option<&str>, start_theme: Option<&str>) -> Self {
        let elevated = sysutil::is_elevated();
        let cats = cleaner::categories();
        let selected = cats.iter().map(|c| c.default_on && (!c.needs_admin || elevated)).collect();
        let theme_choice = start_theme
            .and_then(ThemeChoice::from_str)
            .or_else(|| settings::load_theme().as_deref().and_then(ThemeChoice::from_str))
            .unwrap_or(ThemeChoice::System);
        let tab = start_tab
            .and_then(Tab::from_key)
            .or_else(|| settings::load("tab").as_deref().and_then(Tab::from_key))
            .unwrap_or(Tab::Performance);
        let cores_view = settings::load("cores").as_deref() == Some("1");
        Self {
            shared,
            winget: Default::default(),
            updates_only: false,
            package_search: String::new(),
            review_selection: false,
            selected_packages: HashSet::new(),
            confirm_uninstall: false,
            release_check: ReleaseCheck::default(),
            tab,
            saved_tab: tab,
            saved_cores: cores_view,
            last_size: None,
            size_dirty_at: None,
            styled_for: None,
            sidebar_collapsed: settings::load("sidebar_collapsed").as_deref() == Some("1"),
            theme_choice,
            theme_applied: None,
            cpu_cores_view: cores_view,
            selected_gpu: None,
            selected_disk: None,
            proc_col: ProcCol::Cpu,
            proc_desc: true,
            proc_filter: String::new(),
            cleaner: Default::default(),
            cats,
            selected,
            orphan_sel: HashSet::new(),
            confirm: Confirm::None,
            elevated,
            cleanmgr_drive: std::env::var("SystemDrive")
                .ok()
                .and_then(|s| s.chars().next())
                .map(|c| c.to_ascii_uppercase().to_string())
                .unwrap_or_else(|| "C".into()),
        }
    }
}

impl eframe::App for SysmonApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let first_frame = self.styled_for.is_none();
        let ctx = ui.ctx().clone();

        if self.theme_applied != Some(self.theme_choice) {
            ctx.set_theme(self.theme_choice.preference());
            let window_theme = match self.theme_choice {
                ThemeChoice::System => egui::SystemTheme::SystemDefault,
                ThemeChoice::Dark => egui::SystemTheme::Dark,
                ThemeChoice::Light => egui::SystemTheme::Light,
            };
            ctx.send_viewport_cmd(egui::ViewportCommand::SetTheme(window_theme));
            if self.theme_applied.is_some() {
                settings::save_theme(self.theme_choice.as_str());
            }
            self.theme_applied = Some(self.theme_choice);
        }
        let theme = ctx.theme();
        LIGHT_MODE.store(theme == Theme::Light, Ordering::Relaxed);

        if self.styled_for != Some(theme) {
            apply_style(&ctx, theme);
            self.styled_for = Some(theme);
        }
        if matches!(&self.release_check, ReleaseCheck::Idle) {
            self.release_check.start(&ctx);
        }
        self.release_check.poll();
        sidebar(ui, &mut self.tab, &mut self.sidebar_collapsed, &mut self.release_check);
        topbar(ui, self.tab, &mut self.theme_choice);
        WANT_PROCESSES.store(self.tab == Tab::Processes, Ordering::Relaxed);

        let now = ctx.input(|i| i.time);
        if self.tab != self.saved_tab {
            self.saved_tab = self.tab;
            settings::save("tab", self.tab.key());
        }

        match self.tab {
            Tab::Performance => self.performance_tab(ui),
            Tab::Processes => self.processes_tab(ui),
            Tab::Updates => self.updates_tab(ui, &ctx),
            Tab::Cleanup => self.cleanup_tab(ui, &ctx),
        }

        self.persist_prefs(&ctx, now);
        if first_frame {
            crate::diagnostics::startup("painel", "primeiro quadro construído");
        }
    }
}

impl SysmonApp {
              fn persist_prefs(&mut self, ctx: &egui::Context, now: f64) {
        if self.cpu_cores_view != self.saved_cores {
            self.saved_cores = self.cpu_cores_view;
            settings::save("cores", if self.saved_cores { "1" } else { "0" });
        }

        let (inner, maximized, minimized) = ctx.input(|i| {
            let v = i.viewport();
            (v.inner_rect, v.maximized.unwrap_or(false), v.minimized.unwrap_or(false))
        });
        if !maximized && !minimized {
            if let Some(r) = inner {
                let size = (r.width().round(), r.height().round());
                if self.last_size != Some(size) {
                    if self.last_size.is_some() {
                        self.size_dirty_at = Some(now);
                    }
                    self.last_size = Some(size);
                }
            }
        }
        if let (Some(t), Some((w, h))) = (self.size_dirty_at, self.last_size) {
            if now - t >= 0.8 {
                settings::save_window_size(w, h);
                self.size_dirty_at = None;
            } else {
                ctx.request_repaint_after(Duration::from_millis(400));
            }
        }
    }
}


fn tint(base: Color32, accent: Color32, t: f32) -> Color32 {
    base.lerp_to_gamma(accent, t)
}

fn apply_style(ctx: &egui::Context, theme: Theme) {
    ctx.style_mut_of(theme, |style| {
        style.text_styles.insert(TextStyle::Small, FontId::proportional(13.5));
        style.text_styles.insert(TextStyle::Body, FontId::proportional(15.5));
        style.text_styles.insert(TextStyle::Button, FontId::proportional(16.0));
        style.text_styles.insert(TextStyle::Heading, FontId::proportional(24.0));
        style.text_styles.insert(TextStyle::Monospace, FontId::monospace(14.5));

        style.spacing.item_spacing = vec2(12.0, 9.0);
        style.spacing.button_padding = vec2(18.0, 10.0);
        style.spacing.interact_size = vec2(46.0, 34.0);
        style.spacing.icon_width = 24.0;
        style.spacing.icon_width_inner = 14.0;
        style.spacing.icon_spacing = 10.0;

        let v = &mut style.visuals;
        v.panel_fill = pal().bg;
        v.window_fill = pal().bg;
        v.extreme_bg_color = pal().track;
        v.selection.bg_fill = pal().control_bg;
        v.selection.stroke = Stroke::new(1.5, pal().text);
        v.hyperlink_color = pal().text;

        let r = CornerRadius::same(10);
        v.widgets.noninteractive.corner_radius = r;
        v.widgets.inactive.corner_radius = r;
        v.widgets.hovered.corner_radius = r;
        v.widgets.active.corner_radius = r;
        v.widgets.open.corner_radius = r;

        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, pal().grid);
        v.widgets.noninteractive.fg_stroke.color = pal().text;
        v.widgets.inactive.fg_stroke.color = pal().text;
        v.widgets.inactive.bg_fill = pal().control_bg;
        v.widgets.inactive.weak_bg_fill = pal().control_bg;
        v.widgets.inactive.bg_stroke = Stroke::new(1.0, pal().grid);
        let hover = tint(pal().control_bg, pal().text, 0.12);
        v.widgets.hovered.bg_fill = hover;
        v.widgets.hovered.weak_bg_fill = hover;
        v.widgets.hovered.bg_stroke = Stroke::new(1.0, pal().edge);
        let pressed = tint(pal().control_bg, pal().text, 0.20);
        v.widgets.active.bg_fill = pressed;
        v.widgets.active.weak_bg_fill = pressed;
        v.widgets.active.bg_stroke = Stroke::new(design::BORDER, pal().text);
    });
}

fn sidebar(ui: &mut egui::Ui, current: &mut Tab, collapsed: &mut bool, release: &mut ReleaseCheck) {
    let compact = *collapsed;
    let width = if compact { design::SIDEBAR_COMPACT } else { design::SIDEBAR_EXPANDED };
    egui::Panel::left("navigation")
        .resizable(false)
        .exact_size(width + 2.0 * f32::from(design::SIDEBAR_PAD))
        .frame(egui::Frame::new().fill(pal().card_bg).inner_margin(Margin::same(design::SIDEBAR_PAD)))
        .show(ui, |ui| {
            let width = width.min(ui.available_width());
            let row_h = design::SIDEBAR_ROW_HEIGHT;
            let icon_width = if compact { design::SIDEBAR_ICON_BUTTON } else { design::SIDEBAR_COMPACT };
            ui.spacing_mut().item_spacing.y = design::SIDEBAR_ROW_GAP;

            let (symbol, label) = if compact {
                (icons::PANEL_LEFT_OPEN, "Expandir navegação")
            } else {
                (icons::PANEL_LEFT_CLOSE, "Recolher navegação")
            };
            let toggle = ui.horizontal(|ui| {
                if compact {
                    ui.add_space((width - icon_width).max(0.0) * 0.5);
                }
                sidebar_button(ui, symbol, label, true, false, vec2(icon_width.min(width), row_h))
            }).inner;
            if toggle.clicked() {
                *collapsed = !compact;
                settings::save("sidebar_collapsed", if *collapsed { "1" } else { "0" });
                ui.ctx().request_repaint();
            }

            ui.add_space(design::HEADER_GAP);
            for tab in Tab::ALL {
                let label = if tab == Tab::Updates { "Aplicativos" } else { tab.label() };
                if sidebar_button(ui, tab.icon(), label, compact, *current == tab, vec2(width, row_h)).clicked() {
                    *current = tab;
                }
            }
            sidebar_release_footer(ui, compact, width, release);
        });
}

fn sidebar_release_footer(ui: &mut egui::Ui, compact: bool, width: f32, release: &mut ReleaseCheck) {
    const VERSION: &str = env!("CARGO_PKG_VERSION");
    let checking = matches!(release, ReleaseCheck::Checking(_));
    let available = match &*release {
        ReleaseCheck::Finished(ResultKind::Available(tag)) => Some(tag.as_str()),
        _ => None,
    };
    let status = match &*release {
        ReleaseCheck::Idle => "",
        ReleaseCheck::Checking(_) => "Consultando GitHub…",
        ReleaseCheck::Finished(ResultKind::Current) => "Versão em dia",
        ReleaseCheck::Finished(ResultKind::Unpublished) => "Sem versão publicada",
        ReleaseCheck::Finished(ResultKind::Error) => "Falha na consulta",
        ReleaseCheck::Finished(ResultKind::Available(_)) => "Baixar nova versão",
    };
    let layout = Layout::bottom_up(if compact { Align::Center } else { Align::Min });
    let should_check = ui.with_layout(layout, |ui| {
        ui.add_space(design::GAP);
        if !compact {
            sidebar_footer_line(ui, width, |ui| {
                if let Some(tag) = available {
                    release_link(ui, RichText::new(status).small(), format!("Baixar {tag} no GitHub"));
                } else {
                    if matches!(release, ReleaseCheck::Finished(ResultKind::Current)) {
                        let size = design::SIDEBAR_STATUS_ICON_SIZE;
                        let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
                        icons::paint(ui, icons::CHECK, rect.center(), size, pal().text_dim);
                    }
                    let response = ui.label(RichText::new(status).small().color(pal().text_dim));
                    if matches!(release, ReleaseCheck::Finished(ResultKind::Error)) {
                        response.on_hover_text("Use Verificar versão para tentar novamente.");
                    }
                }
            });
        }

        let icon = if checking { icons::LOADER_CIRCLE } else { icons::DOWNLOAD };
        let action_width = if compact { width.min(design::SIDEBAR_ICON_BUTTON) } else { width };
        let action = ui.add_enabled_ui(!checking, |ui| {
            sidebar_button(
                ui, icon, "Verificar versão", compact, false,
                vec2(action_width, design::SIDEBAR_ROW_HEIGHT),
            )
        }).inner;
        let action = if compact && checking {
            action.on_disabled_hover_text(status)
        } else {
            action
        };

        if compact {
            let version = RichText::new(VERSION).small();
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
            if let Some(tag) = available {
                release_link(ui, version.underline(), format!("Sysmon {VERSION} · baixar {tag} no GitHub"));
            } else {
                ui.label(version.color(pal().text_dim))
                    .on_hover_text(format!("Sysmon {VERSION}\n{status}"));
            }
        } else {
            sidebar_footer_line(ui, width, |ui| {
                ui.label(RichText::new("Sysmon").small());
                ui.label(RichText::new(VERSION).font(FontId::monospace(design::SIDEBAR_VERSION_FONT)));
            });
        }
        ui.add_space(design::GAP);
        ui.separator();
        action.clicked()
    }).inner;
    if should_check {
        release.start(ui.ctx());
    }
}

fn release_link(ui: &mut egui::Ui, label: RichText, hint: String) {
    let response = ui.link(label);
    let failure_id = response.id.with("open_failed");
    if response.clicked() || response.clicked_with_open_in_background() {
        let failed = !sysutil::open_url(RELEASES_URL);
        ui.data_mut(|data| data.insert_temp(failure_id, failed));
    }
    if ui.data(|data| data.get_temp::<bool>(failure_id)).unwrap_or(false) {
        response.on_hover_text(format!("Não foi possível abrir o navegador. Acesse {RELEASES_URL}"));
    } else {
        response.on_hover_text(hint);
    }
}

fn sidebar_footer_line(ui: &mut egui::Ui, width: f32, content: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.add_space(design::SIDEBAR_META_INSET);
        ui.allocate_ui_with_layout(
            vec2((width - design::SIDEBAR_META_INSET).max(0.0), design::SIDEBAR_META_HEIGHT),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.set_min_height(design::SIDEBAR_META_HEIGHT);
                ui.spacing_mut().item_spacing.x = design::SIDEBAR_META_GAP;
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                content(ui);
            },
        );
    });
}

fn sidebar_button(
    ui: &mut egui::Ui,
    icon: icons::Icon,
    label: &str,
    compact: bool,
    selected: bool,
    size: Vec2,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), selected, label));
    let radius = CornerRadius::same(7);
    let accent = if ui.is_enabled() { pal().text } else { pal().text_off };
    if selected || response.hovered() {
        let fill = if selected { tint(pal().control_bg, pal().text, 0.10) } else { pal().control_bg };
        ui.painter().rect_filled(rect, radius, fill);
    }
    if response.has_focus() {
        ui.painter().rect_stroke(rect, radius, Stroke::new(1.5, accent), StrokeKind::Inside);
    }
    let center = if compact { rect.center() } else { pos2(rect.left() + 20.0, rect.center().y) };
    icons::paint(ui, icon, center, design::ICON_SIZE, accent);
    if compact {
        response.on_hover_text(label)
    } else {
        ui.painter().text(
            pos2(rect.left() + 37.0, rect.center().y),
            Align2::LEFT_CENTER,
            label,
            FontId::proportional(design::SIDEBAR_LABEL_FONT),
            accent,
        );
        response
    }
}

fn topbar(ui: &mut egui::Ui, tab: Tab, theme: &mut ThemeChoice) {
    egui::Panel::top("page_title")
        .frame(egui::Frame::new().fill(pal().bg).inner_margin(Margin::symmetric(design::PAGE_PAD, 7)))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                icon_label(ui, tab.icon(), tab.label(), 24.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let (icon, label, next) = match ui.ctx().theme() {
                        Theme::Light => (icons::MOON, "Ativar tema escuro", ThemeChoice::Dark),
                        Theme::Dark => (icons::SUN, "Ativar tema claro", ThemeChoice::Light),
                    };
                    if sidebar_button(ui, icon, label, true, false, vec2(36.0, 34.0)).clicked() {
                        *theme = next;
                        ui.ctx().request_repaint();
                    }
                });
            });
        });
}

fn page(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    egui::CentralPanel::default()
        .frame(egui::Frame::new().fill(pal().bg).inner_margin(Margin::same(design::PAGE_PAD)))
        .show(ui, |ui| {
            design::paint_background(ui.painter(), ui.max_rect().expand(f32::from(design::PAGE_PAD)), pal());
            add(ui);
        });
}

fn show_icon(ui: &mut egui::Ui, icon: icons::Icon) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(design::ICON_SIZE), Sense::hover());
    icons::paint(ui, icon, rect.center(), design::ICON_SIZE, pal().text);
}

fn loading_icon(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(design::ICON_SIZE), Sense::hover());
    let time = ui.input(|input| input.time);
    icons::image(icons::LOADER_CIRCLE, pal().text)
        .rotate(time.rem_euclid(1.0) as f32 * std::f32::consts::TAU, vec2(0.5, 0.5))
        .paint_at(ui, rect);
    ui.ctx().request_repaint_after(Duration::from_millis(33));
}

fn icon_label(ui: &mut egui::Ui, icon: icons::Icon, title: &str, size: f32) {
    ui.horizontal(|ui| {
        show_icon(ui, icon);
        ui.label(RichText::new(title).strong().size(size));
    });
}

fn on_solid_color(fill: Color32) -> Color32 {
    let rgb = egui::Rgba::from(fill);
    let luminance = 0.2126 * rgb.r() + 0.7152 * rgb.g() + 0.0722 * rgb.b();
    if luminance > 0.179 { Color32::BLACK } else { Color32::WHITE }
}

fn primary_button(ui: &mut egui::Ui, text: &str, color: Color32, enabled: bool) -> egui::Response {
    ui.add_enabled(
        enabled,
        egui::Button::new(RichText::new(text).strong().size(16.0).color(on_solid_color(color)))
            .fill(color)
            .corner_radius(CornerRadius::same(design::CONTROL_RADIUS))
            .min_size(vec2(160.0, 42.0)),
    )
}

fn search_field(ui: &mut egui::Ui, query: &mut String, hint: &'static str) {
    let field = ui.add(egui::TextEdit::singleline(query)
        .hint_text(hint)
        .desired_width(design::SEARCH_WIDTH)
        .margin(design::SEARCH_INSET));
    ui.ctx().accesskit_node_builder(field.id, |node| node.set_label(hint));
    if !query.is_empty() && ui.button("Limpar busca").clicked() {
        query.clear();
        field.request_focus();
    }
}

fn secondary_button(ui: &mut egui::Ui, text: &str, enabled: bool) -> egui::Response {
    ui.add_enabled(
        enabled,
        egui::Button::new(RichText::new(text).size(16.0))
            .corner_radius(CornerRadius::same(design::CONTROL_RADIUS))
            .min_size(vec2(140.0, 42.0)),
    )
}

 fn checkbox(ui: &mut egui::Ui, checked: &mut bool, enabled: bool, label: &str) -> egui::Response {
    checkbox_with_text(ui, checked, enabled, label, label)
}

fn checkbox_with_text(ui: &mut egui::Ui, checked: &mut bool, enabled: bool, label: &str, text: &str) -> egui::Response {
    let color = if enabled { pal().text } else { pal().text_off };
    let galley = ui.painter().layout_no_wrap(text.to_string(), FontId::proportional(16.5), color);
    let box_sz = 24.0;
    let size = vec2(box_sz + 12.0 + galley.size().x, box_sz + 6.0);
    let (rect, mut resp) = ui.allocate_exact_size(size, if enabled { Sense::click() } else { Sense::hover() });
    if enabled && resp.clicked() {
        *checked = !*checked;
        resp.mark_changed();
    }
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, enabled, *checked, label));
    let hovered = enabled && resp.hovered();
    if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let bx = Rect::from_min_size(pos2(rect.left(), rect.center().y - box_sz / 2.0), vec2(box_sz, box_sz));
    let p = ui.painter();
    let r = CornerRadius::same(7);
    if *checked {
        let fill = if enabled { pal().text } else { pal().edge_off };
        p.rect_filled(bx, r, fill);
        icons::paint(ui, icons::CHECK, bx.center(), 18.0, on_solid_color(fill));
    } else {
        p.rect_filled(bx, r, pal().graph_bg);
        let edge = if hovered { pal().text } else if enabled { pal().edge } else { pal().edge_off };
        p.rect_stroke(bx, r, Stroke::new(1.6, edge), StrokeKind::Inside);
    }
    if resp.has_focus() {
        p.rect_stroke(rect.expand(2.0), r, Stroke::new(1.5, pal().text), StrokeKind::Inside);
    }
    p.galley(pos2(bx.right() + 12.0, rect.center().y - galley.size().y / 2.0), galley, color);
    resp
}

fn section(ui: &mut egui::Ui, icon: icons::Icon, title: &str, subtitle: &str, add: impl FnOnce(&mut egui::Ui)) {
    panel_frame().show(ui, |ui| {
        ui.set_width(ui.available_width());
        icon_label(ui, icon, title, 18.0);
        if !subtitle.is_empty() {
            ui.label(RichText::new(subtitle).color(pal().text_dim));
        }
        ui.add_space(design::GAP);
        add(ui);
    });
}

fn panel_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(pal().card_bg)
        .corner_radius(CornerRadius::same(design::CARD_RADIUS))
        .stroke(Stroke::new(design::BORDER, pal().edge_off))
        .inner_margin(design::CARD_PAD)
}

fn banner(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    panel_frame().show(ui, |ui| {
        ui.set_width(ui.available_width());
        add(ui);
    });
}


fn paint_graph(p: &egui::Painter, rect: Rect, series: &[(&VecDeque<f32>, Color32)], max: f32) {
    p.rect_filled(rect, CornerRadius::same(8), pal().graph_bg);

    let g = Stroke::new(1.0, pal().grid);
    for i in 1..4 {
        let y = rect.top() + rect.height() * i as f32 / 4.0;
        p.line_segment([pos2(rect.left(), y), pos2(rect.right(), y)], g);
    }
    for i in 1..6 {
        let x = rect.left() + rect.width() * i as f32 / 6.0;
        p.line_segment([pos2(x, rect.top()), pos2(x, rect.bottom())], g);
    }

    let dx = rect.width() / (HISTORY - 1) as f32;
    for (si, (data, color)) in series.iter().enumerate() {
        let len = data.len();
        if len < 2 {
            continue;
        }
        let pts: Vec<_> = data
            .iter()
            .enumerate()
            .map(|(j, v)| {
                let x = rect.left() + (HISTORY - len + j) as f32 * dx;
                let y = rect.bottom() - (v / max).clamp(0.0, 1.0) * rect.height();
                pos2(x, y)
            })
            .collect();
        if si == 0 {
            let fill = Stroke::new(dx + 1.0, color.gamma_multiply(0.24));
            for pt in &pts {
                p.line_segment([*pt, pos2(pt.x, rect.bottom())], fill);
            }
        }
        draw_series(p, pts, *color, si != 0);
    }
    p.rect_stroke(rect, CornerRadius::same(8), Stroke::new(1.0, pal().grid), StrokeKind::Inside);
}

fn draw_series(painter: &egui::Painter, points: Vec<egui::Pos2>, color: Color32, dashed: bool) {
    let stroke = Stroke::new(2.0, color);
    if dashed {
        painter.extend(Shape::dashed_line(&points, stroke, 6.0, 4.0));
    } else {
        painter.add(Shape::line(points, stroke));
    }
}

fn graph(
    ui: &mut egui::Ui,
    height: f32,
    series: &[(&VecDeque<f32>, Color32)],
    max: f32,
    unit: &str,
    labels: &[&str],
) {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let axis = ui.text_style_height(&TextStyle::Small) + 2.0;
    let plot = Rect::from_min_max(rect.min, pos2(rect.right(), rect.bottom() - axis));
    let painter = ui.painter_at(rect);
    let font = TextStyle::Small.resolve(ui.style());
    let period = format!("≈ {} s atrás", HISTORY - 1);
    painter.text(rect.left_bottom(), Align2::LEFT_BOTTOM, &period, font.clone(), pal().text_dim);
    painter.text(rect.right_bottom(), Align2::RIGHT_BOTTOM, "Agora", font, pal().text_dim);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true,
        format!("Histórico de {}. De {period} até agora.", labels.join(" e "))));
    let rect = plot;
    paint_graph(&painter, rect, series, max);
    painter.text(
        pos2(rect.right() - 6.0, rect.top() + 4.0),
        Align2::RIGHT_TOP,
        format!("{max:.0}{unit}"),
        FontId::proportional(12.0),
        pal().text_off,
    );
    if let Some(pos) = resp.hover_pos().filter(|pos| rect.contains(*pos)) {
        paint_hover(ui, &painter, rect, pos, series, max, unit, labels);
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_hover(
    ui: &egui::Ui,
    p: &egui::Painter,
    rect: Rect,
    pos: egui::Pos2,
    series: &[(&VecDeque<f32>, Color32)],
    max: f32,
    unit: &str,
    labels: &[&str],
) {
    let Some((first, _)) = series.first() else { return };
    let len = first.len();
    if len < 2 {
        return;
    }
    let dx = rect.width() / (HISTORY - 1) as f32;
    let offset = HISTORY - len;
    let idx = (pos.x - rect.left()) / dx - offset as f32;
    if idx < -0.5 {
        return;
    }
    let j = (idx.round().max(0.0) as usize).min(len - 1);
    let x = rect.left() + (offset + j) as f32 * dx;

    p.line_segment(
        [pos2(x, rect.top()), pos2(x, rect.bottom())],
        Stroke::new(1.0, pal().text_dim.gamma_multiply(0.7)),
    );

    let ago = len - 1 - j;
    let when = if ago == 0 { "agora".to_string() } else { format!("há {ago} s") };
    let decimals = if unit == "%" { 0 } else { 1 };
    let mut lines: Vec<(String, Color32)> = vec![(when, pal().text_dim)];
    for (si, (data, color)) in series.iter().enumerate() {
        let Some(&v) = data.get(j) else { continue };
        let y = rect.bottom() - (v / max).clamp(0.0, 1.0) * rect.height();
        p.circle_filled(pos2(x, y), 4.5, *color);
        p.circle_stroke(pos2(x, y), 4.5, Stroke::new(1.5, pal().card_bg));
        let value = format!("{v:.decimals$}{unit}");
        lines.push(match labels.get(si) {
            Some(name) if !name.is_empty() => (format!("{name}: {value}"), pal().text),
            _ => (value, pal().text),
        });
    }

    let tip = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("graph_tip")));
    let galleys: Vec<_> = lines
        .iter()
        .map(|(t, c)| (tip.layout_no_wrap(t.clone(), FontId::proportional(14.0), *c), *c))
        .collect();
    let pad = vec2(10.0, 7.0);
    let gap = 2.0;
    let w = galleys.iter().map(|(g, _)| g.size().x).fold(0.0, f32::max) + pad.x * 2.0;
    let h = galleys.iter().map(|(g, _)| g.size().y).sum::<f32>()
        + gap * (galleys.len() as f32 - 1.0)
        + pad.y * 2.0;
    let mut x0 = x + 14.0;
    if x0 + w > rect.right() {
        x0 = x - 14.0 - w;
    }
    let bx = Rect::from_min_size(pos2(x0, rect.top() + 6.0), vec2(w, h));
    tip.rect_filled(bx, CornerRadius::same(8), pal().card_bg);
    tip.rect_stroke(bx, CornerRadius::same(8), Stroke::new(1.0, pal().edge_off), StrokeKind::Inside);
    let mut y = bx.top() + pad.y;
    for (g, c) in galleys {
        let hh = g.size().y;
        tip.galley(pos2(bx.left() + pad.x, y), g, c);
        y += hh + gap;
    }
}

fn card(
    ui: &mut egui::Ui,
    rect: Rect,
    icon: icons::Icon,
    title: &str,
    subtitle: &str,
    add: impl FnOnce(&mut egui::Ui, bool),
) {
    let details = rect.width() >= design::CARD_DETAIL_WIDTH && rect.height() >= design::CARD_DETAIL_HEIGHT;
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .id_salt(title)
            .max_rect(rect.shrink(design::CARD_PAD))
            .layout(Layout::top_down(Align::Min)),
    );
    child.set_clip_rect(child.clip_rect().intersect(rect.shrink(design::BORDER)));
    child.horizontal(|ui| {
        show_icon(ui, icon);
        ui.label(RichText::new(title).strong().size(16.0));
        if details && !subtitle.is_empty() {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add(egui::Label::new(RichText::new(subtitle).color(pal().text_dim)).truncate());
            });
        }
    });
    child.add_space(design::GAP * 0.5);
    add(&mut child, details);
}

fn big_value(ui: &mut egui::Ui, text: String) {
    ui.label(RichText::new(text).font(FontId::monospace(24.0)).color(pal().text));
}

fn stats_row(ui: &mut egui::Ui, items: &[(&str, String)]) {
    ui.horizontal(|ui| {
        for (label, value) in items {
            ui.vertical(|ui| {
                ui.label(RichText::new(*label).small().color(pal().text_dim));
                ui.label(RichText::new(value).font(FontId::monospace(13.0)));
            });
        }
    });
}

fn graph_height(ui: &egui::Ui, reserve: f32) -> f32 {
    (ui.available_height() - reserve).max(design::MIN_GRAPH)
}

fn fmt_uptime(s: u64) -> String {
    let (d, h, m) = (s / 86_400, (s / 3_600) % 24, (s / 60) % 60);
    if d > 0 {
        format!("{d}d {h:02}h {m:02}min")
    } else {
        format!("{h}h {m:02}min")
    }
}

fn disk_scale(read: &VecDeque<f32>, write: &VecDeque<f32>) -> f32 {
    let m = read.iter().chain(write).fold(0.0f32, |a, b| a.max(*b));
    (m * 1.2).max(10.0)
}

impl SysmonApp {
    fn performance_tab(&mut self, ui: &mut egui::Ui) {
        let (snap, hist) = {
            let g = self.shared.lock().unwrap_or_else(|e| e.into_inner());
            (g.latest.clone(), g.hist.clone())
        };

        let mut drilldown = None;
        page(ui, |ui| {
            let rect = ui.available_rect_before_wrap();
            let center = rect.center();
            let cpu = Rect::from_min_max(rect.min, center);
            let gpu = Rect::from_min_max(pos2(center.x, rect.top()), pos2(rect.right(), center.y));
            let ram = Rect::from_min_max(pos2(rect.left(), center.y), pos2(center.x, rect.bottom()));
            let disks = Rect::from_min_max(center, rect.max);

            ui.painter().rect_filled(rect, CornerRadius::ZERO, pal().card_bg);
            if self.cpu_card(ui, cpu, &snap, &hist) {
                drilldown = Some(ProcCol::Cpu);
            }
            gpu_card(ui, gpu, &snap, &hist, &mut self.selected_gpu);
            if ram_card(ui, ram, &snap, &hist) {
                drilldown = Some(ProcCol::Mem);
            }
            disk_card(ui, disks, &snap, &hist, &mut self.selected_disk);

            let border = Stroke::new(design::BORDER, pal().chart_edge);
            let painter = ui.painter();
            painter.rect_stroke(rect, CornerRadius::ZERO, border, StrokeKind::Inside);
            painter.hline(rect.x_range(), center.y, border);
            painter.vline(center.x, rect.y_range(), border);
        });
        if let Some(column) = drilldown {
            self.proc_col = column;
            self.proc_desc = true;
            self.proc_filter.clear();
            self.tab = Tab::Processes;
            ui.ctx().request_repaint();
        }
    }

    fn cpu_card(&mut self, ui: &mut egui::Ui, rect: Rect, s: &Snapshot, h: &History) -> bool {
        let mut open_processes = false;
        let cores_view = &mut self.cpu_cores_view;
        card(ui, rect, icons::CPU, "CPU", &s.cpu_name, |ui, details| {
            ui.horizontal(|ui| {
                big_value(ui, format!("{:.0}%", s.cpu));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.selectable_value(cores_view, true, "Núcleos");
                    ui.selectable_value(cores_view, false, "Gráfico");
                });
            });
            open_processes = ui.button("Ver processos por CPU").clicked();
            let reserve = if details { design::STATS_HEIGHT } else { 0.0 };
            let height = graph_height(ui, reserve);
            if *cores_view && !s.cores.is_empty() {
                cpu_cores(ui, &s.cores, height);
            } else {
                graph(ui, height, &[(&h.cpu, pal().blue)], 100.0, "%", &["CPU"]);
            }
            if details {
                stats_row(ui, &[
                    ("Velocidade", format!("{:.2} GHz", s.cpu_freq_mhz as f32 / 1000.0)),
                    ("Físicos / lógicos", format!("{} / {}", s.cpu_physical, s.cpu_logical)),
                    ("Tempo ativo", fmt_uptime(s.uptime_s)),
                ]);
            }
        });
        open_processes
    }
}

fn cpu_cores(ui: &mut egui::Ui, cores: &[f32], height: f32) {
    let width = ui.available_width();
    let columns = ((width / 78.0).floor() as usize).clamp(1, cores.len());
    let rows = (height / design::CORE_ROW).floor().max(1.0) as usize;
    let capacity = rows * columns;
    let visible = if cores.len() > capacity { capacity.saturating_sub(1) } else { cores.len() };
    let column_gap = f32::from(design::SIDEBAR_PAD);
    let bar_width = (width - column_gap * (columns - 1) as f32) / columns as f32;

    egui::Grid::new("cores").num_columns(columns).spacing(vec2(column_gap, 4.0)).show(ui, |ui| {
        for (index, core) in cores.iter().take(visible).enumerate() {
            ui.add(egui::ProgressBar::new((*core / 100.0).clamp(0.0, 1.0))
                .desired_width(bar_width)
                .desired_height(design::CORE_ROW - 4.0)
                .fill(pal().blue)
                .text(format!("{}: {core:.0}%", index + 1)));
            if (index + 1) % columns == 0 {
                ui.end_row();
            }
        }
        if visible < cores.len() {
            ui.label(format!("+{} núcleos", cores.len() - visible));
        }
    });
}

fn gpu_card(ui: &mut egui::Ui, rect: Rect, s: &Snapshot, h: &History, selection: &mut Option<AdapterId>) {
    card(ui, rect, icons::GPU, "GPU", "", |ui, details| {
        let Some(first) = s.gpus.first() else {
            ui.horizontal_wrapped(|ui| {
                show_icon(ui, icons::INFO);
                ui.label("Nenhuma GPU detectada pelo Windows.");
            });
            return;
        };
        let current = s.gpus.iter().position(|gpu| Some(gpu.id) == *selection);
        let active = current.map_or(first, |index| &s.gpus[index]);
        if s.gpus.len() > 1 {
            egui::ComboBox::from_id_salt("gpu_adapter")
                .width((ui.available_width() - design::GAP).min(280.0))
                .selected_text(format!("{} · {}", current.unwrap_or_default() + 1, active.name))
                .icon(|ui, rect, visuals, open| {
                    let icon = if open { icons::CHEVRON_UP } else { icons::CHEVRON_DOWN };
                    icons::paint(ui, icon, rect.center(), design::ICON_SIZE, visuals.fg_stroke.color);
                })
                .show_ui(ui, |ui| {
                    for (index, gpu) in s.gpus.iter().enumerate() {
                        let label = format!("{} · {}", index + 1, gpu.name);
                        if ui.selectable_label(active.id == gpu.id, label).clicked() {
                            *selection = Some(gpu.id);
                        }
                    }
                });
        } else {
            ui.add(egui::Label::new(RichText::new(&active.name).color(pal().text_dim)).truncate())
                .on_hover_text(&active.name);
        }

        if let Some(usage) = active.usage {
            big_value(ui, format!("{usage:.0}%"));
            let reserve = if details { design::STATS_HEIGHT } else { 0.0 };
            let empty = VecDeque::new();
            let series = h.gpu.get(&active.id).unwrap_or(&empty);
            graph(ui, graph_height(ui, reserve), &[(series, pal().amber)], 100.0, "%", &["GPU"]);
        } else {
            ui.label(RichText::new("Uso indisponível para este driver.").color(pal().text_dim));
        }

        if details {
            let memory = |used: Option<f64>, total: f64| {
                used.map_or_else(|| format!("{total:.1} GB"), |used| format!("{used:.1}/{total:.1} GB"))
            };
            let mut stats = Vec::new();
            if active.dedicated_total > 0.0 {
                stats.push(("Dedicada", memory(active.dedicated_used, active.dedicated_total)));
            }
            if active.shared_total > 0.0 {
                stats.push(("Compartilhada", memory(active.shared_used, active.shared_total)));
            }
            if let Some(temperature) = active.temperature {
                stats.push(("Temperatura", format!("{temperature} °C")));
            }
            stats_row(ui, &stats);
        }
    });
}

fn ram_card(ui: &mut egui::Ui, rect: Rect, s: &Snapshot, h: &History) -> bool {
    let mut open_processes = false;
    card(ui, rect, icons::MEMORY_STICK, "Memória", &format!("{:.0} GB", s.ram_total_gb), |ui, details| {
        big_value(ui, format!("{:.0}%", s.ram_pct));
        open_processes = ui.button("Ver processos por memória").clicked();
        let reserve = if details { design::STATS_HEIGHT } else { 0.0 };
        graph(ui, graph_height(ui, reserve), &[(&h.ram, pal().purple)], 100.0, "%", &["Memória"]);
        if details {
            stats_row(ui, &[
                ("Em uso", format!("{:.1} GB", s.ram_used_gb)),
                ("Disponível", format!("{:.1} GB", (s.ram_total_gb - s.ram_used_gb).max(0.0))),
                ("Total", format!("{:.1} GB", s.ram_total_gb)),
            ]);
        }
    });
    open_processes
}

fn disk_card(ui: &mut egui::Ui, rect: Rect, s: &Snapshot, h: &History, selection: &mut Option<u32>) {
    card(ui, rect, icons::HARD_DRIVE, "Discos", "", |ui, details| {
        if selection.is_some_and(|number| !s.physical_disks.iter().any(|disk| disk.number == number)) {
            *selection = None;
        }
        let active = |selection: Option<u32>| s.physical_disks.iter().find(|disk| Some(disk.number) == selection);
        if s.physical_disks.len() > 1 || selection.is_some() {
            egui::ComboBox::from_id_salt("physical_disk")
                .width((ui.available_width() - design::GAP).min(280.0))
                .selected_text(active(*selection).map_or("Todos os discos", |disk| disk.label.as_str()))
                .icon(|ui, rect, visuals, open| {
                    let icon = if open { icons::CHEVRON_UP } else { icons::CHEVRON_DOWN };
                    icons::paint(ui, icon, rect.center(), design::ICON_SIZE, visuals.fg_stroke.color);
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(selection, None, "Todos os discos");
                    for disk in &s.physical_disks {
                        ui.selectable_value(selection, Some(disk.number), &disk.label);
                    }
                });
        } else if let [disk] = s.physical_disks.as_slice() {
            ui.label(RichText::new(&disk.label).color(pal().text_dim));
        }

        let ((read_rate, write_rate), read, write) = if let Some(disk) = active(*selection) {
            let Some((rates, history)) = disk.rates.zip(h.physical_disks.get(&disk.number)) else {
                ui.label(RichText::new("Medição indisponível para este disco.").color(pal().text_dim));
                return;
            };
            (rates, &history.read, &history.write)
        } else {
            ((s.disk_read_mbs, s.disk_write_mbs), &h.disk_read, &h.disk_write)
        };
        ui.horizontal_wrapped(|ui| {
            for (label, rate, color, dashed) in [
                ("Leitura", read_rate, pal().green, false),
                ("Gravação", write_rate, pal().disk_write, true),
            ] {
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = design::GAP * 0.5;
                        let (sample, _) = ui.allocate_exact_size(vec2(design::ICON_SIZE, design::ICON_SIZE), Sense::hover());
                        draw_series(ui.painter(), vec![sample.left_center(), sample.right_center()], color, dashed);
                        ui.label(RichText::new(label).small().color(pal().text_dim));
                    });
                    ui.label(RichText::new(format!("{rate:.1} MB/s")).monospace());
                });
            }
        });
        let row_height = ui.spacing().interact_size.y + ui.spacing().item_spacing.y;
        let available_rows = ((ui.available_height() - design::MIN_GRAPH) / row_height).max(0.0) as usize;
        let drives = if details { s.disks.len().min(4).min(available_rows) } else { 0 };
        graph(
            ui,
            graph_height(ui, row_height * drives as f32),
            &[(read, pal().green), (write, pal().disk_write)],
            disk_scale(read, write),
            " MB/s",
            &["Leitura", "Gravação"],
        );
        for disk in s.disks.iter().take(drives) {
            ui.horizontal(|ui| {
                ui.add_sized([26.0, 16.0], egui::Label::new(format!("{}:", disk.name)));
                ui.add(egui::ProgressBar::new((disk.used_pct / 100.0).clamp(0.0, 1.0))
                    .desired_width(ui.available_width() * 0.45)
                    .desired_height(16.0)
                    .fill(pal().edge)
                    .text(format!("{:.0}%", disk.used_pct)));
                ui.label(RichText::new(format!("{:.0} de {:.0} GB", disk.used_gb, disk.total_gb)).small().color(pal().text_dim));
            });
        }
    });
}



fn cmp_f<T: PartialOrd>(a: T, b: T) -> std::cmp::Ordering {
    a.partial_cmp(&b).unwrap_or(std::cmp::Ordering::Equal)
}

 fn bar_cell(p: &egui::Painter, cell: Rect, frac: f32, color: Color32, text: &str, text_color: Color32) {
    let bar = Rect::from_min_size(cell.min, vec2(cell.width() * frac.clamp(0.0, 1.0), cell.height()));
    p.rect_filled(bar, CornerRadius::same(4), color.gamma_multiply(0.5));
    p.text(
        pos2(cell.right() - 8.0, cell.center().y),
        Align2::RIGHT_CENTER,
        text,
        FontId::monospace(13.0),
        text_color,
    );
}

  fn top_card(ui: &mut egui::Ui, title: &str, icon: icons::Icon, rows: &[(String, f32, String)]) {
    panel_frame().show(ui, |ui| {
            let inner_w = ui.available_width();
            ui.set_width(inner_w);
            icon_label(ui, icon, title, 18.0);
            ui.add_space(8.0);
            for (name, frac, value) in rows {
                let (rect, _) = ui.allocate_exact_size(vec2(inner_w, 28.0), Sense::hover());
                let p = ui.painter_at(rect);
                let name_w = rect.width() * 0.38;
                p.with_clip_rect(Rect::from_min_size(rect.min, vec2(name_w - 8.0, rect.height()))).text(
                    pos2(rect.left(), rect.center().y),
                    Align2::LEFT_CENTER,
                    name,
                    FontId::proportional(design::ROW_FONT),
                    pal().text,
                );
                let track = Rect::from_min_max(
                    pos2(rect.left() + name_w, rect.top() + 2.0),
                    pos2(rect.right(), rect.bottom() - 2.0),
                );
                p.rect_filled(track, CornerRadius::same(5), pal().track);
                bar_cell(&p, track, *frac, pal().edge, value, pal().text);
            }
        });
}

impl SysmonApp {
    fn processes_tab(&mut self, ui: &mut egui::Ui) {
        let all: Vec<ProcInfo> = {
            let g = self.shared.lock().unwrap_or_else(|e| e.into_inner());
            g.processes.clone()
        };

        page(ui, |ui| {
            if all.is_empty() {
                ui.horizontal(|ui| {
                    loading_icon(ui);
                    ui.label(RichText::new("Carregando processos...").size(17.0).color(pal().text_dim));
                });
                return;
            }
            let total_procs: usize = all.iter().map(|p| p.count).sum();

            ui.horizontal_wrapped(|ui| {
                search_field(ui, &mut self.proc_filter, "Buscar processos");
                ui.label(RichText::new(format!("{total_procs} processos em execução")).color(pal().text_dim));
            });
            ui.add_space(6.0);

            egui::CollapsingHeader::new("Maiores consumidores de CPU e memória")
                .icon(disclosure_icon)
                .show(ui, |ui| {
                    let mut by_cpu = all.clone();
                    by_cpu.sort_by(|a, b| cmp_f(b.cpu, a.cpu));
                    let mut by_mem = all.clone();
                    by_mem.sort_by(|a, b| cmp_f(b.mem_mb, a.mem_mb));
                    let max_cpu = by_cpu.first().map(|p| p.cpu).unwrap_or(1.0).max(5.0);
                    let max_mem = by_mem.first().map(|p| p.mem_mb).unwrap_or(1.0).max(1.0);

                    ui.columns(2, |cols| {
                        let rows: Vec<_> = by_cpu
                            .iter()
                            .take(5)
                            .map(|p| (p.name.clone(), p.cpu / max_cpu, format!("{:.1}%", p.cpu)))
                            .collect();
                        top_card(&mut cols[0], "Maiores em CPU", icons::CPU, &rows);
                        let rows: Vec<_> = by_mem
                            .iter()
                            .take(5)
                            .map(|p| (p.name.clone(), (p.mem_mb / max_mem) as f32, format!("{:.0} MB", p.mem_mb)))
                            .collect();
                        top_card(&mut cols[1], "Maiores em memória", icons::MEMORY_STICK, &rows);
                    });
                });

            let mut list = all;
            let f = self.proc_filter.trim().to_lowercase();
            if !f.is_empty() {
                list.retain(|p| p.name.to_lowercase().contains(&f));
            }
            if list.is_empty() {
                ui.label("Nenhum processo corresponde à busca.");
                return;
            }
            let desc = self.proc_desc;
            list.sort_by(|a, b| {
                let o = match self.proc_col {
                    ProcCol::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
                    ProcCol::Cpu => cmp_f(a.cpu, b.cpu),
                    ProcCol::Mem => cmp_f(a.mem_mb, b.mem_mb),
                };
                if desc { o.reverse() } else { o }
            });

            let table_w = (ui.available_width() - 18.0).max(320.0);
            self.table_header(ui, table_w);
            let list_max_cpu = list.iter().map(|p| p.cpu).fold(5.0f32, f32::max);
            let list_max_mem = list.iter().map(|p| p.mem_mb).fold(1.0f64, f64::max);

            ui.spacing_mut().item_spacing.y = 0.0;
            egui::ScrollArea::vertical().auto_shrink([false, false]).show_rows(ui, design::ROW_H, list.len(), |ui, range| {
                for i in range {
                    let p = &list[i];
                    let (rect, row) = ui.allocate_exact_size(vec2(table_w, design::ROW_H), Sense::hover());
                    let painter = ui.painter_at(rect);
                    if i % 2 == 1 {
                        painter.rect_filled(rect, CornerRadius::same(6), tint(pal().card_bg, pal().edge, 0.05));
                    }
                    let name_w = rect.width() - design::COL_CPU - design::COL_MEM - design::COL_INST;
                    row.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, format!(
                        "{}. CPU {:.1}%, memória {:.1} MB, instâncias: {}.", p.name, p.cpu, p.mem_mb, p.count
                    )));
                    let mut job = egui::text::LayoutJob::simple_singleline(
                        p.name.clone(), FontId::proportional(design::ROW_FONT), pal().text,
                    );
                    job.wrap.max_width = (name_w - 2.0 * design::CELL_INSET).max(1.0);
                    job.wrap.max_rows = 1;
                    job.wrap.break_anywhere = true;
                    let name = painter.layout_job(job);
                    if name.elided {
                        row.on_hover_text(&p.name);
                    }
                    painter.galley(pos2(rect.left() + design::CELL_INSET, rect.center().y - name.size().y / 2.0),
                        name, pal().text);
                    let cpu_cell = Rect::from_min_size(
                        pos2(rect.left() + name_w, rect.top() + 4.0),
                        vec2(design::COL_CPU - 12.0, design::ROW_H - 8.0),
                    );
                    bar_cell(&painter, cpu_cell, p.cpu / list_max_cpu, pal().edge, &format!("{:.1}%", p.cpu), pal().text);
                    let mem_cell = Rect::from_min_size(
                        pos2(rect.left() + name_w + design::COL_CPU, rect.top() + 4.0),
                        vec2(design::COL_MEM - 12.0, design::ROW_H - 8.0),
                    );
                    bar_cell(
                        &painter,
                        mem_cell,
                        (p.mem_mb / list_max_mem) as f32,
                        pal().edge,
                        &format!("{:.1} MB", p.mem_mb),
                        pal().text,
                    );
                    painter.text(
                        pos2(rect.right() - 14.0, rect.center().y),
                        Align2::RIGHT_CENTER,
                        p.count.to_string(),
                        FontId::proportional(design::ROW_FONT),
                        pal().text_dim,
                    );
                }
            });
        });
    }

    fn table_header(&mut self, ui: &mut egui::Ui, table_w: f32) {
        let (rect, _) = ui.allocate_exact_size(vec2(table_w, 36.0), Sense::hover());
        ui.painter().rect_filled(rect, CornerRadius::same(8), tint(pal().card_bg, pal().edge, 0.14));
        let name_w = rect.width() - design::COL_CPU - design::COL_MEM - design::COL_INST;
        let cols = [
            ("Nome", Some(ProcCol::Name), rect.left(), name_w),
            ("CPU", Some(ProcCol::Cpu), rect.left() + name_w, design::COL_CPU),
            ("Memória", Some(ProcCol::Mem), rect.left() + name_w + design::COL_CPU, design::COL_MEM),
            ("Instâncias", None, rect.right() - design::COL_INST, design::COL_INST),
        ];
        for (i, (label, col, x, w)) in cols.iter().enumerate() {
            let cell = Rect::from_min_size(pos2(*x, rect.top()), vec2(*w, rect.height()));
            let sense = if col.is_some() { Sense::click() } else { Sense::hover() };
            let resp = ui.interact(cell, ui.make_persistent_id(("proc_hdr", i)), sense);
            let active = *col == Some(self.proc_col);
            let color = if active { pal().text } else { pal().text_dim };
            let galley = ui.painter().layout_no_wrap(label.to_string(), FontId::proportional(15.5), color);
            let gw = galley.size().x;
            let gh = galley.size().y;
            let (tx, arrow_x) = if i == 0 {
                (cell.left() + 12.0, cell.left() + 12.0 + gw + 14.0)
            } else if col.is_some() {
                (cell.right() - 34.0 - gw, cell.right() - 20.0)
            } else {
                (cell.right() - 14.0 - gw, 0.0)
            };
            ui.painter().galley(pos2(tx, cell.center().y - gh / 2.0), galley, color);
            if active {
                let icon = if self.proc_desc { icons::CHEVRON_DOWN } else { icons::CHEVRON_UP };
                icons::paint(ui, icon, pos2(arrow_x, cell.center().y), 16.0, pal().text);
            }
            if col.is_some() {
                resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, active, format!("Ordenar por {label}")));
                if resp.has_focus() {
                    ui.painter().rect_stroke(cell, CornerRadius::same(6), Stroke::new(1.5, pal().text), StrokeKind::Inside);
                }
            }
            if resp.hovered() && col.is_some() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if resp.clicked() {
                if let Some(c) = col {
                    if self.proc_col == *c {
                        self.proc_desc = !self.proc_desc;
                    } else {
                        self.proc_col = *c;
                        self.proc_desc = *c != ProcCol::Name;
                    }
                }
            }
        }
        ui.add_space(4.0);
    }
}


impl SysmonApp {
    fn updates_tab(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        use egui_extras::{Column, TableBuilder};

        let (mut status, packages, error, inventory, current, report) = {
            let state = self.winget.lock().unwrap_or_else(|e| e.into_inner());
            (state.status, state.packages.clone(), state.error.clone(), state.inventory,
             state.current.clone(), state.report.clone())
        };
        if inventory == winget::InventoryStatus::NotRequested && status == Status::Idle {
            winget::check(&self.winget, ctx);
            status = Status::Checking;
        }
        let busy = status != Status::Idle;
        let available = packages.iter().filter(|package| package.updatable()).count();
        let allowed = winget::uninstallable(&packages);
        let can_reload = !busy && !self.confirm_uninstall;
        let known = inventory == winget::InventoryStatus::Available;
        let enabled = can_reload && known;

        page(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                search_field(ui, &mut self.package_search, "Buscar aplicativos");
            });
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(&mut self.updates_only, false, "Todos os instalados");
                let filter = if known && !busy { format!("Com atualização ({available})") } else { "Com atualização".into() };
                ui.selectable_value(&mut self.updates_only, true, filter);
            });
            let query = self.package_search.trim().to_lowercase();
            let visible: Vec<_> = packages.iter().filter(|package| {
                (!self.updates_only || package.updatable())
                    && (query.is_empty() || package.name.to_lowercase().contains(&query)
                        || package.id.to_lowercase().contains(&query))
            }).collect();

            ui.horizontal_wrapped(|ui| {
                if secondary_button(ui, "Recarregar lista", can_reload).clicked() {
                    self.selected_packages.clear();
                    winget::check(&self.winget, ctx);
                }
                if secondary_button(ui, "Atualizar tudo", enabled && available > 0).clicked() {
                    self.selected_packages.clear();
                    winget::upgrade_all(&self.winget, ctx);
                }
            });
            let selected = self.selected_packages.len();
            if selected > 0 {
                let shown = visible.iter().filter(|p| self.selected_packages.contains(&p.selection_key())).count();
                let hidden = selected.saturating_sub(shown);
                ui.horizontal_wrapped(|ui| {
                    ui.strong(if hidden > 0 {
                        format!("Selecionados: {selected} · Fora do filtro: {hidden}")
                    } else {
                        format!("Selecionados: {selected}")
                    });
                    if ui.button("Ver selecionados").clicked() { self.review_selection = true; }
                    if ui.button("Limpar seleção").clicked() { self.selected_packages.clear(); }
                    if ui.add_enabled(enabled && !self.selected_packages.is_empty(),
                        egui::Button::new("Desinstalar selecionados")).clicked() {
                        self.confirm_uninstall = true;
                    }
                });
            }
            let progress = match status {
                Status::Idle => None,
                Status::Checking => Some("Consultando os aplicativos instalados…".into()),
                Status::Upgrading => Some(format!("Atualizando no terminal. Acompanhe o progresso lá. {current}")),
                Status::Uninstalling => Some(format!("Desinstalando {current}…")),
                Status::Verifying => Some("Conferindo o resultado no WinGet…".into()),
            };
            if let Some(progress) = progress {
                ui.horizontal_wrapped(|ui| {
                    loading_icon(ui);
                    ui.label(progress);
                });
            }
            ui.add_space(8.0);

            if let Some(error) = &error {
                banner(ui, |ui| {
                    if inventory == winget::InventoryStatus::Unavailable {
                        ui.strong("Inventário indisponível");
                    }
                    ui.label(error);
                });
                ui.add_space(8.0);
            }
            if let Some(report) = &report {
                if show_upgrade_report(ui, &current, report, can_reload) {
                    self.selected_packages.clear();
                    winget::check(&self.winget, ctx);
                }
            }

            if visible.is_empty() {
                if !busy && error.is_none() {
                    ui.label(if !query.is_empty() {
                        "Nenhum aplicativo corresponde à busca neste filtro."
                    } else if self.updates_only {
                        "Nenhuma atualização disponível."
                    } else {
                        "O WinGet não encontrou aplicativos instalados."
                    });
                }
                return;
            }

            let action_width = ui.painter().layout_no_wrap("Atualizar".into(),
                TextStyle::Button.resolve(ui.style()), pal().text).size().x
                + 2.0 * ui.spacing().button_padding.x + design::GAP;
            let narrow = ui.available_width() < 600.0 + action_width;
            let mut table = TableBuilder::new(ui)
                .striped(true)
                .cell_layout(Layout::left_to_right(Align::Center))
                .column(Column::exact(36.0))
                .column(Column::remainder().clip(true))
                .column(Column::exact(106.0).clip(true))
                .column(Column::exact(92.0).clip(true));
            if !narrow {
                table = table.column(Column::exact(78.0).clip(true));
            }
            table.column(Column::exact(action_width))
                .header(28.0, |mut row| {
                    for label in ["", "Aplicativo", "Instalada", "Disponível"] {
                        row.col(|ui| { ui.strong(label); });
                    }
                    if !narrow {
                        row.col(|ui| { ui.strong("Origem"); });
                    }
                    row.col(|_| {});
                })
                .body(|body| {
                    body.rows(34.0, visible.len(), |mut row| {
                        let package = visible[row.index()];
                        let key = package.selection_key();
                        row.col(|ui| {
                            let mut selected = self.selected_packages.contains(&key);
                            let eligible = allowed[&key];
                            let response = checkbox_with_text(
                                ui, &mut selected, enabled && eligible,
                                &format!("Selecionar {} para desinstalar", package.name), "",
                            );
                            if response.changed() {
                                if selected {
                                    self.selected_packages.insert(key.clone());
                                } else {
                                    self.selected_packages.remove(&key);
                                }
                            }
                            if !eligible {
                                response.on_hover_text("O WinGet não identificou este aplicativo de forma única.");
                            }
                        });
                        row.col(|ui| {
                            ui.add(egui::Label::new(&package.name).truncate())
                                .on_hover_text(format!("{}\n{}", package.name, package.id));
                        });
                        for raw in [&package.version, &package.available] {
                            let value = if raw.eq_ignore_ascii_case("unknown") { "Desconhecida" } else { raw };
                            row.col(|ui| {
                                ui.add(egui::Label::new(value).truncate()).on_hover_text(value);
                            });
                        }
                        if !narrow {
                            row.col(|ui| {
                                ui.add(egui::Label::new(&package.source).truncate()).on_hover_text(&package.source);
                            });
                        }
                        row.col(|ui| {
                            if package.updatable() && ui.add_enabled(enabled && winget::can_upgrade(package),
                                egui::Button::new("Atualizar")).clicked()
                            {
                                self.selected_packages.clear();
                                winget::upgrade_one(&self.winget, ctx, package.clone());
                            }
                        });
                    });
                });
        });

        if self.review_selection {
            let modal = egui::Modal::new(egui::Id::unique("review_selection")).show(ctx, |ui| {
                ui.set_width(390.0);
                ui.heading("Aplicativos selecionados");
                egui::ScrollArea::vertical().max_height(230.0).show(ui, |ui| {
                    for package in &packages {
                        let key = package.selection_key();
                        if self.selected_packages.contains(&key) {
                            let mut checked = true;
                            ui.horizontal(|ui| {
                                if checkbox_with_text(ui, &mut checked, true, &package.name, "").changed() {
                                    self.selected_packages.remove(&key);
                                }
                                ui.add(egui::Label::new(&package.name).wrap());
                            });
                        }
                    }
                });
                ui.button("Voltar à lista").clicked()
            });
            if modal.inner || modal.should_close() || self.selected_packages.is_empty() {
                self.review_selection = false;
            }
        }
        if self.confirm_uninstall {
            let targets: Vec<_> = packages.iter().filter(|p| self.selected_packages.contains(&p.selection_key())).collect();
            let modal = egui::Modal::new(egui::Id::unique("uninstall_packages")).show(ctx, |ui| {
                ui.set_width(390.0);
                ui.heading(if targets.len() == 1 {
                    "Desinstalar 1 aplicativo?".to_owned()
                } else {
                    format!("Desinstalar {} aplicativos?", targets.len())
                });
                egui::ScrollArea::vertical().max_height(190.0).show(ui, |ui| {
                    for package in &targets {
                        ui.label(&package.name);
                    }
                });
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let cancel = ui.button("Cancelar").clicked();
                    let confirm = ui.add_enabled(!busy && !targets.is_empty(),
                        egui::Button::new("Desinstalar")).clicked();
                    (cancel, confirm)
                }).inner
            });
            if modal.inner.1 {
                self.confirm_uninstall = false;
                self.selected_packages.clear();
                winget::uninstall(&self.winget, ctx, targets.into_iter().cloned().collect());
            } else if modal.inner.0 || modal.should_close() {
                self.confirm_uninstall = false;
            }
        }
    }
}


fn disclosure_icon(ui: &mut egui::Ui, openness: f32, response: &egui::Response) {
    let icon = if openness >= 0.5 { icons::CHEVRON_DOWN } else { icons::CHEVRON_RIGHT };
    icons::paint(ui, icon, response.rect.center(), design::ICON_SIZE, pal().text);
}

fn show_upgrade_report(ui: &mut egui::Ui, target: &str, report: &winget::UpgradeReport, enabled: bool) -> bool {
    let mut reload = false;
    let needs_attention = report.warning.is_some() || !report.pending.is_empty() || !report.unconfirmed.is_empty();
    let (complete, pending) = if report.uninstall { ("Removido", "Ainda instalado") }
        else { ("Atualizado", "Atualização pendente") };
    banner(ui, |ui| {
        icon_label(ui, if needs_attention { icons::INFO } else { icons::CIRCLE_CHECK }, &format!("Resultado · {target}"), 16.0);
        ui.label(format!(
            "{}: {}  ·  {}: {}  ·  Sem confirmação: {}",
            complete, report.completed.len(), pending, report.pending.len(), report.unconfirmed.len(),
        ));
        if let Some(warning) = &report.warning {
            ui.label(warning);
        }
        if report.uninstall && needs_attention {
            reload = ui.add_enabled(enabled, egui::Button::new("Recarregar lista")).clicked();
        }
        egui::CollapsingHeader::new("Ver por aplicativo")
            .icon(disclosure_icon)
            .show(ui, |ui| {
            egui::ScrollArea::vertical().id_salt("upgrade_report").max_height(120.0).show(ui, |ui| {
                for (label, names) in [
                    (complete, &report.completed),
                    (pending, &report.pending),
                    ("Sem confirmação", &report.unconfirmed),
                ] {
                    for name in names {
                        ui.label(format!("{name} · {label}"));
                    }
                }
            });
        });
    });
    ui.add_space(8.0);
    reload
}


const ORPHAN_WARN_BYTES: u64 = 2 * 1024 * 1024 * 1024;

impl SysmonApp {
    fn cleanup_tab(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let (status, progress, scanned, results, orphans, report) = {
            let s = self.cleaner.lock().unwrap_or_else(|e| e.into_inner());
            (s.status, s.progress.clone(), s.scanned, s.results.clone(), s.orphans.clone(), s.report.clone())
        };
        let busy = status != CleanStatus::Idle;
        let accent = pal().text;
        let drives: Vec<String> = {
            let g = self.shared.lock().unwrap_or_else(|e| e.into_inner());
            g.latest
                .disks
                .iter()
                .map(|d| d.name.clone())
                .filter(|d| d.len() == 1 && d.chars().all(|c| c.is_ascii_alphabetic()))
                .collect()
        };

        let chosen: Vec<usize> = (0..self.cats.len())
            .filter(|&i| self.selected[i] && (!self.cats[i].needs_admin || self.elevated))
            .collect();
        let chosen_bytes: u64 = chosen
            .iter()
            .filter_map(|&i| results.get(self.cats[i].id))
            .map(|r| r.bytes)
            .sum();
        let chosen_orphans: Vec<PathBuf> = orphans
            .iter()
            .filter(|o| self.orphan_sel.contains(&o.path))
            .map(|o| o.path.clone())
            .collect();

        let reviewing = matches!(self.confirm, Confirm::Clean | Confirm::CloseBrowsers);
        let includes_browsers = chosen.iter().any(|&index| self.cats[index].id == cleaner::BROWSER_CACHE);
        let empty_recycle_bin = chosen.iter().any(|&i| self.cats[i].id == "recycle");

        page(ui, |ui| {
            ui.horizontal(|ui| {
                if !reviewing && primary_button(ui, "Analisar", accent, !busy).clicked() {
                    self.confirm = Confirm::None;
                    cleaner::scan(&self.cleaner, ctx, self.cats.clone());
                }
                if !reviewing {
                    let label = if scanned {
                        format!("Revisar limpeza ({})", fmt_bytes(chosen_bytes))
                    } else {
                        "Revisar limpeza".to_string()
                    };
                    if secondary_button(ui, &label, !busy && scanned && !chosen.is_empty()).clicked() {
                        self.confirm = Confirm::Clean;
                    }
                }
                if busy {
                    loading_icon(ui);
                    ui.label(RichText::new(progress.as_str()).size(16.0));
                }
            });
            ui.add_space(6.0);

            if reviewing {
                banner(ui, |ui| {
                    ui.label(RichText::new(format!("Revisar limpeza · cerca de {}", fmt_bytes(chosen_bytes))).strong().size(18.0));
                    egui::ScrollArea::vertical()
                        .id_salt("cleanup_review")
                        .max_height((ui.available_height() - 140.0).max(100.0))
                        .show(ui, |ui| {
                            for &index in &chosen {
                                let cat = &self.cats[index];
                                let bytes = results.get(cat.id).map_or(0, |result| result.bytes);
                                let action = if cat.id == "recycle" { "Esvaziar a Lixeira" } else { cat.name };
                                ui.label(format!("{action} · {}", fmt_bytes(bytes)));
                            }
                        });
                    if empty_recycle_bin {
                        ui.horizontal_wrapped(|ui| {
                            show_icon(ui, icons::INFO);
                            ui.label("A Lixeira de todas as unidades será esvaziada. Essa ação é irreversível.");
                        });
                    }
                    ui.horizontal_wrapped(|ui| {
                        if primary_button(ui, "Confirmar limpeza", pal().text, !busy && !chosen.is_empty()).clicked() {
                            if includes_browsers {
                                self.confirm = Confirm::CloseBrowsers;
                            } else {
                                self.confirm = Confirm::None;
                                let cats = chosen.iter().map(|&i| self.cats[i].clone()).collect();
                                cleaner::clean(&self.cleaner, ctx, cats, false);
                            }
                        }
                        if secondary_button(ui, "Voltar à seleção", self.confirm == Confirm::Clean).clicked()
                            || (self.confirm == Confirm::Clean && ui.input(|i| i.key_pressed(egui::Key::Escape)))
                        {
                            self.confirm = Confirm::None;
                        }
                    });
                });
                if self.confirm == Confirm::CloseBrowsers {
                    let modal = egui::Modal::new(egui::Id::unique("close_browsers")).show(ctx, |ui| {
                        ui.set_max_width(430.0);
                        ui.heading("Fechar navegadores para limpar o cache?");
                        ui.label("O Sysmon fechará os navegadores compatíveis abertos na sua conta. Downloads e trabalho não salvo em abas podem ser interrompidos.");
                        ui.horizontal_wrapped(|ui| {
                            if ui.button("Sim, fechar e limpar").clicked() {
                                Some(true)
                            } else if ui.button("Não, pular o cache").clicked() {
                                Some(false)
                            } else {
                                None
                            }
                        }).inner
                    });
                    if let Some(close) = modal.inner {
                        self.confirm = Confirm::None;
                        let cats = chosen.iter().map(|&i| self.cats[i].clone()).collect();
                        cleaner::clean(&self.cleaner, ctx, cats, close);
                    } else if modal.should_close() {
                        self.confirm = Confirm::Clean;
                    }
                }
                return;
            }

            if let Some(r) = &report {
                ui.add_space(6.0);
                banner(ui, |ui| {
                    ui.horizontal_wrapped(|ui| { show_icon(ui, icons::INFO); ui.label(r); });
                });
            }
            ui.add_space(10.0);

            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                section(
                    ui,
                    icons::TRASH,
                    "Arquivos temporários e caches",
                    "Categorias fixas e conhecidas. Use \"Analisar\" para ver quanto cada uma ocupa.",
                    |ui| {
                        let mut restricted_heading = false;
                        let mut categories: Vec<_> = self.cats.iter().enumerate().collect();
                        categories.sort_by_key(|(_, cat)| cat.needs_admin);
                        for (i, cat) in categories {
                            let disabled = cat.needs_admin && !self.elevated;
                            if cat.needs_admin && !restricted_heading {
                                restricted_heading = true;
                                ui.separator();
                                ui.horizontal_wrapped(|ui| {
                                    ui.strong("Categorias de administrador");
                                    if disabled && ui.add_enabled(!busy, egui::Button::new("Reabrir como administrador")).clicked()
                                        && sysutil::relaunch_elevated("--panel --replace-panel --tab=limpeza")
                                    {
                                        std::process::exit(0);
                                    }
                                });
                            }
                            ui.horizontal(|ui| {
                                checkbox(ui, &mut self.selected[i], !busy && !disabled, cat.name);
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if disabled { return; }
                                    match results.get(cat.id) {
                                        Some(r) => {
                                            let unit = if cat.id == "recycle" { "itens" } else { "arquivos" };
                                            ui.label(
                                                RichText::new(format!("{}  ({} {unit})", fmt_bytes(r.bytes), r.files)).size(16.0),
                                            );
                                        }
                                        None => {
                                            ui.label(RichText::new("—").color(pal().text_dim));
                                        }
                                    }
                                });
                            });
                            ui.label(RichText::new(cat.desc).color(pal().text_dim));
                            ui.add_space(8.0);
                        }
                    },
                );

                ui.add_space(14.0);
                section(
                    ui,
                    icons::HARD_DRIVE,
                    "Limpeza de Disco do Windows",
                    "Abre o utilitário nativo do Windows (cleanmgr), que analisa itens a mais, como arquivos de \
                     otimização de entrega, instalações anteriores do Windows e logs do sistema.",
                    |ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Unidade").strong());
                            egui::ComboBox::from_id_salt("cleanmgr_drive")
                                .icon(|ui, rect, visuals, open| {
                                    let icon = if open { icons::CHEVRON_UP } else { icons::CHEVRON_DOWN };
                                    icons::paint(ui, icon, rect.center(), design::ICON_SIZE, visuals.fg_stroke.color);
                                })
                                .selected_text(format!("{}:", self.cleanmgr_drive))
                                .show_ui(ui, |ui| {
                                    for d in &drives {
                                        ui.selectable_value(&mut self.cleanmgr_drive, d.clone(), format!("{d}:"));
                                    }
                                });
                        });
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            if primary_button(ui, "Abrir Limpeza de Disco", pal().text, true).clicked() {
                                sysutil::open_disk_cleanup(&self.cleanmgr_drive, false);
                            }
                            if secondary_button(ui, "Abrir com arquivos do sistema (administrador)", true).clicked() {
                                sysutil::open_disk_cleanup(&self.cleanmgr_drive, true);
                            }
                        });
                        ui.label(RichText::new("Depois de usar, clique em \"Analisar\" para atualizar os tamanhos acima.").color(pal().text_dim));
                    },
                );

                ui.add_space(14.0);
                section(
                    ui,
                    icons::INFO,
                    "Possíveis órfãos (revisão manual)",
                    "Pastas de AppData vazias ou sem programa instalado correspondente e sem uso há meses. \
                     Nada é marcado por padrão e os itens vão para a Lixeira (dá para restaurar).",
                    |ui| {
                        if !scanned {
                            ui.label(RichText::new("Clique em \"Analisar\" para procurar.").color(pal().text_dim));
                            return;
                        }
                        if orphans.is_empty() {
                            ui.label(RichText::new("Nenhum candidato encontrado.").size(16.0));
                            return;
                        }
                        for o in &orphans {
                            let mut checked = self.orphan_sel.contains(&o.path);
                            ui.horizontal(|ui| {
                                if checkbox(ui, &mut checked, !busy, &o.name)
                                    .on_hover_text(o.path.to_string_lossy())
                                    .changed()
                                {
                                    if checked {
                                        self.orphan_sel.insert(o.path.clone());
                                    } else {
                                        self.orphan_sel.remove(&o.path);
                                    }
                                }
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.label(RichText::new(fmt_bytes(o.bytes)).size(16.0));
                                });
                            });
                            ui.label(RichText::new(&o.reason).color(pal().text_dim));
                            if o.bytes >= ORPHAN_WARN_BYTES {
                                ui.label(
                                    RichText::new("Grande: o Windows pode avisar que não cabe na Lixeira.")
                                        .small()
                                        .color(pal().text_dim),
                                );
                            }
                            ui.add_space(8.0);
                        }
                        ui.add_space(4.0);
                        ui.horizontal(|ui| match self.confirm {
                            Confirm::Orphans => {
                                ui.label(
                                    RichText::new(format!("Mover {} pasta(s) para a Lixeira?", chosen_orphans.len()))
                                        .size(16.0)
                                        .strong(),
                                );
                                if primary_button(ui, "Confirmar", pal().text, !busy).clicked() {
                                    self.confirm = Confirm::None;
                                    cleaner::trash_orphans(&self.cleaner, ctx, chosen_orphans.clone());
                                    self.orphan_sel.clear();
                                }
                                if secondary_button(ui, "Cancelar", true).clicked() {
                                    self.confirm = Confirm::None;
                                }
                            }
                            _ => {
                                let label = format!("Mover selecionados para a Lixeira ({})", chosen_orphans.len());
                                if secondary_button(ui, &label, !busy && !chosen_orphans.is_empty()).clicked() {
                                    self.confirm = Confirm::Orphans;
                                }
                            }
                        });
                    },
                );
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::disk::DiskActivity;

    fn has_fitted_text(output: &egui::FullOutput, label: &str) -> bool {
        fn fits(shape: &Shape, clip: Rect, label: &str) -> bool {
            match shape {
                Shape::Text(text) => !text.galley.elided && text.galley.job.text == label
                    && clip.expand(1.0).contains_rect(text.visual_bounding_rect()),
                Shape::Vec(shapes) => shapes.iter().any(|shape| fits(shape, clip, label)),
                _ => false,
            }
        }
        output.shapes.iter().any(|entry| fits(&entry.shape, entry.clip_rect, label))
    }

    #[test]
    fn process_search_exposes_visible_rows_and_recovers_from_no_matches() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut app = SysmonApp::new(Default::default(), None, None);
        let long_name = "processo-com-um-nome-que-excede-a-largura-da-coluna-".repeat(3);
        app.shared.lock().unwrap().processes = (0..80).map(|i| ProcInfo {
            name: format!("{long_name}{i:02}"),
            cpu: 1.0,
            mem_mb: 4.0,
            count: 2,
        }).collect();
        let size = design::MIN_WINDOW;
        let render = |app: &mut SysmonApp| ctx.run_ui(egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, size.into())),
            ..Default::default()
        }, |ui| app.processes_tab(ui));
        app.proc_filter = "  PrOcEsSo  ".into();
        let mut output = render(&mut app);
        output.textures_delta.clear();
        let tree = output.platform_output.accesskit_update.unwrap();
        assert!(tree.nodes.iter().any(|(_, node)| node.label() == Some("Buscar processos")));
        let rows: Vec<_> = tree.nodes.iter().filter_map(|(_, node)| {
            node.value().filter(|value| value.starts_with(&long_name) && value.ends_with("instâncias: 2."))?;
            node.bounds()
        }).collect();
        assert!(rows.len() > 5 && rows.len() < 80);
        let last = rows.iter().map(|rect| rect.y1).reduce(f64::max).unwrap();
        assert!(last >= f64::from(size[1] - f32::from(design::PAGE_PAD) - design::ROW_H));

        app.proc_filter = "sem correspondência".into();
        let mut output = render(&mut app);
        output.textures_delta.clear();
        assert!(has_fitted_text(&output, "Nenhum processo corresponde à busca."));
        assert!(has_fitted_text(&output, "Limpar busca"));
    }

    #[test]
    fn preserves_existing_panel_arguments_across_the_tray_request() {
        let args = ["--window".to_owned(), "--tab=atualizacoes".into(), "--theme=light".into()];
        assert_eq!(panel_args(panel_options(&args)).collect::<Vec<_>>(),
            ["--tab=atualizacoes", "--theme=claro"]);
        assert_eq!(panel_args(usize::MAX).count(), 0);
    }

    #[test]
    fn package_filter_only_reports_zero_for_a_known_inventory() {
        let ctx = egui::Context::default();
        egui_extras::install_image_loaders(&ctx);
        let mut app = SysmonApp::new(Default::default(), None, None);
        for (status, inventory, message, count) in [
            (Status::Checking, winget::InventoryStatus::NotRequested, "Consultando os aplicativos instalados…", false),
            (Status::Idle, winget::InventoryStatus::Unavailable, "Inventário indisponível", false),
            (Status::Idle, winget::InventoryStatus::Available, "O WinGet não encontrou aplicativos instalados.", true),
        ] {
            {
                let mut state = app.winget.lock().unwrap();
                state.status = status;
                state.inventory = inventory;
                state.error = (inventory == winget::InventoryStatus::Unavailable).then(|| "Falha de teste".into());
            }
            let mut output = ctx.run_ui(Default::default(), |ui| app.updates_tab(ui, &ctx));
            output.textures_delta.clear();
            assert!(has_fitted_text(&output, message), "{message}");
            assert_eq!(has_fitted_text(&output, "Com atualização (0)"), count);
            assert!(has_fitted_text(&output, "Recarregar lista"));
        }
    }

    #[test]
    fn package_and_disk_controls_fit_in_dark_and_light() {
        for theme in [Theme::Dark, Theme::Light] {
            for size in [design::MIN_WINDOW, [1440.0, 900.0]] {
                let ctx = egui::Context::default();
                egui_extras::install_image_loaders(&ctx);
                design::install_fonts(&ctx);
                ctx.set_theme(theme);
                LIGHT_MODE.store(theme == Theme::Light, Ordering::Relaxed);
                apply_style(&ctx, theme);
                let input = || egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), size.into())),
                    ..Default::default()
                };
                let mut app = SysmonApp::new(Default::default(), None, None);
                app.sidebar_collapsed = false;
                let mut tab = Tab::Updates;
                {
                    let mut state = app.winget.lock().unwrap();
                    state.inventory = winget::InventoryStatus::Available;
                    state.packages.push(winget::Package {
                        name: "Aplicativo de teste".into(),
                        id: "Vendor.App".into(),
                        version: "Unknown".into(),
                        available: "2.0".into(),
                        source: "winget".into(),
                    });
                }
                let hidden = winget::Package {
                    name: "Outro programa".into(), id: "Vendor.Other".into(), ..Default::default()
                };
                app.selected_packages.insert(hidden.selection_key());
                app.winget.lock().unwrap().packages.push(hidden);
                app.package_search = "vEnDoR.aPP".into();
                app.updates_only = true;
                let mut draw_packages = |ui: &mut egui::Ui| {
                    sidebar(ui, &mut tab, &mut app.sidebar_collapsed, &mut app.release_check);
                    topbar(ui, tab, &mut app.theme_choice);
                    app.updates_tab(ui, &ctx);
                };
                ctx.run_ui(input(), &mut draw_packages).textures_delta.clear();
                let mut output = ctx.run_ui(input(), &mut draw_packages);
                output.textures_delta.clear();
                for label in ["Gerenciador de pacotes", "Aplicativos", "Todos os instalados", "Desinstalar selecionados",
                    "Aplicativo de teste", "Desconhecida", "Atualizar", "Ver selecionados", "Limpar seleção",
                    "Selecionados: 1 · Fora do filtro: 1"] {
                    assert!(has_fitted_text(&output, label), "{theme:?} {size:?}: {label}");
                }

                assert!(!has_fitted_text(&output, "Outro programa"));
                app.review_selection = true;
                let mut review = |ui: &mut egui::Ui| app.updates_tab(ui, &ctx);
                ctx.run_ui(input(), &mut review).textures_delta.clear();
                let output = ctx.run_ui(input(), &mut review);
                assert!(has_fitted_text(&output, "Outro programa"));
                assert_eq!(app.selected_packages.len(), 1);

                let mut data = app.shared.lock().unwrap();
                let snap = Snapshot {
                    physical_disks: (0..2).map(|number| DiskActivity {
                        number, label: format!("Disco {number}"), rates: Some((4.0, 8.0)),
                    }).collect(),
                    ..Default::default()
                };
                data.hist.push_snapshot(&snap);
                data.latest = snap;
                drop(data);
                app.selected_disk = Some(1);
                tab = Tab::Performance;
                let mut output = ctx.run_ui(input(), |ui| {
                    sidebar(ui, &mut tab, &mut app.sidebar_collapsed, &mut app.release_check);
                    topbar(ui, tab, &mut app.theme_choice);
                    app.performance_tab(ui);
                });
                output.textures_delta.clear();
                for label in ["Disco 1", "Leitura", "Gravação", "4.0 MB/s", "8.0 MB/s", "≈ 59 s atrás", "Agora"] {
                    assert!(has_fitted_text(&output, label), "{theme:?} {size:?}: {label}");
                }
            }
        }
    }
}
