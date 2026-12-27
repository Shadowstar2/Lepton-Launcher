package net.lepton.ui;

import net.fabricmc.loader.api.FabricLoader;
import net.minecraft.client.font.TextRenderer;
import net.minecraft.client.gui.DrawContext;
import net.minecraft.text.Text;

import java.lang.reflect.Method;
import java.util.HashSet;
import java.util.Set;

/**
 * Shared Lepton Launcher dark-mode palette, rounded drawing helpers, and
 * return-type-agnostic {@link DrawContext} text wrappers for cross-version
 * compatibility across Minecraft 1.21.4 (int), 1.21.6+, and 1.21.11+ (void).
 */
public final class LeptonTheme {
    // Core dark surfaces (#161920, #1E222B)
    public static final int BG_SURFACE = 0xD9161920;
    public static final int BG_SURFACE_HOVER = 0xEB1E222B;
    public static final int BG_PILL = 0xCC161920;
    public static final int BG_QUIT = 0xBF161920;
    public static final int BG_QUIT_HOVER = 0xEB3B1D22;

    // Borders (#262B36, #38BDF8 cyan hover, #EF4444 muted red quit hover)
    public static final int BORDER_SUBTLE = 0xFF262B36;
    public static final int BORDER_ACCENT = 0xFF38BDF8;
    public static final int BORDER_QUIT_HOVER = 0xFFEF4444;

    // Text hierarchy (#F1F5F9 primary, #94A3B8 muted)
    public static final int TEXT_PRIMARY = 0xFFF1F5F9;
    public static final int TEXT_MUTED = 0xFF94A3B8;
    public static final int TEXT_DIM = 0xFF7B8798;
    public static final int ACCENT_CYAN = 0xFF38BDF8;
    public static final int TEXT_QUIT_HOVER = 0xFFFCA5A5;

    // Panorama darkening scrim
    public static final int SCRIM_TOP = 0x990A0D12;
    public static final int SCRIM_BOTTOM = 0xCC0F1115;

    private static volatile boolean textMethodResolved = false;
    private static volatile Method drawTextWithShadowMethod = null;

    private LeptonTheme() {}

    /** Draws a crisp rounded box with 1px border (no texture allocations). */
    public static void drawRoundedBox(
            DrawContext ctx,
            int x,
            int y,
            int width,
            int height,
            int fillColor,
            int borderColor
    ) {
        int x2 = x + width;
        int y2 = y + height;

        // Fill body trimming 1px from all four corners for crisp rounded feel.
        ctx.fill(x + 2, y, x2 - 2, y2, fillColor);
        ctx.fill(x + 1, y + 1, x + 2, y2 - 1, fillColor);
        ctx.fill(x2 - 2, y + 1, x2 - 1, y2 - 1, fillColor);
        ctx.fill(x, y + 2, x + 1, y2 - 2, fillColor);
        ctx.fill(x2 - 1, y + 2, x2, y2 - 2, fillColor);

        // 1px outer border.
        ctx.fill(x + 2, y, x2 - 2, y + 1, borderColor);
        ctx.fill(x + 2, y2 - 1, x2 - 2, y2, borderColor);
        ctx.fill(x, y + 2, x + 1, y2 - 2, borderColor);
        ctx.fill(x2 - 1, y + 2, x2, y2 - 2, borderColor);

        // Corner bevel pixels.
        ctx.fill(x + 1, y + 1, x + 2, y + 2, borderColor);
        ctx.fill(x2 - 2, y + 1, x2 - 1, y + 2, borderColor);
        ctx.fill(x + 1, y2 - 2, x + 2, y2 - 1, borderColor);
        ctx.fill(x2 - 2, y2 - 2, x2 - 1, y2 - 1, borderColor);
    }

    /**
     * Return-type-agnostic wrapper for {@code DrawContext.drawTextWithShadow(TextRenderer, Text, int, int, int)}
     * ({@code method_27535}), avoiding {@code NoSuchMethodError} when the return type changed from
     * {@code int} (1.21.4) to {@code void} (1.21.6+ / 1.21.11+).
     */
    public static void drawTextWithShadow(
            DrawContext ctx,
            TextRenderer tr,
            Text text,
            int x,
            int y,
            int color
    ) {
        if (!textMethodResolved) {
            resolveDrawTextMethod();
        }
        Method m = drawTextWithShadowMethod;
        if (m != null) {
            try {
                m.invoke(ctx, tr, text, x, y, color);
            } catch (Throwable ignored) {
                // Keep rendering if a future release alters internal text drawing.
            }
        }
    }

    /**
     * Return-type-agnostic centered text helper built directly on {@link #drawTextWithShadow}.
     */
    public static void drawCenteredTextWithShadow(
            DrawContext ctx,
            TextRenderer tr,
            Text text,
            int centerX,
            int y,
            int color
    ) {
        int x = centerX - tr.getWidth(text) / 2;
        drawTextWithShadow(ctx, tr, text, x, y, color);
    }

    private static synchronized void resolveDrawTextMethod() {
        if (textMethodResolved) {
            return;
        }
        textMethodResolved = true;

        Set<String> candidateNames = new HashSet<>();
        candidateNames.add("method_27535");
        candidateNames.add("drawTextWithShadow");
        try {
            var resolver = FabricLoader.getInstance().getMappingResolver();
            candidateNames.add(resolver.mapMethodName(
                    "intermediary",
                    "net.minecraft.class_332",
                    "method_27535",
                    "(Lnet/minecraft/class_327;Lnet/minecraft/class_2561;III)I"
            ));
            candidateNames.add(resolver.mapMethodName(
                    "intermediary",
                    "net.minecraft.class_332",
                    "method_27535",
                    "(Lnet/minecraft/class_327;Lnet/minecraft/class_2561;III)V"
            ));
        } catch (Throwable ignored) {
        }

        // First match by candidate name + exact parameter types (ignoring return type completely).
        for (Method m : DrawContext.class.getMethods()) {
            if (candidateNames.contains(m.getName()) && matchesDrawTextParams(m.getParameterTypes())) {
                drawTextWithShadowMethod = m;
                return;
            }
        }
    }

    private static boolean matchesDrawTextParams(Class<?>[] p) {
        return p.length == 5
                && p[0] == TextRenderer.class
                && p[1] == Text.class
                && p[2] == int.class
                && p[3] == int.class
                && p[4] == int.class;
    }
}
