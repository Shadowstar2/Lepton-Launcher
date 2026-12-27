use eframe::egui::{self, Color32, CornerRadius, FontId, Margin, Stroke, TextStyle, Visuals};
use lepton_abi::ModLoader;

// Exact Milestone 3 dark palette
pub const BG_CANVAS: Color32 = Color32::from_rgb(15, 17, 21);       // #0F1115
pub const BG_SIDEBAR: Color32 = Color32::from_rgb(18, 21, 27);      // slightly raised rail
pub const BG_CARD: Color32 = Color32::from_rgb(22, 25, 32);         // #161920
pub const BG_HOVER: Color32 = Color32::from_rgb(30, 34, 43);        // #1E222B
pub const BG_INPUT: Color32 = Color32::from_rgb(13, 15, 19);
pub const BORDER_SUBTLE: Color32 = Color32::from_rgb(38, 43, 54);   // #262B36
pub const BORDER_ACTIVE: Color32 = Color32::from_rgb(56, 189, 248); // #38BDF8

pub const TEXT_PRIMARY: Color32 = Color32::from_rgb(232, 237, 245);
pub const TEXT_MUTED: Color32 = Color32::from_rgb(139, 149, 167);
pub const TEXT_DIM: Color32 = Color32::from_rgb(98, 108, 126);

pub const ACCENT_CYAN: Color32 = Color32::from_rgb(56, 189, 248);   // #38BDF8
pub const ACCENT_VIOLET: Color32 = Color32::from_rgb(139, 92, 246); // #8B5CF6
pub const OK_GREEN: Color32 = Color32::from_rgb(52, 211, 153);
pub const WARN_AMBER: Color32 = Color32::from_rgb(251, 191, 36);
pub const ERR_RED: Color32 = Color32::from_rgb(248, 113, 113);
pub const DANGER_BG: Color32 = Color32::from_rgb(40, 22, 26);
pub const DANGER_BORDER: Color32 = Color32::from_rgb(127, 49, 58);

pub const RADIUS_CONTROL: u8 = 8;
pub const RADIUS_CARD: u8 = 12;

pub fn apply_modern_theme(ctx: &egui::Context) {
    let mut visuals = Visuals::dark();
    visuals.window_fill = BG_CARD;
    visuals.panel_fill = BG_CANVAS;
    visuals.faint_bg_color = BG_HOVER;
    visuals.extreme_bg_color = BG_INPUT;
    visuals.override_text_color = Some(TEXT_PRIMARY);
    visuals.window_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    visuals.window_corner_radius = CornerRadius::same(RADIUS_CARD);

    visuals.widgets.noninteractive.bg_fill = BG_CARD;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(RADIUS_CARD);

    visuals.widgets.inactive.bg_fill = BG_HOVER;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(RADIUS_CONTROL);

    visuals.widgets.hovered.bg_fill = Color32::from_rgb(38, 43, 56);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, ACCENT_CYAN);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(RADIUS_CONTROL);

    visuals.widgets.active.bg_fill = Color32::from_rgb(44, 52, 68);
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, ACCENT_VIOLET);
    visuals.widgets.active.corner_radius = CornerRadius::same(RADIUS_CONTROL);

    visuals.selection.bg_fill = Color32::from_rgb(30, 68, 96);
    visuals.selection.stroke = Stroke::new(1.0_f32, ACCENT_CYAN);

    ctx.set_visuals(visuals);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = egui::vec2(10.0_f32, 10.0_f32);
    style.spacing.button_padding = egui::vec2(14.0_f32, 8.0_f32);
    style.spacing.window_margin = Margin::same(18);
    style.text_styles.insert(TextStyle::Heading, FontId::proportional(22.0));
    style.text_styles.insert(TextStyle::Body, FontId::proportional(13.5));
    style.text_styles.insert(TextStyle::Button, FontId::proportional(13.0));
    style.text_styles.insert(TextStyle::Small, FontId::proportional(11.5));
    style.text_styles.insert(TextStyle::Monospace, FontId::monospace(12.0));
    ctx.set_style(style);
}

pub fn card_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(BG_CARD)
        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
        .corner_radius(CornerRadius::same(RADIUS_CARD))
        .inner_margin(Margin::same(18))
}

pub fn instance_card_frame(selected: bool) -> egui::Frame {
    egui::Frame::new()
        .fill(BG_CARD)
        .stroke(Stroke::new(
            1.0_f32,
            if selected { BORDER_ACTIVE } else { BORDER_SUBTLE },
        ))
        .corner_radius(CornerRadius::same(RADIUS_CARD))
        .inner_margin(Margin::same(16))
}

pub fn danger_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(DANGER_BG)
        .stroke(Stroke::new(1.0_f32, DANGER_BORDER))
        .corner_radius(CornerRadius::same(RADIUS_CARD))
        .inner_margin(Margin::same(16))
}

pub fn pill_frame(bg: Color32, border: Color32) -> egui::Frame {
    egui::Frame::new()
        .fill(bg)
        .stroke(Stroke::new(1.0_f32, border))
        .corner_radius(CornerRadius::same(RADIUS_CONTROL))
        .inner_margin(Margin::symmetric(8, 3))
}

pub fn loader_badge_colors(loader: ModLoader) -> (Color32, Color32, Color32) {
    match loader {
        ModLoader::Fabric => (
            Color32::from_rgb(16, 40, 56),
            ACCENT_CYAN,
            ACCENT_CYAN,
        ),
        ModLoader::LegacyFabric => (
            Color32::from_rgb(36, 26, 62),
            ACCENT_VIOLET,
            Color32::from_rgb(196, 181, 253),
        ),
        ModLoader::Vanilla => (
            Color32::from_rgb(30, 34, 43),
            BORDER_SUBTLE,
            TEXT_MUTED,
        ),
    }
}
