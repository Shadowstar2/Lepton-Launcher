use eframe::egui::{self, Color32, CornerRadius, Stroke, Visuals};

pub const BG_CANVAS: Color32 = Color32::from_rgb(15, 17, 22);
pub const BG_CARD: Color32 = Color32::from_rgb(23, 27, 35);
pub const BG_ELEVATED: Color32 = Color32::from_rgb(31, 36, 47);
pub const BORDER_SUBTLE: Color32 = Color32::from_rgb(46, 53, 68);
pub const TEXT_PRIMARY: Color32 = Color32::from_rgb(234, 239, 247);
pub const TEXT_MUTED: Color32 = Color32::from_rgb(142, 154, 176);
pub const ACCENT: Color32 = Color32::from_rgb(79, 172, 254);
pub const OK_GREEN: Color32 = Color32::from_rgb(66, 211, 146);
pub const WARN_AMBER: Color32 = Color32::from_rgb(245, 185, 66);
pub const ERR_RED: Color32 = Color32::from_rgb(240, 100, 100);
pub const DANGER_BG: Color32 = Color32::from_rgb(42, 24, 27);
pub const DANGER_BORDER: Color32 = Color32::from_rgb(122, 54, 60);

pub fn apply_dark_theme(ctx: &egui::Context) {
    let mut visuals = Visuals::dark();
    visuals.window_fill = BG_CANVAS;
    visuals.panel_fill = BG_CANVAS;
    visuals.faint_bg_color = BG_ELEVATED;
    visuals.extreme_bg_color = Color32::from_rgb(11, 13, 17);
    visuals.override_text_color = Some(TEXT_PRIMARY);
    visuals.widgets.noninteractive.bg_fill = BG_CARD;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(8);
    visuals.widgets.inactive.bg_fill = BG_ELEVATED;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(6);
    visuals.widgets.hovered.bg_fill = Color32::from_rgb(41, 48, 63);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, ACCENT);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(6);
    visuals.widgets.active.bg_fill = Color32::from_rgb(52, 62, 82);
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, ACCENT);
    visuals.widgets.active.corner_radius = CornerRadius::same(6);
    visuals.selection.bg_fill = Color32::from_rgb(38, 92, 148);
    visuals.selection.stroke = Stroke::new(1.0_f32, ACCENT);

    ctx.set_visuals(visuals);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = egui::vec2(8.0, 8.0);
    style.spacing.button_padding = egui::vec2(12.0, 6.0);
    ctx.set_style(style);
}

pub fn card_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(BG_CARD)
        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(egui::Margin::same(16))
}

pub fn danger_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(DANGER_BG)
        .stroke(Stroke::new(1.0_f32, DANGER_BORDER))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(egui::Margin::same(16))
}
