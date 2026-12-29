package net.lepton.ui.hud;

import net.lepton.ui.LeptonTheme;
import net.lepton.ui.hud.LeptonHudConfig.HudModule;
import net.lepton.ui.hud.LeptonHudConfig.ModuleConfig;
import net.minecraft.client.MinecraftClient;
import net.minecraft.client.gui.DrawContext;
import net.minecraft.client.gui.screen.Screen;
import net.minecraft.text.Text;
import org.lwjgl.glfw.GLFW;

/**
 * Compact Right-Shift overlay menu exposing all 8 QoL HUD toggles in a clean 2-column grid.
 * Renders all buttons with pure flat-color rounded geometry (no UV-stretched sprites) and
 * isolates HUD rendering inside push/pop matrices so buttons never warp or bleed.
 */
public final class LeptonHudScreen extends Screen {
    private static final int CARD_W = 332;
    private static final int CARD_H = 256;

    // Pollable digit keys (top row + numpad) for typing Tab List Scale without TextFieldWidget/charTyped.
    private static final int[] DIGIT_KEYS = {
            GLFW.GLFW_KEY_0, GLFW.GLFW_KEY_1, GLFW.GLFW_KEY_2, GLFW.GLFW_KEY_3, GLFW.GLFW_KEY_4,
            GLFW.GLFW_KEY_5, GLFW.GLFW_KEY_6, GLFW.GLFW_KEY_7, GLFW.GLFW_KEY_8, GLFW.GLFW_KEY_9
    };
    private static final int[] NUMPAD_KEYS = {
            GLFW.GLFW_KEY_KP_0, GLFW.GLFW_KEY_KP_1, GLFW.GLFW_KEY_KP_2, GLFW.GLFW_KEY_KP_3, GLFW.GLFW_KEY_KP_4,
            GLFW.GLFW_KEY_KP_5, GLFW.GLFW_KEY_KP_6, GLFW.GLFW_KEY_KP_7, GLFW.GLFW_KEY_KP_8, GLFW.GLFW_KEY_KP_9
    };

    private boolean wasLeftDown = true;
    private boolean wasRightShiftDown = true;
    private boolean wasEscDown = true;
    private boolean wasBackspaceDown = false;
    private boolean wasEnterDown = false;
    private final boolean[] wasDigitDown = new boolean[10];
    private final boolean[] wasNumpadDown = new boolean[10];

    private boolean draggingTabSlider = false;
    private boolean editingTabValue = false;
    private String tabInputBuffer = "";

    public LeptonHudScreen() {
        super(Text.literal("Lepton HUD"));
    }

    @Override
    public boolean shouldPause() {
        return false;
    }

    @Override
    public void removed() {
        this.draggingTabSlider = false;
        this.editingTabValue = false;
        this.tabInputBuffer = "";
        LeptonHudInteraction.resetTransientState();
        super.removed();
    }

    @Override
    public void render(DrawContext ctx, int mouseX, int mouseY, float delta) {
        MinecraftClient mc = this.client;
        if (mc == null) {
            return;
        }

        long handle = mc.getWindow().getHandle();
        boolean leftDown = GLFW.glfwGetMouseButton(handle, GLFW.GLFW_MOUSE_BUTTON_LEFT) == GLFW.GLFW_PRESS;
        boolean leftPressed = leftDown && !this.wasLeftDown;
        boolean leftReleased = !leftDown && this.wasLeftDown;
        this.wasLeftDown = leftDown;

        boolean shiftHeld = GLFW.glfwGetKey(handle, GLFW.GLFW_KEY_LEFT_SHIFT) == GLFW.GLFW_PRESS
                || GLFW.glfwGetKey(handle, GLFW.GLFW_KEY_RIGHT_SHIFT) == GLFW.GLFW_PRESS;

        boolean rshiftDown = GLFW.glfwGetKey(handle, GLFW.GLFW_KEY_RIGHT_SHIFT) == GLFW.GLFW_PRESS;
        boolean rshiftPressed = rshiftDown && !this.wasRightShiftDown;
        this.wasRightShiftDown = rshiftDown;

        boolean escDown = GLFW.glfwGetKey(handle, GLFW.GLFW_KEY_ESCAPE) == GLFW.GLFW_PRESS;
        boolean escPressed = escDown && !this.wasEscDown;
        this.wasEscDown = escDown;

        if (this.editingTabValue) {
            if (escPressed) {
                this.editingTabValue = false;
                this.tabInputBuffer = "";
            } else {
                pollTabInputKeys(handle);
            }
        } else if (rshiftPressed || escPressed) {
            LeptonHudConfig.get().save();
            mc.setScreen(null);
            return;
        }

        int cx = (this.width - CARD_W) / 2;
        int cy = (this.height - CARD_H) / 2;
        boolean overCard = hit(cx, cy, CARD_W, CARD_H, mouseX, mouseY);

        // Soft backdrop scrim (leaves live world + modules crisp behind it).
        ctx.fill(0, 0, this.width, this.height, 0x550A0D12);

        // Direct interactive drag & corner-scale layer behind/around the centered settings card.
        LeptonHudInteraction.renderAndInteract(ctx, mc, mouseX, mouseY, overCard || this.draggingTabSlider);

        // Isolate settings card + buttons inside a clean identity matrix scope.
        boolean pushed = LeptonTheme.pushScaled(ctx, 0.0f, 0.0f, 1.0f);
        try {
            renderSettingsCard(ctx, mc, cx, cy, mouseX, mouseY, leftPressed, leftDown, leftReleased, shiftHeld);
        } finally {
            if (pushed) {
                LeptonTheme.popScaled(ctx);
            }
        }
    }

    private void renderSettingsCard(
            DrawContext ctx,
            MinecraftClient mc,
            int cx,
            int cy,
            int mouseX,
            int mouseY,
            boolean leftPressed,
            boolean leftDown,
            boolean leftReleased,
            boolean shiftHeld
    ) {
        // Card container
        LeptonTheme.drawModernCard(ctx, cx, cy, CARD_W, CARD_H, 0xE60F131B, LeptonTheme.HUD_CARD_BORDER);

        // Header bar
        ctx.fill(cx + 14, cy + 14, cx + 17, cy + 24, LeptonTheme.ACCENT_CYAN);
        LeptonTheme.drawTextWithShadow(
                ctx,
                this.textRenderer,
                Text.literal("LEPTON HUD"),
                cx + 22,
                cy + 15,
                LeptonTheme.TEXT_PRIMARY
        );
        String hint = "RShift";
        LeptonTheme.drawTextWithShadow(
                ctx,
                this.textRenderer,
                Text.literal(hint),
                cx + CARD_W - 14 - this.textRenderer.getWidth(hint),
                cy + 15,
                LeptonTheme.TEXT_DIM
        );
        ctx.fill(cx + 12, cy + 31, cx + CARD_W - 12, cy + 32, 0x1AFFFFFF);

        // 2-column × 4-row grid for all 8 QoL modules
        LeptonHudConfig cfg = LeptonHudConfig.get();
        HudModule[] modules = HudModule.values();
        int padX = 12;
        int colGap = 6;
        int rowGap = 5;
        int colW = (CARD_W - padX * 2 - colGap) / 2;
        int rowH = 26;
        int gridTopY = cy + 40;

        for (int i = 0; i < modules.length; i++) {
            HudModule mod = modules[i];
            ModuleConfig mcfg = cfg.module(mod);
            int col = i % 2;
            int row = i / 2;
            int rx = cx + padX + col * (colW + colGap);
            int ry = gridTopY + row * (rowH + rowGap);
            boolean hovered = hit(rx, ry, colW, rowH, mouseX, mouseY);

            int fill = hovered ? 0xCC1C222E : 0x8C10141C;
            int border = hovered ? LeptonTheme.HUD_ACCENT_BORDER : LeptonTheme.HUD_CARD_BORDER;
            LeptonTheme.drawModernCard(ctx, rx, ry, colW, rowH, fill, border);

            int labelColor = mcfg.enabled ? LeptonTheme.TEXT_PRIMARY : LeptonTheme.TEXT_MUTED;
            LeptonTheme.drawTextWithShadow(
                    ctx,
                    this.textRenderer,
                    Text.literal(mod.displayName),
                    rx + 9,
                    ry + (rowH - this.textRenderer.fontHeight) / 2 + 1,
                    labelColor
            );

            // Crisp ON / OFF pill + compact BG background toggle chip
            int pillW = 28;
            int pillH = 14;
            int pillX = rx + colW - pillW - 6;
            int pillY = ry + (rowH - pillH) / 2;

            int bgW = 20;
            int bgH = 14;
            int bgX = pillX - bgW - 3;
            int bgY = pillY;
            boolean bgHover = hit(bgX, bgY, bgW, bgH, mouseX, mouseY);

            int bgFill = mcfg.showBackground ? 0xFF1E2A3A : (bgHover ? 0xCC1C222E : 0xFF10131A);
            int bgBorder = bgHover
                    ? LeptonTheme.ACCENT_CYAN
                    : (mcfg.showBackground ? 0x8038BDF8 : LeptonTheme.HUD_CARD_BORDER);
            int bgFg = mcfg.showBackground ? LeptonTheme.TEXT_PRIMARY : LeptonTheme.TEXT_DIM;
            LeptonTheme.drawModernCard(ctx, bgX, bgY, bgW, bgH, bgFill, bgBorder);
            LeptonTheme.drawCenteredTextWithShadow(
                    ctx,
                    this.textRenderer,
                    Text.literal("BG"),
                    bgX + bgW / 2,
                    bgY + (bgH - this.textRenderer.fontHeight) / 2 + 1,
                    bgFg
            );

            int pillFill = mcfg.enabled ? 0xFF142C3E : 0xFF1E222B;
            int pillBorder = mcfg.enabled ? LeptonTheme.HUD_ACCENT_BORDER : LeptonTheme.HUD_CARD_BORDER;
            int pillFg = mcfg.enabled ? LeptonTheme.ACCENT_CYAN : LeptonTheme.TEXT_DIM;
            LeptonTheme.drawModernCard(ctx, pillX, pillY, pillW, pillH, pillFill, pillBorder);
            LeptonTheme.drawCenteredTextWithShadow(
                    ctx,
                    this.textRenderer,
                    Text.literal(mcfg.enabled ? "ON" : "OFF"),
                    pillX + pillW / 2,
                    pillY + (pillH - this.textRenderer.fontHeight) / 2 + 1,
                    pillFg
            );

            if (leftPressed && hovered) {
                if (bgHover) {
                    mcfg.showBackground = !mcfg.showBackground;
                } else {
                    mcfg.enabled = !mcfg.enabled;
                }
                cfg.save();
            }
        }

        // Tab List Scale slider + clickable Auto reset + typeable percentage input
        int tabRowY = gridTopY + 4 * (rowH + rowGap) + 2;
        int tabRowW = CARD_W - padX * 2;
        int tabRowX = cx + padX;
        int tabRowH = 38;
        renderTabScaleControl(ctx, mc, cfg, tabRowX, tabRowY, tabRowW, tabRowH, mouseX, mouseY, leftPressed, leftDown, leftReleased, shiftHeld);

        // Subtle inline helper text (clarifies BG chip and Reset defaults)
        LeptonTheme.drawCenteredTextWithShadow(
                ctx,
                this.textRenderer,
                Text.literal("BG = dark card background  \u2022  Reset = FPS only"),
                cx + CARD_W / 2,
                cy + CARD_H - 46,
                LeptonTheme.TEXT_DIM
        );

        // Clean fixed-height footer toolbar: [Reset]  [Done] (pure vector fills, zero UV sprites)
        int btnY = cy + CARD_H - 32;
        int btnH = 22;
        int btnGap = 8;
        int btnW = (CARD_W - padX * 2 - btnGap) / 2;
        int resetX = cx + padX;
        int doneX = resetX + btnW + btnGap;
        int doneW = CARD_W - padX * 2 - btnW - btnGap;

        if (drawToolbarButton(ctx, resetX, btnY, btnW, btnH, "Reset", false, mouseX, mouseY) && leftPressed) {
            this.draggingTabSlider = false;
            this.editingTabValue = false;
            this.tabInputBuffer = "";
            cfg.resetDefaults();
            return;
        }
        if (drawToolbarButton(ctx, doneX, btnY, doneW, btnH, "Done", true, mouseX, mouseY) && leftPressed) {
            if (this.editingTabValue) {
                commitTabInput(cfg);
            }
            cfg.save();
            mc.setScreen(null);
        }
    }

    private void renderTabScaleControl(
            DrawContext ctx,
            MinecraftClient mc,
            LeptonHudConfig cfg,
            int x,
            int y,
            int w,
            int h,
            int mouseX,
            int mouseY,
            boolean leftPressed,
            boolean leftDown,
            boolean leftReleased,
            boolean shiftHeld
    ) {
        boolean isAuto = cfg.tabListScale <= 0.0f;
        float effective = cfg.effectiveTabScale(LeptonTheme.getScaleFactor(mc));
        int pctDisplay = Math.round(effective * 100.0f);

        // Card frame
        LeptonTheme.drawModernCard(ctx, x, y, w, h, 0x8C10141C, LeptonTheme.HUD_CARD_BORDER);

        // Top row: label on left, [Auto] pill + editable [NN%] box on right
        LeptonTheme.drawTextWithShadow(
                ctx,
                this.textRenderer,
                Text.literal("Tab List Scale"),
                x + 9,
                y + 7,
                LeptonTheme.TEXT_PRIMARY
        );

        int valBoxW = 40;
        int valBoxH = 14;
        int valBoxX = x + w - 9 - valBoxW;
        int valBoxY = y + 4;
        boolean valHover = hit(valBoxX, valBoxY, valBoxW, valBoxH, mouseX, mouseY);

        int autoW = 30;
        int autoH = 14;
        int autoX = valBoxX - 5 - autoW;
        int autoY = y + 4;
        boolean autoHover = hit(autoX, autoY, autoW, autoH, mouseX, mouseY);

        // Auto pill
        int autoFill = isAuto ? 0xFF142C3E : (autoHover ? 0xCC262E3E : 0xFF1E222B);
        int autoBorder = (isAuto || autoHover) ? LeptonTheme.HUD_ACCENT_BORDER : LeptonTheme.HUD_CARD_BORDER;
        int autoFg = isAuto ? LeptonTheme.ACCENT_CYAN : LeptonTheme.TEXT_DIM;
        LeptonTheme.drawModernCard(ctx, autoX, autoY, autoW, autoH, autoFill, autoBorder);
        LeptonTheme.drawCenteredTextWithShadow(
                ctx,
                this.textRenderer,
                Text.literal("Auto"),
                autoX + autoW / 2,
                autoY + 3,
                autoFg
        );

        // Typeable percentage box
        int valFill = this.editingTabValue ? 0xFF0C1622 : (valHover ? 0xCC1C222E : 0xFF151A24);
        int valBorder = (this.editingTabValue || valHover) ? LeptonTheme.ACCENT_CYAN : LeptonTheme.HUD_CARD_BORDER;
        LeptonTheme.drawModernCard(ctx, valBoxX, valBoxY, valBoxW, valBoxH, valFill, valBorder);
        String boxText;
        if (this.editingTabValue) {
            boolean caret = ((System.currentTimeMillis() / 450L) & 1L) == 0L;
            boxText = this.tabInputBuffer + (caret ? "|" : "");
        } else {
            boxText = pctDisplay + "%";
        }
        LeptonTheme.drawCenteredTextWithShadow(
                ctx,
                this.textRenderer,
                Text.literal(boxText),
                valBoxX + valBoxW / 2,
                valBoxY + 3,
                this.editingTabValue ? LeptonTheme.TEXT_PRIMARY : LeptonTheme.ACCENT_CYAN
        );

        // Handle clicks on Auto pill and percentage box
        if (leftPressed) {
            if (autoHover) {
                this.editingTabValue = false;
                this.tabInputBuffer = "";
                cfg.tabListScale = 0.0f;
                cfg.save();
            } else if (valHover) {
                this.editingTabValue = true;
                this.tabInputBuffer = String.valueOf(pctDisplay);
                syncInputKeyEdges(mc.getWindow().getHandle());
            } else if (this.editingTabValue) {
                commitTabInput(cfg);
            }
        }

        // Bottom row: smooth drag slider (40%..=120%)
        int trackX = x + 11;
        int trackW = w - 22;
        int trackY = y + 26;
        int trackH = 4;
        boolean sliderHit = hit(trackX - 4, trackY - 6, trackW + 8, trackH + 12, mouseX, mouseY);

        if (leftPressed && sliderHit && !autoHover && !valHover) {
            this.draggingTabSlider = true;
            if (this.editingTabValue) {
                this.editingTabValue = false;
                this.tabInputBuffer = "";
            }
        }
        if (this.draggingTabSlider && leftDown) {
            float t = Math.max(0.0f, Math.min(1.0f, (mouseX - trackX) / (float) trackW));
            float rawScale = LeptonHudConfig.TAB_MIN_SCALE
                    + t * (LeptonHudConfig.TAB_MAX_SCALE - LeptonHudConfig.TAB_MIN_SCALE);
            int pct = Math.round(rawScale * 100.0f);
            if (shiftHeld) {
                pct = Math.round(pct / 5.0f) * 5;
            }
            cfg.tabListScale = LeptonHudConfig.clampTabScale(pct / 100.0f);
            effective = cfg.tabListScale;
            isAuto = false;
        }
        if (this.draggingTabSlider && leftReleased) {
            this.draggingTabSlider = false;
            cfg.save();
        }

        // Track background + active fill
        float norm = (effective - LeptonHudConfig.TAB_MIN_SCALE)
                / (LeptonHudConfig.TAB_MAX_SCALE - LeptonHudConfig.TAB_MIN_SCALE);
        norm = Math.max(0.0f, Math.min(1.0f, norm));
        int fillW = Math.round(norm * trackW);

        LeptonTheme.drawRoundedBox(ctx, trackX, trackY, trackW, trackH, 0xFF1E2430, 0xFF283040);
        if (fillW > 0) {
            int activeFill = isAuto ? 0x9938BDF8 : LeptonTheme.ACCENT_CYAN;
            ctx.fill(trackX + 1, trackY + 1, trackX + Math.min(trackW - 1, Math.max(2, fillW)), trackY + trackH - 1, activeFill);
        }

        // Thumb knob
        int knobSize = (this.draggingTabSlider || sliderHit) ? 10 : 8;
        int knobX = trackX + fillW - knobSize / 2;
        int knobY = trackY + trackH / 2 - knobSize / 2;
        int knobFill = (this.draggingTabSlider || sliderHit) ? 0xFFFFFFFF : (isAuto ? 0xFF94A3B8 : 0xFFE2E8F0);
        int knobBorder = (this.draggingTabSlider || sliderHit) ? LeptonTheme.ACCENT_CYAN : 0xFF0F172A;
        LeptonTheme.drawRoundedBox(ctx, knobX, knobY, knobSize, knobSize, knobFill, knobBorder);
    }

    private void syncInputKeyEdges(long handle) {
        this.wasBackspaceDown = GLFW.glfwGetKey(handle, GLFW.GLFW_KEY_BACKSPACE) == GLFW.GLFW_PRESS;
        this.wasEnterDown = GLFW.glfwGetKey(handle, GLFW.GLFW_KEY_ENTER) == GLFW.GLFW_PRESS
                || GLFW.glfwGetKey(handle, GLFW.GLFW_KEY_KP_ENTER) == GLFW.GLFW_PRESS;
        for (int i = 0; i < 10; i++) {
            this.wasDigitDown[i] = GLFW.glfwGetKey(handle, DIGIT_KEYS[i]) == GLFW.GLFW_PRESS;
            this.wasNumpadDown[i] = GLFW.glfwGetKey(handle, NUMPAD_KEYS[i]) == GLFW.GLFW_PRESS;
        }
    }

    private void pollTabInputKeys(long handle) {
        boolean backspaceDown = GLFW.glfwGetKey(handle, GLFW.GLFW_KEY_BACKSPACE) == GLFW.GLFW_PRESS;
        if (backspaceDown && !this.wasBackspaceDown && !this.tabInputBuffer.isEmpty()) {
            this.tabInputBuffer = this.tabInputBuffer.substring(0, this.tabInputBuffer.length() - 1);
        }
        this.wasBackspaceDown = backspaceDown;

        for (int i = 0; i < 10; i++) {
            boolean dDown = GLFW.glfwGetKey(handle, DIGIT_KEYS[i]) == GLFW.GLFW_PRESS;
            boolean nDown = GLFW.glfwGetKey(handle, NUMPAD_KEYS[i]) == GLFW.GLFW_PRESS;
            if ((dDown && !this.wasDigitDown[i]) || (nDown && !this.wasNumpadDown[i])) {
                if (this.tabInputBuffer.length() < 3) {
                    this.tabInputBuffer += (char) ('0' + i);
                }
            }
            this.wasDigitDown[i] = dDown;
            this.wasNumpadDown[i] = nDown;
        }

        boolean enterDown = GLFW.glfwGetKey(handle, GLFW.GLFW_KEY_ENTER) == GLFW.GLFW_PRESS
                || GLFW.glfwGetKey(handle, GLFW.GLFW_KEY_KP_ENTER) == GLFW.GLFW_PRESS;
        if (enterDown && !this.wasEnterDown) {
            commitTabInput(LeptonHudConfig.get());
        }
        this.wasEnterDown = enterDown;
    }

    private void commitTabInput(LeptonHudConfig cfg) {
        this.editingTabValue = false;
        String raw = this.tabInputBuffer.trim();
        this.tabInputBuffer = "";
        if (raw.isEmpty()) {
            return;
        }
        try {
            int parsed = Integer.parseInt(raw);
            if (parsed <= 0) {
                cfg.tabListScale = 0.0f;
            } else {
                cfg.tabListScale = LeptonHudConfig.clampTabScale(parsed / 100.0f);
            }
            cfg.save();
        } catch (NumberFormatException ignored) {
            // Keep existing value if unparseable.
        }
    }

    private boolean drawToolbarButton(
            DrawContext ctx,
            int x,
            int y,
            int w,
            int h,
            String label,
            boolean primary,
            int mouseX,
            int mouseY
    ) {
        boolean hovered = hit(x, y, w, h, mouseX, mouseY);
        int fill;
        int border;
        int fg;
        if (primary) {
            fill = hovered ? 0xFF7DD3FC : 0xFF38BDF8;
            border = hovered ? 0xFFBAE6FD : 0xFF0EA5E9;
            fg = 0xFF0A0E14;
        } else {
            fill = hovered ? 0xCC262E3E : 0xB31C222E;
            border = hovered ? LeptonTheme.HUD_ACCENT_BORDER : LeptonTheme.HUD_CARD_BORDER;
            fg = LeptonTheme.TEXT_PRIMARY;
        }
        LeptonTheme.drawModernCard(ctx, x, y, w, h, fill, border);
        int textY = y + (h - this.textRenderer.fontHeight) / 2 + 1;
        LeptonTheme.drawCenteredTextWithShadow(ctx, this.textRenderer, Text.literal(label), x + w / 2, textY, fg);
        return hovered;
    }

    private static boolean hit(int x, int y, int w, int h, int mx, int my) {
        return mx >= x && mx < x + w && my >= y && my < y + h;
    }
}
