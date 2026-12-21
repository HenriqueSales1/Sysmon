 use eframe::egui::{self, Color32, Pos2, Rect, Vec2};

pub type Icon = (&'static str, &'static [u8]);

pub const ACTIVITY: Icon = (
    "bytes://activity.svg",
    include_bytes!("../../../assets/icons/activity.svg"),
);
pub const LIST: Icon = (
    "bytes://list.svg",
    include_bytes!("../../../assets/icons/list.svg"),
);
pub const DOWNLOAD: Icon = (
    "bytes://download.svg",
    include_bytes!("../../../assets/icons/download.svg"),
);
pub const PACKAGE_SEARCH: Icon = (
    "bytes://package-search.svg",
    include_bytes!("../../../assets/icons/package-search.svg"),
);
pub const TRASH: Icon = (
    "bytes://trash.svg",
    include_bytes!("../../../assets/icons/trash.svg"),
);
pub const PANEL_LEFT_OPEN: Icon = (
    "bytes://panel-left-open.svg",
    include_bytes!("../../../assets/icons/panel-left-open.svg"),
);
pub const PANEL_LEFT_CLOSE: Icon = (
    "bytes://panel-left-close.svg",
    include_bytes!("../../../assets/icons/panel-left-close.svg"),
);
pub const SUN: Icon = ("bytes://sun.svg", include_bytes!("../../../assets/icons/sun.svg"));
pub const MOON: Icon = (
    "bytes://moon.svg",
    include_bytes!("../../../assets/icons/moon.svg"),
);
pub const CHECK: Icon = (
    "bytes://check.svg",
    include_bytes!("../assets/icons/check.svg"),
);
pub const CHEVRON_UP: Icon = (
    "bytes://chevron-up.svg",
    include_bytes!("../../../assets/icons/chevron-up.svg"),
);
pub const CHEVRON_DOWN: Icon = (
    "bytes://chevron-down.svg",
    include_bytes!("../../../assets/icons/chevron-down.svg"),
);
pub const CIRCLE_CHECK: Icon = (
    "bytes://circle-check.svg",
    include_bytes!("../assets/icons/circle-check.svg"),
);
pub const CPU: Icon = ("bytes://cpu.svg", include_bytes!("../../../assets/icons/cpu.svg"));
pub const GPU: Icon = ("bytes://gpu.svg", include_bytes!("../../../assets/icons/gpu.svg"));
pub const MEMORY_STICK: Icon = (
    "bytes://memory-stick.svg",
    include_bytes!("../../../assets/icons/memory-stick.svg"),
);
pub const HARD_DRIVE: Icon = (
    "bytes://hard-drive.svg",
    include_bytes!("../../../assets/icons/hard-drive.svg"),
);
pub const INFO: Icon = (
    "bytes://info.svg",
    include_bytes!("../assets/icons/info.svg"),
);
pub const LOADER_CIRCLE: Icon = (
    "bytes://loader-circle.svg",
    include_bytes!("../../../assets/icons/loader-circle.svg"),
);
pub const CHEVRON_RIGHT: Icon = (
    "bytes://chevron-right.svg",
    include_bytes!("../../../assets/icons/chevron-right.svg"),
);

pub fn image((uri, svg): Icon, color: Color32) -> egui::Image<'static> {
    egui::Image::from_bytes(uri, svg).tint(color)
}

pub fn paint(ui: &egui::Ui, icon: Icon, center: Pos2, size: f32, color: Color32) {
    image(icon, color).paint_at(ui, Rect::from_center_size(center, Vec2::splat(size)));
}
