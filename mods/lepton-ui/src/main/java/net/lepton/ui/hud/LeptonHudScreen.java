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
    private static final int CARD_W = 308;
    private static final int CARD_H = 240;
    private static final float[] TAB_SCALE_PRESETS = {0.0f, 1.0f, 0.85f, 0.70f, 0.60f, 0.50f};

    private boolean wasLeftDown = true;
    private boolean wasRightShiftDown = true;
    private boolean wasEscDown = true;

    public LeptonHudScreen() {
        super(Text.literal("Lepton HUD"));
    }

    @Override
    public boolean shouldPause() {
        return false;
    }

    @Override
    public void removed() {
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
        this.wasLeftDown = leftDown;

        boolean rshiftDown = GLFW.glfwGetKey(handle, GLFW.GLFW_KEY_RIGHT_SHIFT) == GLFW.GLFW_PRESS;
        boolean rshiftPressed = rshiftDown && !this.wasRightShiftDown;
        this.wasRightShiftDown = rshiftDown;

        boolean escDown = GLFW.glfwGetKey(handle, GLFW.GLFW_KEY_ESCAPE) == GLFW.GLFW_PRESS;
        boolean escPressed = escDown && !this.wasEscDown;
        this.wasEscDown = escDown;

        if (rshiftPressed || escPressed) {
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
        LeptonHudInteraction.renderAndInteract(ctx, mc, mouseX, mouseY, overCard);

        // Isolate settings card + buttons inside a clean identity matrix scope.
        boolean pushed = LeptonTheme.pushScaled(ctx, 0.0f, 0.0f, 1.0f);
        try {
            renderSettingsCard(ctx, mc, cx, cy, mouseX, mouseY, leftPressed);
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
            boolean leftPressed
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

            // Crisp ON / OFF pill
            int pillW = 30;
            int pillH = 14;
            int pillX = rx + colW - pillW - 7;
            int pillY = ry + (rowH - pillH) / 2;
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
                mcfg.enabled = !mcfg.enabled;
                cfg.save();
            }
        }

        // Compact Tab List Scale cycle row
        int tabRowY = gridTopY + 4 * (rowH + rowGap) + 2;
        int tabRowW = CARD_W - padX * 2;
        int tabRowX = cx + padX;
        boolean tabHover = hit(tabRowX, tabRowY, tabRowW, 22, mouseX, mouseY);
        int tabFill = tabHover ? 0xCC1C222E : 0x8C10141C;
        int tabBorder = tabHover ? LeptonTheme.HUD_ACCENT_BORDER : LeptonTheme.HUD_CARD_BORDER;
        LeptonTheme.drawModernCard(ctx, tabRowX, tabRowY, tabRowW, 22, tabFill, tabBorder);
        LeptonTheme.drawTextWithShadow(
                ctx,
                this.textRenderer,
                Text.literal("Tab List Scale"),
                tabRowX + 9,
                tabRowY + (22 - this.textRenderer.fontHeight) / 2 + 1,
                LeptonTheme.TEXT_PRIMARY
        );
        String tabVal = cfg.tabListScale <= 0.0f
                ? String.format("Auto (%d%%)", Math.round(cfg.effectiveTabScale(mc.getWindow().getScaleFactor()) * 100.0f))
                : String.format("%d%%", Math.round(cfg.tabListScale * 100.0f));
        LeptonTheme.drawTextWithShadow(
                ctx,
                this.textRenderer,
                Text.literal(tabVal),
                tabRowX + tabRowW - 9 - this.textRenderer.getWidth(tabVal),
                tabRowY + (22 - this.textRenderer.fontHeight) / 2 + 1,
                LeptonTheme.ACCENT_CYAN
        );
        if (leftPressed && tabHover) {
            int nextIdx = 0;
            for (int i = 0; i < TAB_SCALE_PRESETS.length; i++) {
                if (Math.abs(TAB_SCALE_PRESETS[i] - cfg.tabListScale) < 0.02f) {
                    nextIdx = (i + 1) % TAB_SCALE_PRESETS.length;
                    break;
                }
            }
            cfg.tabListScale = TAB_SCALE_PRESETS[nextIdx];
            cfg.save();
        }

        // Subtle inline helper text (clarifies Reset restores FPS-only defaults)
        LeptonTheme.drawCenteredTextWithShadow(
                ctx,
                this.textRenderer,
                Text.literal("Drag modules or corners directly  \u2022  Reset = FPS only"),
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
            cfg.resetDefaults();
            return;
        }
        if (drawToolbarButton(ctx, doneX, btnY, doneW, btnH, "Done", true, mouseX, mouseY) && leftPressed) {
            cfg.save();
            mc.setScreen(null);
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
