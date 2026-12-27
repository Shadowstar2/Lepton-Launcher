package net.lepton.ui.hud;

import net.lepton.ui.LeptonTheme;
import net.lepton.ui.hud.LeptonHudConfig.HudModule;
import net.lepton.ui.hud.LeptonHudConfig.ModuleConfig;
import net.lepton.ui.hud.LeptonHudRenderer.Bounds;
import net.minecraft.client.MinecraftClient;
import net.minecraft.client.gui.DrawContext;
import net.minecraft.client.gui.screen.Screen;
import net.minecraft.text.Text;
import org.lwjgl.glfw.GLFW;

import java.util.Collections;
import java.util.List;

/**
 * Minimal, zero-bloat Right-Shift overlay menu and drag-to-position HUD editor.
 *
 * Uses edge-triggered GLFW polling instead of subclassing {@code ButtonWidget} or
 * hooking {@code mouseClicked}/{@code keyPressed}, keeping full binary compatibility
 * across Minecraft 1.21.4 through 1.21.11+.
 */
public final class LeptonHudScreen extends Screen {
    private static final int CARD_W = 264;
    private static final int CARD_H = 198;

    private boolean editMode = false;
    private boolean wasLeftDown = true;
    private boolean wasRightShiftDown = true;
    private boolean wasEscDown = true;

    private HudModule dragging = null;
    private int dragOffsetX = 0;
    private int dragOffsetY = 0;
    private List<Bounds> lastBounds = Collections.emptyList();

    public LeptonHudScreen() {
        super(Text.literal("Lepton HUD"));
    }

    @Override
    public boolean shouldPause() {
        return false;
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

        boolean rshiftDown = GLFW.glfwGetKey(handle, GLFW.GLFW_KEY_RIGHT_SHIFT) == GLFW.GLFW_PRESS;
        boolean rshiftPressed = rshiftDown && !this.wasRightShiftDown;
        this.wasRightShiftDown = rshiftDown;

        boolean escDown = GLFW.glfwGetKey(handle, GLFW.GLFW_KEY_ESCAPE) == GLFW.GLFW_PRESS;
        boolean escPressed = escDown && !this.wasEscDown;
        this.wasEscDown = escDown;

        if (rshiftPressed || escPressed) {
            LeptonHudConfig.get().save();
            if (this.editMode && escPressed) {
                this.editMode = false;
                this.dragging = null;
                return;
            }
            mc.setScreen(null);
            return;
        }

        if (this.editMode) {
            renderEditMode(ctx, mc, mouseX, mouseY, leftDown, leftPressed, leftReleased);
        } else {
            renderMenuCard(ctx, mc, mouseX, mouseY, leftPressed);
        }
    }

    private void renderMenuCard(
            DrawContext ctx,
            MinecraftClient mc,
            int mouseX,
            int mouseY,
            boolean leftPressed
    ) {
        // Subtle live HUD behind the dimmed card so users see toggles take effect immediately.
        LeptonHudRenderer.renderAll(ctx, mc, false);
        ctx.fill(0, 0, this.width, this.height, 0x800A0D12);

        int cx = (this.width - CARD_W) / 2;
        int cy = (this.height - CARD_H) / 2;
        LeptonTheme.drawRoundedBox(ctx, cx, cy, CARD_W, CARD_H, LeptonTheme.BG_SURFACE, LeptonTheme.BORDER_SUBTLE);

        // Header
        ctx.fill(cx + 14, cy + 15, cx + 17, cy + 25, LeptonTheme.ACCENT_CYAN);
        LeptonTheme.drawTextWithShadow(
                ctx,
                this.textRenderer,
                Text.literal("LEPTON HUD"),
                cx + 22,
                cy + 16,
                LeptonTheme.TEXT_PRIMARY
        );
        LeptonTheme.drawTextWithShadow(
                ctx,
                this.textRenderer,
                Text.literal("RShift"),
                cx + CARD_W - 14 - this.textRenderer.getWidth("RShift"),
                cy + 16,
                LeptonTheme.TEXT_DIM
        );
        ctx.fill(cx + 12, cy + 33, cx + CARD_W - 12, cy + 34, LeptonTheme.BORDER_SUBTLE);

        // 4 clean QoL module toggle rows
        LeptonHudConfig cfg = LeptonHudConfig.get();
        HudModule[] modules = HudModule.values();
        int rowStartY = cy + 42;
        int rowH = 26;
        int rowGap = 4;

        for (int i = 0; i < modules.length; i++) {
            HudModule mod = modules[i];
            ModuleConfig mcCfg = cfg.module(mod);
            int rx = cx + 12;
            int ry = rowStartY + i * (rowH + rowGap);
            int rw = CARD_W - 24;
            boolean hovered = hit(rx, ry, rw, rowH, mouseX, mouseY);

            int fill = hovered ? LeptonTheme.BG_SURFACE_HOVER : 0xB310131A;
            int border = hovered ? LeptonTheme.BORDER_ACCENT : LeptonTheme.BORDER_SUBTLE;
            LeptonTheme.drawRoundedBox(ctx, rx, ry, rw, rowH, fill, border);

            int labelColor = mcCfg.enabled ? LeptonTheme.TEXT_PRIMARY : LeptonTheme.TEXT_MUTED;
            LeptonTheme.drawTextWithShadow(
                    ctx,
                    this.textRenderer,
                    Text.literal(mod.displayName),
                    rx + 10,
                    ry + 9,
                    labelColor
            );

            // Compact ON / OFF pill indicator
            int pillW = 34;
            int pillH = 14;
            int pillX = rx + rw - pillW - 8;
            int pillY = ry + (rowH - pillH) / 2;
            int pillFill = mcCfg.enabled ? 0xFF142C3E : 0xFF1E222B;
            int pillBorder = mcCfg.enabled ? LeptonTheme.BORDER_ACCENT : LeptonTheme.BORDER_SUBTLE;
            int pillFg = mcCfg.enabled ? LeptonTheme.ACCENT_CYAN : LeptonTheme.TEXT_DIM;
            LeptonTheme.drawRoundedBox(ctx, pillX, pillY, pillW, pillH, pillFill, pillBorder);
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

        // Action row: [Edit HUD] [Reset] [Done]
        int btnY = cy + CARD_H - 34;
        int btnH = 22;
        int editX = cx + 12;
        int editW = 92;
        int resetX = editX + editW + 6;
        int resetW = 66;
        int doneX = resetX + resetW + 6;
        int doneW = cx + CARD_W - 12 - doneX;

        if (drawActionButton(ctx, editX, btnY, editW, btnH, "Edit HUD", true, mouseX, mouseY) && leftPressed) {
            this.editMode = true;
            this.dragging = null;
            return;
        }
        if (drawActionButton(ctx, resetX, btnY, resetW, btnH, "Reset", false, mouseX, mouseY) && leftPressed) {
            cfg.resetPositions();
            return;
        }
        if (drawActionButton(ctx, doneX, btnY, doneW, btnH, "Done", false, mouseX, mouseY) && leftPressed) {
            cfg.save();
            mc.setScreen(null);
        }
    }

    private void renderEditMode(
            DrawContext ctx,
            MinecraftClient mc,
            int mouseX,
            int mouseY,
            boolean leftDown,
            boolean leftPressed,
            boolean leftReleased
    ) {
        ctx.fill(0, 0, this.width, this.height, 0x4D0A0D12);

        // Top compact toolbar
        int barW = 248;
        int barH = 26;
        int barX = (this.width - barW) / 2;
        int barY = 10;
        LeptonTheme.drawRoundedBox(ctx, barX, barY, barW, barH, LeptonTheme.BG_SURFACE, LeptonTheme.BORDER_SUBTLE);
        LeptonTheme.drawTextWithShadow(
                ctx,
                this.textRenderer,
                Text.literal("Drag modules to move"),
                barX + 10,
                barY + 9,
                LeptonTheme.TEXT_MUTED
        );
        boolean clickReset = drawActionButton(ctx, barX + barW - 110, barY + 4, 50, 18, "Reset", false, mouseX, mouseY) && leftPressed;
        boolean clickDone = drawActionButton(ctx, barX + barW - 55, barY + 4, 48, 18, "Done", true, mouseX, mouseY) && leftPressed;

        LeptonHudConfig cfg = LeptonHudConfig.get();
        if (clickReset) {
            cfg.resetPositions();
            this.dragging = null;
        } else if (clickDone) {
            cfg.save();
            this.editMode = false;
            this.dragging = null;
            return;
        }

        // Handle drag start / move / release
        if (leftPressed && this.dragging == null && !hit(barX, barY, barW, barH, mouseX, mouseY)) {
            for (int i = this.lastBounds.size() - 1; i >= 0; i--) {
                Bounds b = this.lastBounds.get(i);
                if (b.contains(mouseX, mouseY)) {
                    this.dragging = b.module();
                    this.dragOffsetX = mouseX - b.x();
                    this.dragOffsetY = mouseY - b.y();
                    break;
                }
            }
        }
        if (this.dragging != null && leftDown) {
            ModuleConfig mcfg = cfg.module(this.dragging);
            mcfg.x = Math.max(2, Math.min(mouseX - this.dragOffsetX, Math.max(2, this.width - 24)));
            mcfg.y = Math.max(2, Math.min(mouseY - this.dragOffsetY, Math.max(2, this.height - 16)));
        }
        if (this.dragging != null && leftReleased) {
            cfg.save();
            this.dragging = null;
        }

        this.lastBounds = LeptonHudRenderer.renderAll(ctx, mc, true);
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
            fill = hovered ? LeptonTheme.BG_SURFACE_HOVER : 0xCC1E222B;
            border = hovered ? LeptonTheme.BORDER_ACCENT : LeptonTheme.BORDER_SUBTLE;
            fg = LeptonTheme.TEXT_PRIMARY;
        }
        LeptonTheme.drawRoundedBox(ctx, x, y, w, h, fill, border);
        int ty = y + (h - this.textRenderer.fontHeight) / 2 + 1;
        LeptonTheme.drawCenteredTextWithShadow(ctx, this.textRenderer, Text.literal(label), x + w / 2, ty, fg);
        return hovered;
    }

    private static boolean hit(int x, int y, int w, int h, int mx, int my) {
        return mx >= x && mx < x + w && my >= y && my < y + h;
    }
}
