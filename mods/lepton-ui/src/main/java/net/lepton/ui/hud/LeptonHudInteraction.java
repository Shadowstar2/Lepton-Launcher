package net.lepton.ui.hud;

import net.lepton.ui.LeptonTheme;
import net.lepton.ui.hud.LeptonHudConfig.HudModule;
import net.lepton.ui.hud.LeptonHudConfig.ModuleConfig;
import net.lepton.ui.hud.LeptonHudRenderer.Bounds;
import net.minecraft.client.MinecraftClient;
import net.minecraft.client.font.TextRenderer;
import net.minecraft.client.gui.DrawContext;
import net.minecraft.text.Text;
import org.lwjgl.glfw.GLFW;

import java.util.Collections;
import java.util.List;
import java.util.Locale;

/**
 * Direct drag-to-move and diagonal corner-to-scale controller shared across
 * {@link LeptonHudScreen} and unlocked-cursor screens (Chat, Pause, Inventory).
 */
public final class LeptonHudInteraction {
    private static final int CORNER_HIT_HALF = 5; // ~10×10 px generous corner grab zone
    private static final int SNAP_THRESHOLD = 4;

    private enum Corner {
        TOP_LEFT,
        TOP_RIGHT,
        BOTTOM_LEFT,
        BOTTOM_RIGHT
    }

    private static boolean wasLeftDown = false;
    private static HudModule activeModule = null;
    private static Corner resizingCorner = null;

    // Move drag state
    private static int dragOffsetX = 0;
    private static int dragOffsetY = 0;

    // Diagonal resize drag state (opposite corner stays anchored)
    private static float anchorX = 0.0f;
    private static float anchorY = 0.0f;
    private static float startScale = 1.0f;
    private static float startDist = 1.0f;
    private static int baseW = 1;
    private static int baseH = 1;

    private static List<Bounds> lastBounds = Collections.emptyList();

    private LeptonHudInteraction() {}

    /**
     * Renders HUD modules and processes direct hover, move, and corner-scale interactions.
     *
     * @param blockStartHit if true (e.g., cursor is over the centered Right-Shift card),
     *                      prevents starting a new drag while still drawing modules cleanly.
     */
    public static void renderAndInteract(
            DrawContext ctx,
            MinecraftClient mc,
            int mouseX,
            int mouseY,
            boolean blockStartHit
    ) {
        if (mc == null || mc.getWindow() == null || mc.textRenderer == null) {
            return;
        }
        long handle = mc.getWindow().getHandle();
        boolean leftDown = GLFW.glfwGetMouseButton(handle, GLFW.GLFW_MOUSE_BUTTON_LEFT) == GLFW.GLFW_PRESS;
        boolean leftPressed = leftDown && !wasLeftDown;
        boolean leftReleased = !leftDown && wasLeftDown;
        wasLeftDown = leftDown;

        boolean shiftHeld = GLFW.glfwGetKey(handle, GLFW.GLFW_KEY_LEFT_SHIFT) == GLFW.GLFW_PRESS
                || GLFW.glfwGetKey(handle, GLFW.GLFW_KEY_RIGHT_SHIFT) == GLFW.GLFW_PRESS;

        int sw = mc.getWindow().getScaledWidth();
        int sh = mc.getWindow().getScaledHeight();
        LeptonHudConfig cfg = LeptonHudConfig.get();

        // Update active move or corner-scale drag before rendering so the module tracks seamlessly.
        boolean snapV = false;
        boolean snapH = false;
        if (activeModule != null && leftDown) {
            ModuleConfig mcfg = cfg.module(activeModule);
            if (resizingCorner != null) {
                float curDist = (float) Math.hypot(mouseX - anchorX, mouseY - anchorY);
                float ratio = curDist / Math.max(8.0f, startDist);
                float nextScale = LeptonHudConfig.clampScale(startScale * ratio);
                if (shiftHeld) {
                    nextScale = Math.round(nextScale / 0.05f) * 0.05f;
                    nextScale = LeptonHudConfig.clampScale(nextScale);
                }
                mcfg.scale = nextScale;

                int newW = Math.round(baseW * nextScale);
                int newH = Math.round(baseH * nextScale);
                switch (resizingCorner) {
                    case TOP_LEFT -> {
                        mcfg.x = LeptonHudRenderer.clampX(Math.round(anchorX - newW), newW, sw);
                        mcfg.y = LeptonHudRenderer.clampY(Math.round(anchorY - newH), newH, sh);
                    }
                    case TOP_RIGHT -> {
                        mcfg.x = LeptonHudRenderer.clampX(Math.round(anchorX), newW, sw);
                        mcfg.y = LeptonHudRenderer.clampY(Math.round(anchorY - newH), newH, sh);
                    }
                    case BOTTOM_LEFT -> {
                        mcfg.x = LeptonHudRenderer.clampX(Math.round(anchorX - newW), newW, sw);
                        mcfg.y = LeptonHudRenderer.clampY(Math.round(anchorY), newH, sh);
                    }
                    case BOTTOM_RIGHT -> {
                        mcfg.x = LeptonHudRenderer.clampX(Math.round(anchorX), newW, sw);
                        mcfg.y = LeptonHudRenderer.clampY(Math.round(anchorY), newH, sh);
                    }
                }
            } else {
                // Moving module body with subtle center snap guides.
                Bounds activeBounds = findBounds(activeModule);
                int bw = activeBounds != null ? activeBounds.width() : 40;
                int bh = activeBounds != null ? activeBounds.height() : 20;
                int nx = mouseX - dragOffsetX;
                int ny = mouseY - dragOffsetY;

                int centerX = sw / 2;
                int centerY = sh / 2;
                if (Math.abs((nx + bw / 2) - centerX) <= SNAP_THRESHOLD) {
                    nx = centerX - bw / 2;
                    snapV = true;
                }
                if (Math.abs((ny + bh / 2) - centerY) <= SNAP_THRESHOLD) {
                    ny = centerY - bh / 2;
                    snapH = true;
                }
                mcfg.x = LeptonHudRenderer.clampX(nx, bw, sw);
                mcfg.y = LeptonHudRenderer.clampY(ny, bh, sh);
            }
        }

        if (activeModule != null && leftReleased) {
            cfg.save();
            activeModule = null;
            resizingCorner = null;
        }

        // Start a new drag/resize on rising edge if cursor hits a corner or module body.
        if (leftPressed && activeModule == null && !blockStartHit) {
            for (int i = lastBounds.size() - 1; i >= 0; i--) {
                Bounds b = lastBounds.get(i);
                if (b.width() <= 0 || b.height() <= 0) continue;
                Corner hitCorner = hitTestCorner(b, mouseX, mouseY);
                if (hitCorner != null) {
                    activeModule = b.module();
                    resizingCorner = hitCorner;
                    startScale = b.scale();
                    baseW = b.baseWidth();
                    baseH = b.baseHeight();
                    anchorX = (hitCorner == Corner.TOP_LEFT || hitCorner == Corner.BOTTOM_LEFT)
                            ? (b.x() + b.width())
                            : b.x();
                    anchorY = (hitCorner == Corner.TOP_LEFT || hitCorner == Corner.TOP_RIGHT)
                            ? (b.y() + b.height())
                            : b.y();
                    startDist = Math.max(8.0f, (float) Math.hypot(mouseX - anchorX, mouseY - anchorY));
                    break;
                } else if (b.contains(mouseX, mouseY)) {
                    activeModule = b.module();
                    resizingCorner = null;
                    dragOffsetX = mouseX - b.x();
                    dragOffsetY = mouseY - b.y();
                    break;
                }
            }
        }

        // Determine single highlighted module (active drag takes priority over hover).
        HudModule hovered = null;
        if (!blockStartHit && activeModule == null) {
            for (int i = lastBounds.size() - 1; i >= 0; i--) {
                Bounds b = lastBounds.get(i);
                if (b.width() <= 0 || b.height() <= 0) continue;
                if (hitTestCorner(b, mouseX, mouseY) != null || b.contains(mouseX, mouseY)) {
                    hovered = b.module();
                    break;
                }
            }
        }
        HudModule highlight = activeModule != null ? activeModule : hovered;

        // Draw subtle center snap lines while actively dragging near screen center.
        if (snapV) {
            ctx.fill(sw / 2, 0, sw / 2 + 1, sh, LeptonTheme.HUD_SNAP_LINE);
        }
        if (snapH) {
            ctx.fill(0, sh / 2, sw, sh / 2 + 1, LeptonTheme.HUD_SNAP_LINE);
        }

        // Render modules with highlight border strictly on the single hovered/active module.
        lastBounds = LeptonHudRenderer.renderAll(ctx, mc, true, highlight);

        // Draw crisp L-bracket corner handles, floating label pill, and live scale badge on the active module.
        if (highlight != null) {
            Bounds b = findBounds(highlight);
            if (b != null && b.width() > 0 && b.height() > 0) {
                TextRenderer tr = mc.textRenderer;
                drawCornerHandles(ctx, b.x(), b.y(), b.width(), b.height(), resizingCorner);
                drawLabelPill(ctx, tr, b.x(), b.y(), highlight.displayName);
                if (activeModule == highlight && resizingCorner != null) {
                    String badge = String.format(Locale.ROOT, "%.2f\u00D7", b.scale());
                    drawScaleBadge(ctx, tr, b.x() + b.width() + 6, b.y() + b.height() - 12, sw, sh, badge);
                }
            }
        }
    }

    /** Clears transient drag state when closing screens or hiding the cursor. */
    public static void resetTransientState() {
        activeModule = null;
        resizingCorner = null;
        wasLeftDown = false;
    }

    private static Bounds findBounds(HudModule mod) {
        for (Bounds b : lastBounds) {
            if (b.module() == mod) return b;
        }
        return null;
    }

    private static Corner hitTestCorner(Bounds b, int mx, int my) {
        int x1 = b.x();
        int y1 = b.y();
        int x2 = b.x() + b.width();
        int y2 = b.y() + b.height();
        if (near(mx, x1) && near(my, y1)) return Corner.TOP_LEFT;
        if (near(mx, x2) && near(my, y1)) return Corner.TOP_RIGHT;
        if (near(mx, x1) && near(my, y2)) return Corner.BOTTOM_LEFT;
        if (near(mx, x2) && near(my, y2)) return Corner.BOTTOM_RIGHT;
        return null;
    }

    private static boolean near(int a, int b) {
        return Math.abs(a - b) <= CORNER_HIT_HALF;
    }

    private static void drawCornerHandles(DrawContext ctx, int x, int y, int w, int h, Corner active) {
        int len = 5;
        int x2 = x + w;
        int y2 = y + h;
        int cIdle = 0xCC38BDF8;
        int cActive = 0xFFFFFFFF;

        // Top-left L-bracket
        int cTL = active == Corner.TOP_LEFT ? cActive : cIdle;
        ctx.fill(x - 1, y - 1, x + len, y + 1, cTL);
        ctx.fill(x - 1, y - 1, x + 1, y + len, cTL);

        // Top-right L-bracket
        int cTR = active == Corner.TOP_RIGHT ? cActive : cIdle;
        ctx.fill(x2 - len, y - 1, x2 + 1, y + 1, cTR);
        ctx.fill(x2 - 1, y - 1, x2 + 1, y + len, cTR);

        // Bottom-left L-bracket
        int cBL = active == Corner.BOTTOM_LEFT ? cActive : cIdle;
        ctx.fill(x - 1, y2 - 1, x + len, y2 + 1, cBL);
        ctx.fill(x - 1, y2 - len, x + 1, y2 + 1, cBL);

        // Bottom-right L-bracket
        int cBR = active == Corner.BOTTOM_RIGHT ? cActive : cIdle;
        ctx.fill(x2 - len, y2 - 1, x2 + 1, y2 + 1, cBR);
        ctx.fill(x2 - 1, y2 - len, x2 + 1, y2 + 1, cBR);
    }

    private static void drawLabelPill(DrawContext ctx, TextRenderer tr, int x, int y, String label) {
        int pw = tr.getWidth(label) + 10;
        int ph = 13;
        int py = y - ph - 4 >= 2 ? (y - ph - 4) : (y + 2);
        LeptonTheme.drawModernCard(ctx, x, py, pw, ph, 0xCC0C1018, LeptonTheme.HUD_ACCENT_BORDER);
        LeptonTheme.drawTextWithShadow(ctx, tr, Text.literal(label), x + 5, py + 3, LeptonTheme.ACCENT_CYAN);
    }

    private static void drawScaleBadge(
            DrawContext ctx,
            TextRenderer tr,
            int x,
            int y,
            int sw,
            int sh,
            String text
    ) {
        int bw = tr.getWidth(text) + 10;
        int bh = 14;
        int bx = Math.max(2, Math.min(x, sw - bw - 2));
        int by = Math.max(2, Math.min(y, sh - bh - 2));
        LeptonTheme.drawModernCard(ctx, bx, by, bw, bh, 0xE60C1018, LeptonTheme.ACCENT_CYAN);
        LeptonTheme.drawTextWithShadow(ctx, tr, Text.literal(text), bx + 5, by + 3, LeptonTheme.TEXT_PRIMARY);
    }
}
