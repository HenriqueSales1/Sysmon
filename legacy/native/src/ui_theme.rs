use eframe::egui::{pos2, vec2, Color32, Margin, Mesh, Painter, Rect, Shape};

pub const MIN_WINDOW: [f32; 2] = [900.0, 620.0];
pub const DEFAULT_WINDOW: [f32; 2] = [1120.0, 760.0];
pub const PAGE_PAD: i8 = 18;
pub const CARD_PAD: f32 = 14.0;
pub const CARD_RADIUS: u8 = 7;
pub const CARD_DETAIL_WIDTH: f32 = 350.0;
pub const CARD_DETAIL_HEIGHT: f32 = 296.0;
pub const CONTROL_RADIUS: u8 = 6;
pub const ICON_SIZE: f32 = 17.0;
pub const SIDEBAR_PAD: i8 = 9;
pub const SIDEBAR_COMPACT: f32 = 40.0;
pub const SIDEBAR_EXPANDED: f32 = 193.0;
pub const SIDEBAR_ROW_HEIGHT: f32 = 39.0;
pub const SIDEBAR_ICON_BUTTON: f32 = 34.0;
pub const SIDEBAR_ROW_GAP: f32 = 5.0;
pub const SIDEBAR_META_INSET: f32 = 11.0;
pub const SIDEBAR_META_HEIGHT: f32 = 18.0;
pub const SIDEBAR_META_GAP: f32 = 6.0;
pub const SIDEBAR_STATUS_ICON_SIZE: f32 = 13.0;
pub const SIDEBAR_LABEL_FONT: f32 = 15.0;
pub const SIDEBAR_VERSION_FONT: f32 = 12.5;
pub const HEADER_GAP: f32 = 10.0;
pub const BORDER: f32 = 1.0;
pub const MIN_GRAPH: f32 = 42.0;
pub const STATS_HEIGHT: f32 = 48.0;
pub const CORE_ROW: f32 = 24.0;
pub const SEARCH_WIDTH: f32 = 260.0;
pub const SEARCH_INSET: Margin = Margin::symmetric(12, 8);
pub const CELL_INSET: f32 = 12.0;
pub const ROW_H: f32 = 32.0;
pub const COL_CPU: f32 = 160.0;
pub const COL_MEM: f32 = 188.0;
pub const COL_INST: f32 = 110.0;
pub const ROW_FONT: f32 = 15.0;
pub const GAP: f32 = 8.0;
pub const DOT_STEP: f32 = 19.0;
const DOT_RADIUS: f32 = 0.7;
const GLOW_CELLS: u32 = 16;
const GLOW_RADIUS: f32 = 0.72;

pub struct Palette {
    pub bg: Color32,
    pub card_bg: Color32,
    pub graph_bg: Color32,
    pub grid: Color32,
    pub control_bg: Color32,
    pub text: Color32,
    pub text_dim: Color32,
    pub text_off: Color32,
    pub track: Color32,
    pub edge: Color32,
    pub edge_off: Color32,
    pub chart_edge: Color32,
    pub dots: Color32,
    pub glow: Color32,
    pub blue: Color32,
    pub purple: Color32,
    pub green: Color32,
    pub disk_write: Color32,
    pub amber: Color32,
}

const fn gray(value: u8) -> Color32 {
    Color32::from_gray(value)
}

pub static DARK: Palette = Palette {
    bg: gray(22),
    card_bg: gray(28),
    graph_bg: gray(20),
    grid: gray(43),
    control_bg: gray(45),
    text: gray(241),
    text_dim: gray(174),
    text_off: gray(139),
    track: gray(40),
    edge: gray(117),
    edge_off: gray(69),
    chart_edge: gray(151),
    dots: Color32::from_rgba_premultiplied(30, 30, 30, 30),
    glow: Color32::from_rgba_premultiplied(13, 13, 13, 13),
    blue: Color32::from_rgb(64, 156, 255),
    purple: Color32::from_rgb(178, 112, 255),
    green: Color32::from_rgb(80, 205, 125),
    disk_write: Color32::from_rgb(143, 194, 155),
    amber: Color32::from_rgb(255, 166, 56),
};

pub static LIGHT: Palette = Palette {
    bg: gray(232),
    card_bg: gray(246),
    graph_bg: gray(237),
    grid: gray(211),
    control_bg: gray(222),
    text: gray(25),
    text_dim: gray(76),
    text_off: gray(97),
    track: gray(216),
    edge: gray(119),
    edge_off: gray(168),
    chart_edge: gray(99),
    dots: Color32::from_black_alpha(34),
    glow: Color32::from_black_alpha(16),
    blue: Color32::from_rgb(25, 97, 193),
    purple: Color32::from_rgb(109, 55, 172),
    green: Color32::from_rgb(21, 116, 64),
    disk_write: Color32::from_rgb(74, 109, 82),
    amber: Color32::from_rgb(155, 81, 9),
};

pub fn paint_background(painter: &Painter, rect: Rect, palette: &Palette) {
    let mut glow = Mesh::default();
    let stride = GLOW_CELLS + 1;
    for row in 0..stride {
        for column in 0..stride {
            let x = column as f32 / GLOW_CELLS as f32;
            let y = row as f32 / GLOW_CELLS as f32;
            let distance = vec2(1.0 - x, 1.0 - y).length();
            let strength = (1.0 - distance / GLOW_RADIUS).max(0.0).powi(2);
            glow.colored_vertex(
                pos2(
                    rect.left() + x * rect.width(),
                    rect.top() + y * rect.height(),
                ),
                palette.glow.gamma_multiply(strength),
            );
            if row < GLOW_CELLS && column < GLOW_CELLS {
                let i = row * stride + column;
                glow.add_triangle(i, i + 1, i + stride);
                glow.add_triangle(i + 1, i + stride + 1, i + stride);
            }
        }
    }
    painter.add(Shape::mesh(glow));

    let mut y = rect.top() + DOT_STEP * 0.5;
    while y < rect.bottom() {
        let mut x = rect.left() + DOT_STEP * 0.5;
        while x < rect.right() {
            painter.circle_filled(pos2(x, y), DOT_RADIUS, palette.dots);
            x += DOT_STEP;
        }
        y += DOT_STEP;
    }
}

 pub fn install_fonts(ctx: &eframe::egui::Context) {
    use eframe::egui::{FontData, FontDefinitions, FontFamily};
    let mut definitions = FontDefinitions::default();
    for (family, name, data) in [
        (
            FontFamily::Proportional,
            "Instrument Sans",
            include_bytes!("../../../assets/fonts/InstrumentSans.ttf").as_slice(),
        ),
        (
            FontFamily::Monospace,
            "Martian Mono",
            include_bytes!("../../../assets/fonts/MartianMono.ttf").as_slice(),
        ),
    ] {
        definitions
            .font_data
            .insert(name.into(), FontData::from_static(data).into());
        definitions
            .families
            .entry(family)
            .or_default()
            .insert(0, name.into());
    }
    ctx.set_fonts(definitions);
}
