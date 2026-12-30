package net.lepton.ui.hud;

import net.lepton.ui.LeptonTheme;
import net.lepton.ui.freelook.FreelookController;
import net.lepton.ui.hud.LeptonHudConfig.HudModule;
import net.lepton.ui.hud.LeptonHudConfig.ModuleConfig;
import net.minecraft.client.MinecraftClient;
import net.minecraft.client.gui.DrawContext;
import net.minecraft.client.gui.screen.Screen;
import net.minecraft.text.Text;
import org.lwjgl.glfw.GLFW;

/**
 * Compact Lunar/Dawn-inspired Right-Shift overlay menu exposing all 8 QoL HUD modules
 * (with per-module {@code BG} toggles), the Freelook perspective module, and a slim
 * Tab List Scale slider with click-to-type numeric entry.
 */
public final class LeptonHudScreen extends Screen {
    private static final int CARD_W = 276;
    private static final int CARD_H = 205;

    private static final int TILE_BG = 0xB80F141E;       // rgba(15, 20, 30, 0.72)
    private static final int TILE_BG_HOVER = 0xCC182030;
    private static final int TILE_BORDER = 0x14FFFFFF;   // rgba(255, 255, 255, 0.08)

    private static final HudModule[] HUD_GRID_MODULES = {
            HudModule.FPS,
            HudModule.SATURATION,
            HudModule.POTION_EFFECTS,
            HudModule.PING,
            HudModule.CPS,
            HudModule.COORDINATES,
            HudModule.KEYSTROKES,
            HudModule.ARMOR_STATUS
    };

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

        // Soft backdrop scrim leaving world & live modules crisp around the modal.
        ctx.fill(0, 0, this.width, this.height, 0x4D080B10);

        // Direct interactive drag & corner-scale layer behind/around the centered settings card.
        LeptonHudInteraction.renderAndInteract(ctx, mc, mouseX, mouseY, overCard || this.draggingTabSlider);

        // Isolate settings card + controls inside a clean identity matrix scope.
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
        int padX = 8;

        // Compact sleek card container
        LeptonTheme.drawModernCard(ctx, cx, cy, CARD_W, CARD_H, 0xE60D1119, TILE_BORDER);

        // Slim header bar with subtle RShift pill badge and thin divider
        ctx.fill(cx + 10, cy + 8, cx + 12, cy + 16, LeptonTheme.ACCENT_CYAN);
        LeptonTheme.drawText(
                ctx,
                this.textRenderer,
                Text.literal("LEPTON HUD"),
                cx + 16,
                cy + 8,
                LeptonTheme.TEXT_PRIMARY,
                false
        );
        int badgeW = 34;
        int badgeH = 12;
        int badgeX = cx + CARD_W - padX - badgeW;
        int badgeY = cy + 6;
        LeptonTheme.drawModernCard(ctx, badgeX, badgeY, badgeW, badgeH, 0xFF161D29, TILE_BORDER);
        LeptonTheme.drawCenteredText(
                ctx,
                this.textRenderer,
                Text.literal("RShift"),
                badgeX + badgeW / 2,
                badgeY + 2,
                LeptonTheme.TEXT_MUTED,
                false
        );
        ctx.fill(cx + padX, cy + 23, cx + CARD_W - padX, cy + 24, TILE_BORDER);

        // 2-column × 4-row compact HUD module grid
        LeptonHudConfig cfg = LeptonHudConfig.get();
        int colGap = 4;
        int rowGap = 3;
        int colW = (CARD_W - padX * 2 - colGap) / 2;
        int rowH = 21;
        int gridTopY = cy + 29;

        for (int i = 0; i < HUD_GRID_MODULES.length; i++) {
            HudModule mod = HUD_GRID_MODULES[i];
            ModuleConfig mcfg = cfg.module(mod);
            int col = i % 2;
            int row = i / 2;
            int rx = cx + padX + col * (colW + colGap);
            int ry = gridTopY + row * (rowH + rowGap);
            boolean hovered = hit(rx, ry, colW, rowH, mouseX, mouseY);

            int fill = hovered ? TILE_BG_HOVER : TILE_BG;
            int border = hovered ? LeptonTheme.HUD_ACCENT_BORDER : TILE_BORDER;
            LeptonTheme.drawModernCard(ctx, rx, ry, colW, rowH, fill, border);

            int labelColor = mcfg.enabled ? LeptonTheme.TEXT_PRIMARY : LeptonTheme.TEXT_MUTED;
            LeptonTheme.drawText(
                    ctx,
                    this.textRenderer,
                    Text.literal(mod.displayName),
                    rx + 6,
                    ry + (rowH - this.textRenderer.fontHeight) / 2 + 1,
                    labelColor,
                    false
            );

            // Sleek pill switch (18x9)
            int swW = 18;
            int swH = 9;
            int swX = rx + colW - swW - 5;
            int swY = ry + (rowH - swH) / 2;
            LeptonTheme.drawPillSwitch(ctx, swX, swY, swW, swH, mcfg.enabled);

            // Tiny BG chip right beside switch (16x11) — omitted for Saturation hunger-bar overlay
            boolean bgHover = false;
            if (mod != HudModule.SATURATION) {
                int bgW = 16;
                int bgH = 11;
                int bgX = swX - bgW - 3;
                int bgY = ry + (rowH - bgH) / 2;
                bgHover = hit(bgX, bgY, bgW, bgH, mouseX, mouseY);
                int bgFill = mcfg.showBackground ? 0xFF1A293B : (bgHover ? 0xCC1B2433 : 0xFF0E131B);
                int bgBorder = bgHover
                        ? LeptonTheme.ACCENT_CYAN
                        : (mcfg.showBackground ? 0x7338BDF8 : TILE_BORDER);
                int bgFg = mcfg.showBackground ? LeptonTheme.TEXT_PRIMARY : LeptonTheme.TEXT_DIM;
                LeptonTheme.drawModernCard(ctx, bgX, bgY, bgW, bgH, bgFill, bgBorder);
                LeptonTheme.drawCenteredText(
                        ctx,
                        this.textRenderer,
                        Text.literal("BG"),
                        bgX + bgW / 2,
                        bgY + 2,
                        bgFg,
                        false
                );
            }

            if (leftPressed && hovered) {
                if (bgHover) {
                    mcfg.showBackground = !mcfg.showBackground;
                } else {
                    mcfg.enabled = !mcfg.enabled;
                }
                cfg.save();
            }
        }

        // Full-width row 5: Freelook (Perspective) with bound key badge + pill switch
        int flY = gridTopY + 4 * (rowH + rowGap);
        int flW = CARD_W - padX * 2;
        int flX = cx + padX;
        boolean flHover = hit(flX, flY, flW, rowH, mouseX, mouseY);
        ModuleConfig flCfg = cfg.freelook;
        LeptonTheme.drawModernCard(
                ctx,
                flX,
                flY,
                flW,
                rowH,
                flHover ? TILE_BG_HOVER : TILE_BG,
                flHover ? LeptonTheme.HUD_ACCENT_BORDER : TILE_BORDER
        );
        LeptonTheme.drawText(
                ctx,
                this.textRenderer,
                Text.literal("Freelook"),
                flX + 6,
                flY + (rowH - this.textRenderer.fontHeight) / 2 + 1,
                flCfg.enabled ? LeptonTheme.TEXT_PRIMARY : LeptonTheme.TEXT_MUTED,
                false
        );
        String flSub = "Hold";
        int flSubX = flX + 54;
        LeptonTheme.drawText(
                ctx,
                this.textRenderer,
                Text.literal(flSub),
                flSubX,
                flY + (rowH - this.textRenderer.fontHeight) / 2 + 1,
                LeptonTheme.TEXT_DIM,
                false
        );
        String keyLabel = FreelookController.getBoundKeyLabel();
        int keyW = Math.max(24, this.textRenderer.getWidth(keyLabel) + 8);
        int keyH = 11;
        int keyX = flSubX + this.textRenderer.getWidth(flSub) + 5;
        int keyY = flY + (rowH - keyH) / 2;
        LeptonTheme.drawModernCard(ctx, keyX, keyY, keyW, keyH, 0xFF161D29, TILE_BORDER);
        LeptonTheme.drawCenteredText(
                ctx,
                this.textRenderer,
                Text.literal(keyLabel),
                keyX + keyW / 2,
                keyY + 2,
                flCfg.enabled ? LeptonTheme.ACCENT_CYAN : LeptonTheme.TEXT_MUTED,
                false
        );
        LeptonTheme.drawPillSwitch(ctx, flX + flW - 18 - 5, flY + (rowH - 9) / 2, 18, 9, flCfg.enabled);
        if (leftPressed && flHover) {
            flCfg.enabled = !flCfg.enabled;
            cfg.save();
        }

        // Slim single-line Tab List Scale bar (label + slider track + [Auto] + typeable [NN%])
        int tabY = flY + rowH + 4;
        int tabW = CARD_W - padX * 2;
        int tabX = cx + padX;
        int tabH = 24;
        renderTabScaleBar(ctx, mc, cfg, tabX, tabY, tabW, tabH, mouseX, mouseY, leftPressed, leftDown, leftReleased, shiftHeld);

        // Compact, crisp footer toolbar: [Reset]  [Done]
        int btnY = tabY + tabH + 5;
        int btnH = 18;
        int btnGap = 6;
        int resetW = (CARD_W - padX * 2 - btnGap) / 2;
        int resetX = cx + padX;
        int doneX = resetX + resetW + btnGap;
        int doneW = CARD_W - padX * 2 - resetW - btnGap;

        if (drawFooterButton(ctx, resetX, btnY, resetW, btnH, "Reset", false, mouseX, mouseY) && leftPressed) {
            this.draggingTabSlider = false;
            this.editingTabValue = false;
            this.tabInputBuffer = "";
            cfg.resetDefaults();
            return;
        }
        if (drawFooterButton(ctx, doneX, btnY, doneW, btnH, "Done", true, mouseX, mouseY) && leftPressed) {
            if (this.editingTabValue) {
                commitTabInput(cfg);
            }
            cfg.save();
            mc.setScreen(null);
        }
    }

    private void renderTabScaleBar(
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

        LeptonTheme.drawModernCard(ctx, x, y, w, h, TILE_BG, TILE_BORDER);

        // Left label
        LeptonTheme.drawText(
                ctx,
                this.textRenderer,
                Text.literal("Tab Scale"),
                x + 6,
                y + (h - this.textRenderer.fontHeight) / 2 + 1,
                LeptonTheme.TEXT_MUTED,
                false
        );

        // Right controls: [Auto] pill + editable [NN%] box
        int valBoxW = 32;
        int valBoxH = 13;
        int valBoxX = x + w - 5 - valBoxW;
        int valBoxY = y + (h - valBoxH) / 2;
        boolean valHover = hit(valBoxX, valBoxY, valBoxW, valBoxH, mouseX, mouseY);

        int autoW = 26;
        int autoH = 13;
        int autoX = valBoxX - 3 - autoW;
        int autoY = y + (h - autoH) / 2;
        boolean autoHover = hit(autoX, autoY, autoW, autoH, mouseX, mouseY);

        int autoFill = isAuto ? 0xFF142C3E : (autoHover ? 0xCC1E2636 : 0xFF0E131B);
        int autoBorder = (isAuto || autoHover) ? LeptonTheme.HUD_ACCENT_BORDER : TILE_BORDER;
        LeptonTheme.drawModernCard(ctx, autoX, autoY, autoW, autoH, autoFill, autoBorder);
        LeptonTheme.drawCenteredText(
                ctx,
                this.textRenderer,
                Text.literal("Auto"),
                autoX + autoW / 2,
                autoY + 3,
                isAuto ? LeptonTheme.ACCENT_CYAN : LeptonTheme.TEXT_DIM,
                false
        );

        int valFill = this.editingTabValue ? 0xFF0A1420 : (valHover ? 0xCC1E2636 : 0xFF0E131B);
        int valBorder = (this.editingTabValue || valHover) ? LeptonTheme.ACCENT_CYAN : TILE_BORDER;
        LeptonTheme.drawModernCard(ctx, valBoxX, valBoxY, valBoxW, valBoxH, valFill, valBorder);
        String boxText;
        if (this.editingTabValue) {
            boolean caret = ((System.currentTimeMillis() / 450L) & 1L) == 0L;
            boxText = this.tabInputBuffer + (caret ? "|" : "");
        } else {
            boxText = pctDisplay + "%";
        }
        LeptonTheme.drawCenteredText(
                ctx,
                this.textRenderer,
                Text.literal(boxText),
                valBoxX + valBoxW / 2,
                valBoxY + 3,
                this.editingTabValue ? LeptonTheme.TEXT_PRIMARY : LeptonTheme.ACCENT_CYAN,
                false
        );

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

        // Slim horizontal slider track between label and right controls
        int trackX = x + 56;
        int trackW = Math.max(40, autoX - 7 - trackX);
        int trackY = y + h / 2 - 2;
        int trackH = 4;
        boolean sliderHit = hit(trackX - 3, trackY - 6, trackW + 6, trackH + 12, mouseX, mouseY);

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

        float norm = (effective - LeptonHudConfig.TAB_MIN_SCALE)
                / (LeptonHudConfig.TAB_MAX_SCALE - LeptonHudConfig.TAB_MIN_SCALE);
        norm = Math.max(0.0f, Math.min(1.0f, norm));
        int fillW = Math.round(norm * trackW);

        LeptonTheme.drawRoundedBox(ctx, trackX, trackY, trackW, trackH, 0xFF1A2230, 0xFF283244);
        if (fillW > 0) {
            int activeFill = isAuto ? 0x9938BDF8 : LeptonTheme.ACCENT_CYAN;
            ctx.fill(trackX + 1, trackY + 1, trackX + Math.min(trackW - 1, Math.max(2, fillW)), trackY + trackH - 1, activeFill);
        }

        // Sleek crisp vertical slider thumb (no pixel-circle knob).
        int knobW = (this.draggingTabSlider || sliderHit) ? 5 : 4;
        int knobH = (this.draggingTabSlider || sliderHit) ? 10 : 8;
        int knobX = trackX + fillW - knobW / 2;
        int knobY = trackY + trackH / 2 - knobH / 2;
        int knobFill = (this.draggingTabSlider || sliderHit) ? 0xFFFFFFFF : (isAuto ? 0xFF94A3B8 : 0xFFE2E8F0);
        int knobBorder = (this.draggingTabSlider || sliderHit) ? LeptonTheme.ACCENT_CYAN : 0xFF0B111B;
        LeptonTheme.drawRoundedBox(ctx, knobX, knobY, knobW, knobH, knobFill, knobBorder);
    }

    private boolean drawFooterButton(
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
            fill = hovered ? 0xFF0EA5E9 : 0xFF0284C7;
            border = hovered ? 0xFF7DD3FC : 0xFF38BDF8;
            fg = 0xFFFFFFFF;
        } else {
            fill = hovered ? 0xCC222B3B : TILE_BG;
            border = hovered ? LeptonTheme.HUD_ACCENT_BORDER : TILE_BORDER;
            fg = hovered ? LeptonTheme.TEXT_PRIMARY : LeptonTheme.TEXT_MUTED;
        }
        LeptonTheme.drawModernCard(ctx, x, y, w, h, fill, border);
        int textY = y + (h - this.textRenderer.fontHeight) / 2 + 1;
        LeptonTheme.drawCenteredText(ctx, this.textRenderer, Text.literal(label), x + w / 2, textY, fg, false);
        return hovered;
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

    private static boolean hit(int x, int y, int w, int h, int mx, int my) {
        return mx >= x && mx < x + w && my >= y && my < y + h;
    }
}
