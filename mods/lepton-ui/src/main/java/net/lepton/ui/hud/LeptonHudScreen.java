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
 * Minimal, zero-bloat Right-Shift overlay menu for toggling Lepton QoL HUD modules.
 * Users can drag and corner-scale modules directly behind the card (or in Chat / Pause /
 * Inventory) without needing a separate {@code Edit HUD} mode.
 */
public final class LeptonHudScreen extends Screen {
    private static final int CARD_W = 248;
    private static final int CARD_H = 204;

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

        // Compact sleek dark-mode settings card.
        LeptonTheme.drawModernCard(ctx, cx, cy, CARD_W, CARD_H, 0xDE0F131B, LeptonTheme.HUD_CARD_BORDER);

        // Header
        ctx.fill(cx + 14, cy + 14, cx + 17, cy + 24, LeptonTheme.ACCENT_CYAN);
        LeptonTheme.drawTextWithShadow(
                ctx,
                this.textRenderer,
                Text.literal("LEPTON HUD"),
                cx + 22,
                cy + 15,
                LeptonTheme.TEXT_PRIMARY
        );
        LeptonTheme.drawTextWithShadow(
                ctx,
                this.textRenderer,
                Text.literal("RShift"),
                cx + CARD_W - 14 - this.textRenderer.getWidth("RShift"),
                cy + 15,
                LeptonTheme.TEXT_DIM
        );
        ctx.fill(cx + 12, cy + 31, cx + CARD_W - 12, cy + 32, 0x1AFFFFFF);

        // 4 clean QoL module toggle rows
        LeptonHudConfig cfg = LeptonHudConfig.get();
        HudModule[] modules = HudModule.values();
        int rowStartY = cy + 39;
        int rowH = 26;
        int rowGap = 4;

        for (int i = 0; i < modules.length; i++) {
            HudModule mod = modules[i];
            ModuleConfig mcCfg = cfg.module(mod);
            int rx = cx + 12;
            int ry = rowStartY + i * (rowH + rowGap);
            int rw = CARD_W - 24;
            boolean hovered = hit(rx, ry, rw, rowH, mouseX, mouseY);

            int fill = hovered ? 0xCC1C222E : 0x8010141C;
            int border = hovered ? LeptonTheme.HUD_ACCENT_BORDER : LeptonTheme.HUD_CARD_BORDER;
            LeptonTheme.drawModernCard(ctx, rx, ry, rw, rowH, fill, border);

            int labelColor = mcCfg.enabled ? LeptonTheme.TEXT_PRIMARY : LeptonTheme.TEXT_MUTED;
            LeptonTheme.drawTextWithShadow(
                    ctx,
                    this.textRenderer,
                    Text.literal(mod.displayName),
                    rx + 10,
                    ry + 9,
                    labelColor
            );

            // Compact ON / OFF pill
            int pillW = 34;
            int pillH = 14;
            int pillX = rx + rw - pillW - 8;
            int pillY = ry + (rowH - pillH) / 2;
            int pillFill = mcCfg.enabled ? 0xFF142C3E : 0xFF1E222B;
            int pillBorder = mcCfg.enabled ? LeptonTheme.HUD_ACCENT_BORDER : LeptonTheme.HUD_CARD_BORDER;
            int pillFg = mcCfg.enabled ? LeptonTheme.ACCENT_CYAN : LeptonTheme.TEXT_DIM;
            LeptonTheme.drawModernCard(ctx, pillX, pillY, pillW, pillH, pillFill, pillBorder);
            LeptonTheme.drawCenteredTextWithShadow(
                    ctx,
                    this.textRenderer,
                    Text.literal(mcCfg.enabled ? "ON" : "OFF"),
                    pillX + pillW / 2,
                    pillY + 3,
                    pillFg
            );

            if (leftPressed && hovered) {
                mcCfg.enabled = !mcCfg.enabled;
                cfg.save();
            }
        }

        // Subtle inline drag/scale hint
        LeptonTheme.drawCenteredTextWithShadow(
                ctx,
                this.textRenderer,
                Text.literal("Drag boxes or corners directly to move/scale"),
                cx + CARD_W / 2,
                cy + CARD_H - 46,
                LeptonTheme.TEXT_DIM
        );

        // Action row: [Reset] [Done]
        int btnY = cy + CARD_H - 32;
        int btnH = 22;
        int gap = 8;
        int btnW = (CARD_W - 24 - gap) / 2;
        int resetX = cx + 12;
        int doneX = resetX + btnW + gap;

        if (drawActionButton(ctx, resetX, btnY, btnW, btnH, "Reset", false, mouseX, mouseY) && leftPressed) {
            cfg.resetPositions();
            return;
        }
        if (drawActionButton(ctx, doneX, btnY, CARD_W - 24 - btnW - gap, btnH, "Done", true, mouseX, mouseY) && leftPressed) {
            cfg.save();
            mc.setScreen(null);
        }
    }

    private boolean drawActionButton(
            DrawContext ctx,
            int x,
            int y,
            int w,
            int h,
            String label,
            boolean accent,
            int mouseX,
            int mouseY
    ) {
        boolean hovered = hit(x, y, w, h, mouseX, mouseY);
        int fill;
        int border;
        int fg;
        if (accent) {
            fill = hovered ? 0xFF7DD3FC : LeptonTheme.ACCENT_CYAN;
            border = LeptonTheme.ACCENT_CYAN;
            fg = 0xFF0A0E14;
        } else {
            fill = hovered ? 0xCC262E3E : 0x991C222E;
            border = hovered ? LeptonTheme.HUD_ACCENT_BORDER : LeptonTheme.HUD_CARD_BORDER;
            fg = LeptonTheme.TEXT_PRIMARY;
        }
        LeptonTheme.drawModernCard(ctx, x, y, w, h, fill, border);
        int ty = y + (h - this.textRenderer.fontHeight) / 2 + 1;
        LeptonTheme.drawCenteredTextWithShadow(ctx, this.textRenderer, Text.literal(label), x + w / 2, ty, fg);
        return hovered;
    }

    private static boolean hit(int x, int y, int w, int h, int mx, int my) {
        return mx >= x && mx < x + w && my >= y && my < y + h;
    }
}
