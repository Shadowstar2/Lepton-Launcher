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

/// Applies a pointing-hand hover cursor to an interactive widget response.
pub fn clickable_cursor(resp: egui::Response) -> egui::Response {
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// High-contrast navigation back button with a crisp painted vector left arrow
/// (`#1F2430` fill, `#2A3242` hover, `#3A4252` border, `#E5E7EB` text).
pub fn back_button(ui: &mut egui::Ui, label: &str) -> egui::Response {
    let font = FontId::proportional(13.0);
    let text_galley = ui.painter().layout_no_wrap(label.to_string(), font.clone(), Color32::from_rgb(0xE5, 0xE7, 0xEB));
    let arrow_w = 14.0_f32;
    let pad_x = 14.0_f32;
    let gap = 7.0_f32;
    let desired = egui::vec2(pad_x + arrow_w + gap + text_galley.size().x + pad_x, 34.0_f32);
    let (rect, response) = ui.allocate_exact_size(desired, Sense::click());
    if ui.is_rect_visible(rect) {
        let pressed = response.is_pointer_button_down_on();
        let hovered = response.hovered();
        let (bg, border, fg) = if pressed {
            (
                Color32::from_rgb(0x1A, 0x22, 0x30),
                ACCENT_CYAN,
                Color32::from_rgb(0xF3, 0xF4, 0xF6),
            )
        } else if hovered {
            (
                Color32::from_rgb(0x2B, 0x34, 0x45),
                ACCENT_CYAN,
                Color32::WHITE,
            )
        } else {
            (
                Color32::from_rgb(0x1F, 0x24, 0x30),
                Color32::from_rgb(0x32, 0x3A, 0x4A),
                Color32::from_rgb(0xE5, 0xE7, 0xEB),
            )
        };
        ui.painter().rect(
            rect,
            CornerRadius::same(RADIUS_CONTROL),
            bg,
            Stroke::new(1.0_f32, border),
            egui::StrokeKind::Inside,
        );

        // Crisp vector left arrow (no font glyph dependency / tofu boxes).
        let cy = rect.center().y;
        let left_x = rect.left() + pad_x + 1.0;
        let right_x = left_x + arrow_w - 2.0;
        let arrow_stroke = Stroke::new(1.6_f32, fg);
        ui.painter()
            .line_segment([egui::pos2(right_x, cy), egui::pos2(left_x, cy)], arrow_stroke);
        ui.painter().line_segment(
            [egui::pos2(left_x + 4.5, cy - 4.0), egui::pos2(left_x, cy)],
            arrow_stroke,
        );
        ui.painter().line_segment(
            [egui::pos2(left_x + 4.5, cy + 4.0), egui::pos2(left_x, cy)],
            arrow_stroke,
        );

        let text_pos = egui::pos2(
            rect.left() + pad_x + arrow_w + gap,
            cy - text_galley.size().y * 0.5,
        );
        ui.painter().galley(text_pos, text_galley, fg);
    }
    clickable_cursor(response)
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

    clickable_cursor(response)
}

/// Interactive secondary button with dynamic idle, hover, and pressed states
/// (used by Manage, Open Folder, Save, Refresh, etc.).
pub fn secondary_button(ui: &mut egui::Ui, label: &str) -> egui::Response {
    let font = FontId::proportional(12.5);
    let text_galley =
        ui.painter()
            .layout_no_wrap(label.to_string(), font, Color32::from_rgb(0xD1, 0xD5, 0xDB));
    let pad_x = 12.0_f32;
    let desired = egui::vec2(text_galley.size().x + pad_x * 2.0, 30.0_f32);
    let (rect, response) = ui.allocate_exact_size(desired, Sense::click());
    if ui.is_rect_visible(rect) {
        let pressed = response.is_pointer_button_down_on();
        let hovered = response.hovered();
        let (bg, border, fg) = if pressed {
            (
                Color32::from_rgb(0x1A, 0x22, 0x30),
                ACCENT_CYAN,
                Color32::from_rgb(0xF3, 0xF4, 0xF6),
            )
        } else if hovered {
            (
                Color32::from_rgb(0x2B, 0x34, 0x45),
                ACCENT_CYAN,
                Color32::WHITE,
            )
        } else {
            (
                Color32::from_rgb(0x1F, 0x24, 0x30),
                Color32::from_rgb(0x32, 0x3A, 0x4A),
                Color32::from_rgb(0xD1, 0xD5, 0xDB),
            )
        };
        ui.painter().rect(
            rect,
            CornerRadius::same(RADIUS_CONTROL),
            bg,
            Stroke::new(1.0_f32, border),
            egui::StrokeKind::Inside,
        );
        let text_pos = egui::pos2(
            rect.center().x - text_galley.size().x * 0.5,
            rect.center().y - text_galley.size().y * 0.5,
        );
        ui.painter().galley(text_pos, text_galley, fg);
    }
    clickable_cursor(response)
}

/// Interactive primary cyan action button (`PLAY`, etc.) with crisp hover and press feedback.
pub fn primary_button(
    ui: &mut egui::Ui,
    label: &str,
    min_size: egui::Vec2,
    enabled: bool,
) -> egui::Response {
    let font = FontId::proportional(13.0);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font, Color32::from_rgb(10, 14, 20));
    let desired = egui::vec2(
        (galley.size().x + 28.0).max(min_size.x),
        min_size.y.max(30.0),
    );
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(desired, sense);
    if ui.is_rect_visible(rect) {
        let (bg, fg) = if !enabled {
            (BG_HOVER, TEXT_DIM)
        } else if response.is_pointer_button_down_on() {
            (
                Color32::from_rgb(0x0E, 0xA5, 0xE9),
                Color32::from_rgb(10, 14, 20),
            )
        } else if response.hovered() {
            (
                Color32::from_rgb(0x67, 0xD4, 0xFF),
                Color32::from_rgb(10, 14, 20),
            )
        } else {
            (ACCENT_CYAN, Color32::from_rgb(10, 14, 20))
        };
        ui.painter()
            .rect_filled(rect, CornerRadius::same(RADIUS_CONTROL), bg);
        let text_pos = egui::pos2(
            rect.center().x - galley.size().x * 0.5,
            rect.center().y - galley.size().y * 0.5,
        );
        ui.painter().galley(text_pos, galley, fg);
    }
    if enabled {
        clickable_cursor(response)
    } else {
        response
    }
}

/// Interactive red-accent action button (`Cancel Launch`, `Stop`) with hover and press feedback.
pub fn danger_action_button(
    ui: &mut egui::Ui,
    label: &str,
    min_size: egui::Vec2,
) -> egui::Response {
    let font = FontId::proportional(13.0);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font, Color32::from_rgb(0xFE, 0xCA, 0xCA));
    let desired = egui::vec2(
        (galley.size().x + 24.0).max(min_size.x),
        min_size.y.max(30.0),
    );
    let (rect, response) = ui.allocate_exact_size(desired, Sense::click());
    if ui.is_rect_visible(rect) {
        let (bg, border, fg) = if response.is_pointer_button_down_on() {
            (
                Color32::from_rgb(0x2D, 0x14, 0x18),
                Color32::from_rgb(0xF8, 0x71, 0x71),
                Color32::from_rgb(0xFE, 0xE2, 0xE2),
            )
        } else if response.hovered() {
            (
                Color32::from_rgb(0x54, 0x25, 0x2C),
                Color32::from_rgb(0xF8, 0x71, 0x71),
                Color32::WHITE,
            )
        } else {
            (
                Color32::from_rgb(0x3B, 0x1D, 0x22),
                Color32::from_rgb(0xEF, 0x44, 0x44),
                Color32::from_rgb(0xFE, 0xCA, 0xCA),
            )
        };
        ui.painter().rect(
            rect,
            CornerRadius::same(RADIUS_CONTROL),
            bg,
            Stroke::new(1.0_f32, border),
            egui::StrokeKind::Inside,
        );
        let text_pos = egui::pos2(
            rect.center().x - galley.size().x * 0.5,
            rect.center().y - galley.size().y * 0.5,
        );
        ui.painter().galley(text_pos, galley, fg);
    }
    clickable_cursor(response)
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
    clickable_cursor(ui.add(btn))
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
    clickable_cursor(response)
}

/// Interactive `Uninstall` button (`#1F2430` fill, `#323A4A` border, red `#EF4444` / `#3B1D22` hover, tactile press).
pub fn uninstall_button(ui: &mut egui::Ui, label: &str, width: f32) -> egui::Response {
    let desired = egui::vec2(width, 32.0_f32);
    let (rect, response) = ui.allocate_exact_size(desired, Sense::click());
    if ui.is_rect_visible(rect) {
        let (bg, border, text_col) = if response.is_pointer_button_down_on() {
            (
                Color32::from_rgb(0x2C, 0x14, 0x18),
                Color32::from_rgb(0xF8, 0x71, 0x71),
                Color32::from_rgb(0xFE, 0xE2, 0xE2),
            )
        } else if response.hovered() {
            (
                Color32::from_rgb(59, 29, 34), // #3B1D22
                Color32::from_rgb(239, 68, 68), // #EF4444
                Color32::from_rgb(252, 165, 165),
            )
        } else {
            (
                Color32::from_rgb(0x1F, 0x24, 0x30),
                Color32::from_rgb(0x32, 0x3A, 0x4A),
                Color32::from_rgb(0xD1, 0xD5, 0xDB),
            )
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
            FontId::proportional(12.5),
            text_col,
        );
    }
    clickable_cursor(response)
}

/// Destructive modal confirmation button (`#3B1D22` fill, `#EF4444` border/text, tactile hover & press).
pub fn destructive_button(ui: &mut egui::Ui, label: &str, width: f32) -> egui::Response {
    let desired = egui::vec2(width, 32.0_f32);
    let (rect, response) = ui.allocate_exact_size(desired, Sense::click());
    if ui.is_rect_visible(rect) {
        let bg = if response.is_pointer_button_down_on() {
            Color32::from_rgb(45, 20, 24)
        } else if response.hovered() {
            Color32::from_rgb(92, 34, 42)
        } else {
            Color32::from_rgb(59, 29, 34) // #3B1D22
        };
        ui.painter().rect(
            rect,
            CornerRadius::same(RADIUS_CONTROL),
            bg,
            Stroke::new(1.0_f32, Color32::from_rgb(239, 68, 68)),
            egui::StrokeKind::Inside,
        );
        ui.painter().text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            label,
            FontId::proportional(12.5),
            Color32::from_rgb(254, 226, 226),
        );
    }
    clickable_cursor(response)
}

/// High-visibility custom RAM slider (`#334155` rail, `#38BDF8` filled progress bar, `#F1F5F9` / `#38BDF8` knob).
pub fn ram_slider(
    ui: &mut egui::Ui,
    value_mb: &mut u64,
    min_mb: u64,
    max_mb: u64,
    step_mb: u64,
    width: f32,
) -> egui::Response {
    let height = 24.0_f32;
    let desired = egui::vec2(width.max(120.0), height);
    let (rect, mut response) = ui.allocate_exact_size(desired, Sense::click_and_drag());
    let knob_radius = 8.0_f32;
    let track_left = rect.left() + knob_radius;
    let track_right = rect.right() - knob_radius;
    let track_span = (track_right - track_left).max(1.0_f32);

    if (response.clicked() || response.dragged()) && ui.is_enabled() {
        if let Some(pos) = response.interact_pointer_pos() {
            let t = ((pos.x - track_left) / track_span).clamp(0.0_f32, 1.0_f32);
            let raw = min_mb as f64 + (max_mb - min_mb) as f64 * t as f64;
            let snapped = ((raw / step_mb as f64).round() as u64)
                .saturating_mul(step_mb)
                .clamp(min_mb, max_mb);
            if snapped != *value_mb {
                *value_mb = snapped;
                response.mark_changed();
            }
        }
    }

    if ui.is_rect_visible(rect) {
        let clamped = (*value_mb).clamp(min_mb, max_mb);
        let t = (clamped - min_mb) as f32 / (max_mb - min_mb).max(1) as f32;
        let knob_x = track_left + track_span * t;
        let center_y = rect.center().y;
        let rail_h = 6.0_f32;

        // Background rail (#334155)
        let rail_rect = egui::Rect::from_min_max(
            egui::pos2(track_left, center_y - rail_h * 0.5_f32),
            egui::pos2(track_right, center_y + rail_h * 0.5_f32),
        );
        ui.painter().rect_filled(
            rail_rect,
            CornerRadius::same(3),
            Color32::from_rgb(51, 65, 85),
        );

        // Filled progress segment (#38BDF8)
        let fill_rect = egui::Rect::from_min_max(
            rail_rect.min,
            egui::pos2(knob_x, rail_rect.max.y),
        );
        ui.painter()
            .rect_filled(fill_rect, CornerRadius::same(3), ACCENT_CYAN);

        // Crisp handle knob (#F1F5F9 fill, #38BDF8 border)
        let knob_center = egui::pos2(knob_x, center_y);
        if response.hovered() || response.dragged() {
            ui.painter().circle_filled(
                knob_center,
                knob_radius + 3.0_f32,
                Color32::from_rgba_unmultiplied(56, 189, 248, 55),
            );
        }
        ui.painter().circle(
            knob_center,
            knob_radius,
            TEXT_INPUT,
            Stroke::new(2.0_f32, ACCENT_CYAN),
        );
    }

    response
}

/// Moves the text cursor of an `egui::TextEdit` to the end of `text`.
pub fn move_caret_to_end(ctx: &egui::Context, id: egui::Id, text: &str) {
    let end = text.chars().count();
    let mut state = egui::text_edit::TextEditState::load(ctx, id).unwrap_or_default();
    state.cursor.set_char_range(Some(egui::text::CCursorRange::one(
        egui::text::CCursor::new(end),
    )));
    state.store(ctx, id);
}

/// Styled dark text input (`#12151C` background, `#262B36` border, cyan when focused).
/// Moves the caret to the end of existing text whenever the input gains focus.
pub fn styled_text_edit<'a>(
    ui: &mut egui::Ui,
    text: &'a mut String,
    hint: &str,
    width: f32,
) -> egui::Response {
    let response = ui
        .scope(|ui| {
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
        .inner;
    if response.gained_focus() {
        move_caret_to_end(ui.ctx(), response.id, text);
    }
    response
}
