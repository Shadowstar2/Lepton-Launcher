use eframe::egui::{self, Color32, CornerRadius, FontId, Margin, Sense, Stroke, TextStyle, Visuals};
use lepton_abi::ModLoader;

// Exact Milestone 3 / UI Polish dark palette
pub const BG_CANVAS: Color32 = Color32::from_rgb(15, 17, 21);        // #0F1115
pub const BG_SIDEBAR: Color32 = Color32::from_rgb(18, 21, 27);       // slightly raised rail
pub const BG_CARD: Color32 = Color32::from_rgb(22, 25, 32);          // #161920
pub const BG_MOD_ROW: Color32 = Color32::from_rgb(26, 30, 39);       // #1A1E27
pub const BG_HOVER: Color32 = Color32::from_rgb(30, 34, 43);         // #1E222B
pub const BG_BTN_HOVER: Color32 = Color32::from_rgb(42, 48, 61);     // #2A303D
pub const BG_INPUT: Color32 = Color32::from_rgb(18, 21, 28);         // #12151C
pub const BORDER_SUBTLE: Color32 = Color32::from_rgb(38, 43, 54);    // #262B36
pub const BORDER_BUTTON: Color32 = Color32::from_rgb(46, 52, 64);    // #2E3440
pub const BORDER_ACTIVE: Color32 = Color32::from_rgb(56, 189, 248);  // #38BDF8

pub const TEXT_BRIGHT: Color32 = Color32::from_rgb(248, 250, 252);   // #F8FAFC
pub const TEXT_PRIMARY: Color32 = Color32::from_rgb(226, 232, 240);  // #E2E8F0
pub const TEXT_INPUT: Color32 = Color32::from_rgb(241, 245, 249);    // #F1F5F9
pub const TEXT_MUTED: Color32 = Color32::from_rgb(148, 163, 184);    // #94A3B8
pub const TEXT_DIM: Color32 = Color32::from_rgb(100, 116, 139);      // #64748B

pub const ACCENT_CYAN: Color32 = Color32::from_rgb(56, 189, 248);    // #38BDF8
pub const ACCENT_VIOLET: Color32 = Color32::from_rgb(139, 92, 246);  // #8B5CF6
pub const OK_GREEN: Color32 = Color32::from_rgb(52, 211, 153);
pub const WARN_AMBER: Color32 = Color32::from_rgb(251, 191, 36);
pub const ERR_RED: Color32 = Color32::from_rgb(248, 113, 113);
pub const ERR_RED_HOVER_BG: Color32 = Color32::from_rgb(58, 26, 30);
pub const ERR_RED_HOVER_BORDER: Color32 = Color32::from_rgb(185, 72, 78);
pub const DANGER_BG: Color32 = Color32::from_rgb(40, 22, 26);
pub const DANGER_BORDER: Color32 = Color32::from_rgb(127, 49, 58);

pub const RADIUS_CONTROL: u8 = 8;
pub const RADIUS_CARD: u8 = 12;

pub fn apply_modern_theme(ctx: &egui::Context) {
    let mut visuals = Visuals::dark();
    visuals.dark_mode = true;
    visuals.window_fill = BG_CARD;
    visuals.panel_fill = BG_CANVAS;
    visuals.faint_bg_color = BG_HOVER;
    visuals.extreme_bg_color = BG_INPUT;
    visuals.code_bg_color = BG_INPUT;
    visuals.override_text_color = Some(TEXT_INPUT);
    visuals.window_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    visuals.window_corner_radius = CornerRadius::same(RADIUS_CARD);
    visuals.menu_corner_radius = CornerRadius::same(RADIUS_CONTROL);

    // Non-interactive surfaces (frames, separators, labels) — subtle dark border, crisp light text.
    visuals.widgets.noninteractive.bg_fill = BG_CARD;
    visuals.widgets.noninteractive.weak_bg_fill = BG_CARD;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT_BRIGHT);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(RADIUS_CARD);

    // Inactive buttons / inputs / checkboxes — dark #1E222B, subtle #2E3440 border.
    visuals.widgets.inactive.bg_fill = BG_HOVER;
    visuals.widgets.inactive.weak_bg_fill = BG_HOVER;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER_BUTTON);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(RADIUS_CONTROL);

    // Hovered buttons / inputs — #2A303D fill, subtle cyan border.
    visuals.widgets.hovered.bg_fill = BG_BTN_HOVER;
    visuals.widgets.hovered.weak_bg_fill = BG_BTN_HOVER;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, ACCENT_CYAN);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, TEXT_BRIGHT);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(RADIUS_CONTROL);

    // Active / pressed / focused widgets — dark tint, cyan border.
    visuals.widgets.active.bg_fill = Color32::from_rgb(36, 44, 58);
    visuals.widgets.active.weak_bg_fill = Color32::from_rgb(36, 44, 58);
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, ACCENT_CYAN);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, TEXT_BRIGHT);
    visuals.widgets.active.corner_radius = CornerRadius::same(RADIUS_CONTROL);

    // Open popups / combo boxes.
    visuals.widgets.open.bg_fill = BG_BTN_HOVER;
    visuals.widgets.open.weak_bg_fill = BG_BTN_HOVER;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0_f32, ACCENT_CYAN);
    visuals.widgets.open.fg_stroke = Stroke::new(1.0_f32, TEXT_BRIGHT);
    visuals.widgets.open.corner_radius = CornerRadius::same(RADIUS_CONTROL);

    visuals.selection.bg_fill = Color32::from_rgb(24, 62, 88);
    visuals.selection.stroke = Stroke::new(1.0_f32, ACCENT_CYAN);
    visuals.hyperlink_color = ACCENT_CYAN;

    ctx.options_mut(|o| o.theme_preference = egui::ThemePreference::Dark);
    ctx.set_theme(egui::Theme::Dark);
    ctx.set_visuals_of(egui::Theme::Dark, visuals.clone());
    ctx.set_visuals(visuals);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = egui::vec2(10.0_f32, 8.0_f32);
    style.spacing.button_padding = egui::vec2(12.0_f32, 6.0_f32);
    style.spacing.window_margin = Margin::same(18);
    style.spacing.icon_width = 16.0_f32;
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
        .inner_margin(Margin::same(16))
}

pub fn modal_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(BG_CARD)
        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
        .corner_radius(CornerRadius::same(RADIUS_CARD))
        .inner_margin(Margin::same(20))
}

pub fn mod_row_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(BG_MOD_ROW)
        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
        .corner_radius(CornerRadius::same(RADIUS_CONTROL))
        .inner_margin(Margin::symmetric(14, 10))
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

/// Sleek dark/cyan pill toggle switch (replaces default bright-white square checkboxes).
pub fn toggle_switch(ui: &mut egui::Ui, on: &mut bool, accent: Color32) -> egui::Response {
    let desired_size = egui::vec2(34.0_f32, 18.0_f32);
    let (rect, mut response) = ui.allocate_exact_size(desired_size, Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }

    if ui.is_rect_visible(rect) {
        let how_on = ui.ctx().animate_bool_responsive(response.id, *on);
        let radius = rect.height() * 0.5_f32;
        let bg = egui::lerp(
            egui::Rgba::from(BG_HOVER)..=egui::Rgba::from(accent),
            how_on,
        );
        let border = if response.hovered() {
            ACCENT_CYAN
        } else if *on {
            accent
        } else {
            BORDER_BUTTON
        };
        ui.painter()
            .rect(rect, CornerRadius::same(radius as u8), bg, Stroke::new(1.0_f32, border), egui::StrokeKind::Inside);

        let circle_x = egui::lerp((rect.left() + radius)..=(rect.right() - radius), how_on);
        let center = egui::pos2(circle_x, rect.center().y);
        let knob_color = if *on {
            Color32::from_rgb(12, 16, 22)
        } else {
            TEXT_MUTED
        };
        ui.painter().circle_filled(center, radius - 3.0_f32, knob_color);
    }

    response
}

/// Subtle dark secondary button (`#1E222B`, hover `#2A303D`, `#2E3440` border, `#E2E8F0` text).
pub fn secondary_button(ui: &mut egui::Ui, label: &str) -> egui::Response {
    let btn = egui::Button::new(egui::RichText::new(label).size(12.5).color(TEXT_PRIMARY))
        .fill(BG_HOVER)
        .stroke(Stroke::new(1.0_f32, BORDER_BUTTON))
        .corner_radius(CornerRadius::same(RADIUS_CONTROL))
        .min_size(egui::vec2(0.0_f32, 30.0_f32));
    ui.add(btn)
}

/// Crisp dark selectable pill button for modal presets and loader toggles.
pub fn pill_select_button(ui: &mut egui::Ui, selected: bool, label: &str) -> egui::Response {
    let fill = if selected {
        Color32::from_rgb(20, 44, 62)
    } else {
        BG_HOVER
    };
    let border = if selected { ACCENT_CYAN } else { BORDER_BUTTON };
    let text_col = if selected { ACCENT_CYAN } else { TEXT_PRIMARY };
    let btn = egui::Button::new(egui::RichText::new(label).size(12.0).color(text_col))
        .fill(fill)
        .stroke(Stroke::new(1.0_f32, border))
        .corner_radius(CornerRadius::same(RADIUS_CONTROL))
        .min_size(egui::vec2(0.0_f32, 28.0_f32));
    ui.add(btn)
}

/// Sleek dark outlined action button (`#1A2230` fill, cyan border brightening on hover, `#F1F5F9` text).
pub fn outline_accent_button(ui: &mut egui::Ui, label: &str, width: f32) -> egui::Response {
    let desired = egui::vec2(width, 32.0_f32);
    let (rect, response) = ui.allocate_exact_size(desired, Sense::click());
    if ui.is_rect_visible(rect) {
        let hovered = response.hovered();
        let bg = if hovered {
            Color32::from_rgb(30, 41, 59) // #1E293B
        } else {
            Color32::from_rgb(26, 34, 48) // #1A2230
        };
        let border = if hovered {
            Color32::from_rgb(103, 212, 255)
        } else {
            Color32::from_rgb(42, 126, 168)
        };
        ui.painter().rect(
            rect,
            CornerRadius::same(RADIUS_CONTROL),
            bg,
            Stroke::new(1.0_f32, border),
            egui::StrokeKind::Inside,
        );
        ui.painter().text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            label,
            FontId::proportional(12.0),
            TEXT_INPUT,
        );
    }
    response
}

/// Ghost button with muted red tint on hover only (never a bright white box).
pub fn ghost_danger_button(ui: &mut egui::Ui, label: &str) -> egui::Response {
    let desired = egui::vec2(66.0_f32, 26.0_f32);
    let (rect, response) = ui.allocate_exact_size(desired, Sense::click());
    if ui.is_rect_visible(rect) {
        let hovered = response.hovered();
        let bg = if hovered {
            ERR_RED_HOVER_BG
        } else {
            Color32::TRANSPARENT
        };
        let border = if hovered {
            ERR_RED_HOVER_BORDER
        } else {
            BORDER_SUBTLE
        };
        let text_col = if hovered { ERR_RED } else { TEXT_MUTED };
        ui.painter().rect(
            rect,
            CornerRadius::same(6),
            bg,
            Stroke::new(1.0_f32, border),
            egui::StrokeKind::Inside,
        );
        ui.painter().text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            label,
            FontId::proportional(11.5),
            text_col,
        );
    }
    response
}

/// Styled dark text input (`#12151C` background, `#262B36` border, cyan when focused).
pub fn styled_text_edit<'a>(
    ui: &mut egui::Ui,
    text: &'a mut String,
    hint: &str,
    width: f32,
) -> egui::Response {
    ui.scope(|ui| {
        let visuals = ui.visuals_mut();
        visuals.extreme_bg_color = BG_INPUT;
        visuals.widgets.inactive.bg_fill = BG_INPUT;
        visuals.widgets.inactive.weak_bg_fill = BG_INPUT;
        visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
        visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, BORDER_BUTTON);
        visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, ACCENT_CYAN);
        ui.add(
            egui::TextEdit::singleline(text)
                .hint_text(egui::RichText::new(hint).color(TEXT_DIM))
                .text_color(TEXT_INPUT)
                .desired_width(width)
                .margin(Margin::symmetric(10, 6)),
        )
    })
    .inner
}
