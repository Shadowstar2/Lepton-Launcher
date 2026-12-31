package net.lepton.ui;

import net.fabricmc.loader.api.FabricLoader;
import net.minecraft.client.MinecraftClient;
import net.minecraft.client.font.TextRenderer;
import net.minecraft.client.gui.DrawContext;
import net.minecraft.client.sound.PositionedSoundInstance;
import net.minecraft.sound.SoundEvents;
import net.minecraft.text.Text;
import net.minecraft.util.Identifier;

import java.lang.reflect.Method;
import java.util.HashSet;
import java.util.Set;
import java.util.function.Function;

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

    // Sleek modern HUD card styling (soft translucent dark + hairline border)
    public static final int HUD_CARD_BG = 0xA60C1018;       // rgba(12, 16, 24, 0.65)
    public static final int HUD_CARD_BG_SOFT = 0x940C1018;  // rgba(12, 16, 24, 0.58)
    public static final int HUD_CARD_BORDER = 0x1FFFFFFF;   // rgba(255, 255, 255, 0.12)
    public static final int HUD_ACCENT_BORDER = 0xB338BDF8; // rgba(56, 189, 248, 0.70)
    public static final int HUD_SNAP_LINE = 0x6638BDF8;     // rgba(56, 189, 248, 0.40)

    private static volatile boolean textMethodResolved = false;
    private static volatile Method drawTextWithShadowMethod = null;
    private static volatile boolean plainTextMethodResolved = false;
    private static volatile Method drawTextMethod = null;

    // Cached cross-version Window.getScaleFactor() helper
    // (returns double on 1.21.4 vs int on 1.21.6+ / 1.21.11+).
    private static volatile boolean scaleFactorResolved = false;
    private static volatile Method getScaleFactorMethod = null;

    // Cached cross-version DrawContext.drawTexture() helper
    // (Function<Identifier, RenderLayer> on 1.21.2–1.21.5 vs RenderPipeline on 1.21.6+/1.21.11+).
    private static volatile boolean drawTexResolved = false;
    private static volatile Method drawTexMethod = null;
    private static volatile Object drawTexLayerArg = null;

    // Cached cross-version SoundManager.play(SoundInstance) helper
    // (returns void on 1.21.4 vs SoundSystem.PlayResult on 1.21.11+).
    private static volatile boolean playSoundResolved = false;
    private static volatile Method playSoundMethod = null;

    // Cached cross-version DrawContext.getMatrices() scaling helpers
    // (MatrixStack on 1.21.4–1.21.5 vs org.joml.Matrix3x2fStack on 1.21.6+/1.21.11+).
    private static volatile boolean matrixResolved = false;
    private static volatile Method getMatricesMethod = null;
    private static volatile Method pushMethod = null;
    private static volatile Method popMethod = null;
    private static volatile Method translateMethod = null;
    private static volatile Method scaleMethod = null;
    private static volatile boolean matrixIs3D = false;

    private LeptonTheme() {}

    /** Draws a crisp flat box with a clean 1px border (no chunky stair-step corners). */
    public static void drawRoundedBox(
            DrawContext ctx,
            int x,
            int y,
            int width,
            int height,
            int fillColor,
            int borderColor
    ) {
        if (width <= 0 || height <= 0) {
            return;
        }
        int x2 = x + width;
        int y2 = y + height;

        if ((fillColor >>> 24) != 0) {
            ctx.fill(x, y, x2, y2, fillColor);
        }
        if ((borderColor >>> 24) == 0 || width < 2 || height < 2) {
            return;
        }
        ctx.fill(x, y, x2, y + 1, borderColor);
        ctx.fill(x, y2 - 1, x2, y2, borderColor);
        ctx.fill(x, y + 1, x + 1, y2 - 1, borderColor);
        ctx.fill(x2 - 1, y + 1, x2, y2 - 1, borderColor);
    }

    /**
     * Draws a clean, modern translucent card with a crisp 1px outer border.
     * Small widgets ({@code < 20px}) render as razor-sharp boxes; larger cards use
     * a subtle 1px anti-aliased corner bevel so edges look smooth instead of pixelated.
     */
    public static void drawModernCard(
            DrawContext ctx,
            int x,
            int y,
            int width,
            int height,
            int fillColor,
            int borderColor
    ) {
        if (width <= 0 || height <= 0) {
            return;
        }
        boolean hasFill = (fillColor >>> 24) != 0;
        boolean hasBorder = (borderColor >>> 24) != 0;
        if (!hasFill && !hasBorder) {
            return;
        }
        if (width < 20 || height < 20) {
            drawRoundedBox(ctx, x, y, width, height, fillColor, borderColor);
            return;
        }

        int x2 = x + width;
        int y2 = y + height;

        // Clean interior fill trimming only 1px from outer corners.
        if (hasFill) {
            ctx.fill(x + 1, y, x2 - 1, y2, fillColor);
            ctx.fill(x, y + 1, x + 1, y2 - 1, fillColor);
            ctx.fill(x2 - 1, y + 1, x2, y2 - 1, fillColor);
        }

        if (!hasBorder) {
            return;
        }

        // Crisp straight 1px outer edges.
        ctx.fill(x + 1, y, x2 - 1, y + 1, borderColor);
        ctx.fill(x + 1, y2 - 1, x2 - 1, y2, borderColor);
        ctx.fill(x, y + 1, x + 1, y2 - 1, borderColor);
        ctx.fill(x2 - 1, y + 1, x2, y2 - 1, borderColor);

        // Subtle anti-aliased corner pixel (soft 40% border alpha) for smooth non-stair-stepped corners.
        int aaBorder = scaleAlpha(borderColor, 0.40f);
        ctx.fill(x, y, x + 1, y + 1, aaBorder);
        ctx.fill(x2 - 1, y, x2, y + 1, aaBorder);
        ctx.fill(x, y2 - 1, x + 1, y2, aaBorder);
        ctx.fill(x2 - 1, y2 - 1, x2, y2, aaBorder);
    }

    private static int scaleAlpha(int argb, float factor) {
        int a = Math.round(((argb >>> 24) & 0xFF) * factor);
        return (Math.max(0, Math.min(255, a)) << 24) | (argb & 0x00FFFFFF);
    }

    /**
     * Pushes a translated & uniformly scaled matrix transform onto {@code ctx.getMatrices()}.
     * Compatible with both {@code MatrixStack} (1.21.4–1.21.5) and
     * {@code org.joml.Matrix3x2fStack} (1.21.6+ / 1.21.11+).
     * Returns {@code true} if the push succeeded (always pair with {@link #popScaled}).
     */
    public static boolean pushScaled(DrawContext ctx, float tx, float ty, float scale) {
        if (!matrixResolved) {
            resolveMatrixMethods(ctx);
        }
        if (getMatricesMethod == null || pushMethod == null || translateMethod == null || scaleMethod == null) {
            return false;
        }
        try {
            Object matrices = getMatricesMethod.invoke(ctx);
            if (matrices == null) {
                return false;
            }
            pushMethod.invoke(matrices);
            if (matrixIs3D) {
                translateMethod.invoke(matrices, tx, ty, 0.0f);
                scaleMethod.invoke(matrices, scale, scale, 1.0f);
            } else {
                translateMethod.invoke(matrices, tx, ty);
                scaleMethod.invoke(matrices, scale, scale);
            }
            return true;
        } catch (Throwable ignored) {
            return false;
        }
    }

    /** Pops the matrix transform previously pushed by {@link #pushScaled}. */
    public static void popScaled(DrawContext ctx) {
        if (getMatricesMethod == null || popMethod == null) {
            return;
        }
        try {
            Object matrices = getMatricesMethod.invoke(ctx);
            if (matrices != null) {
                popMethod.invoke(matrices);
            }
        } catch (Throwable ignored) {
        }
    }

    private static synchronized void resolveMatrixMethods(DrawContext ctx) {
        if (matrixResolved) {
            return;
        }
        matrixResolved = true;
        try {
            Method getter = null;
            for (Method m : DrawContext.class.getMethods()) {
                if (m.getParameterCount() == 0) {
                    String retName = m.getReturnType().getName();
                    if (retName.equals("org.joml.Matrix3x2fStack")
                            || retName.endsWith("MatrixStack")
                            || retName.endsWith("class_4587")) {
                        getter = m;
                        break;
                    }
                }
            }
            if (getter == null) {
                return;
            }
            Object matrices = getter.invoke(ctx);
            if (matrices == null) {
                return;
            }
            Class<?> cls = matrices.getClass();
            getMatricesMethod = getter;

            // Path A: 1.21.6+ / 1.21.11+ org.joml.Matrix3x2fStack (pushMatrix/popMatrix/translate(f,f)/scale(f,f)).
            if (cls.getName().equals("org.joml.Matrix3x2fStack")) {
                matrixIs3D = false;
                pushMethod = cls.getMethod("pushMatrix");
                popMethod = cls.getMethod("popMatrix");
                translateMethod = cls.getMethod("translate", float.class, float.class);
                scaleMethod = cls.getMethod("scale", float.class, float.class);
                return;
            }

            // Path B: 1.21.4–1.21.5 MatrixStack (push/pop/translate(f,f,f)/scale(f,f,f)).
            matrixIs3D = true;
            var resolver = FabricLoader.getInstance().getMappingResolver();
            String pushName = resolver.mapMethodName("intermediary", "net.minecraft.class_4587", "method_22903", "()V");
            String popName = resolver.mapMethodName("intermediary", "net.minecraft.class_4587", "method_22909", "()V");
            String transName = resolver.mapMethodName("intermediary", "net.minecraft.class_4587", "method_46416", "(FFF)V");
            String scaleName = resolver.mapMethodName("intermediary", "net.minecraft.class_4587", "method_22905", "(FFF)V");
            pushMethod = findMethodOrFallback(cls, pushName, "push");
            popMethod = findMethodOrFallback(cls, popName, "pop");
            translateMethod = findMethodOrFallback(cls, transName, "translate", float.class, float.class, float.class);
            scaleMethod = findMethodOrFallback(cls, scaleName, "scale", float.class, float.class, float.class);
        } catch (Throwable ignored) {
            getMatricesMethod = null;
        }
    }

    private static Method findMethodOrFallback(Class<?> cls, String primary, String fallback, Class<?>... params)
            throws NoSuchMethodException {
        try {
            return cls.getMethod(primary, params);
        } catch (NoSuchMethodException ignored) {
            return cls.getMethod(fallback, params);
        }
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

    /**
     * Return-type-agnostic wrapper for {@code DrawContext.drawText(TextRenderer, Text, int, int, int, boolean)}
     * ({@code method_51439}), supporting {@code shadow = false} across 1.21.4 ({@code int}) and 1.21.6+ ({@code void}).
     */
    public static void drawText(
            DrawContext ctx,
            TextRenderer tr,
            Text text,
            int x,
            int y,
            int color,
            boolean shadow
    ) {
        if (!plainTextMethodResolved) {
            resolvePlainDrawTextMethod();
        }
        Method m = drawTextMethod;
        if (m != null) {
            try {
                m.invoke(ctx, tr, text, x, y, color, shadow);
                return;
            } catch (Throwable ignored) {
            }
        }
        drawTextWithShadow(ctx, tr, text, x, y, color);
    }

    /** Return-type-agnostic centered text helper with explicit shadow flag. */
    public static void drawCenteredText(
            DrawContext ctx,
            TextRenderer tr,
            Text text,
            int centerX,
            int y,
            int color,
            boolean shadow
    ) {
        int x = centerX - tr.getWidth(text) / 2;
        drawText(ctx, tr, text, x, y, color, shadow);
    }

    private static synchronized void resolvePlainDrawTextMethod() {
        if (plainTextMethodResolved) {
            return;
        }
        plainTextMethodResolved = true;

        Set<String> candidateNames = new HashSet<>();
        candidateNames.add("method_51439");
        candidateNames.add("drawText");
        try {
            var resolver = FabricLoader.getInstance().getMappingResolver();
            candidateNames.add(resolver.mapMethodName(
                    "intermediary",
                    "net.minecraft.class_332",
                    "method_51439",
                    "(Lnet/minecraft/class_327;Lnet/minecraft/class_2561;IIIZ)I"
            ));
            candidateNames.add(resolver.mapMethodName(
                    "intermediary",
                    "net.minecraft.class_332",
                    "method_51439",
                    "(Lnet/minecraft/class_327;Lnet/minecraft/class_2561;IIIZ)V"
            ));
        } catch (Throwable ignored) {
        }

        for (Method m : DrawContext.class.getMethods()) {
            if (candidateNames.contains(m.getName()) && matchesPlainDrawTextParams(m.getParameterTypes())) {
                drawTextMethod = m;
                return;
            }
        }
    }

    private static boolean matchesPlainDrawTextParams(Class<?>[] p) {
        return p.length == 6
                && p[0] == TextRenderer.class
                && p[1] == Text.class
                && p[2] == int.class
                && p[3] == int.class
                && p[4] == int.class
                && p[5] == boolean.class;
    }

    /** Draws a crisp flat modern toggle switch (18x9 px) with zero pixel-circle edges. */
    public static void drawPillSwitch(DrawContext ctx, int x, int y, int w, int h, boolean enabled) {
        int trackFill = enabled ? 0xFF0284C7 : 0xFF1E2533;
        int trackBorder = enabled ? 0xFF38BDF8 : 0x26FFFFFF;
        drawRoundedBox(ctx, x, y, w, h, trackFill, trackBorder);
        int knobSize = Math.max(5, h - 4);
        int knobX = enabled ? (x + w - knobSize - 2) : (x + 2);
        int knobY = y + (h - knobSize) / 2;
        int knobColor = enabled ? 0xFFFFFFFF : 0xFF94A3B8;
        ctx.fill(knobX, knobY, knobX + knobSize, knobY + knobSize, knobColor);
    }

    /** Draws a crisp 7x7 vector gear icon centered in {@code (cx, cy)} (zero font-glyph dependency). */
    public static void drawGearIcon(DrawContext ctx, int cx, int cy, int color) {
        // Core 5x5 ring
        ctx.fill(cx - 2, cy - 2, cx + 3, cy + 3, color);
        // Cut center 1x1 hole (subtle dark tint handled by caller filling box behind)
        // 4 cardinal teeth extending 1px outward
        ctx.fill(cx, cy - 3, cx + 1, cy - 2, color);
        ctx.fill(cx, cy + 3, cx + 1, cy + 4, color);
        ctx.fill(cx - 3, cy, cx - 2, cy + 1, color);
        ctx.fill(cx + 3, cy, cx + 4, cy + 1, color);
    }

    /**
     * Plays the vanilla UI button click sound using return-type-agnostic reflection
     * for {@code SoundManager.play(SoundInstance)} ({@code method_4873}), which changed
     * return type from {@code void} (1.21.4) to {@code SoundSystem.PlayResult} (1.21.11+).
     */
    public static void playButtonClick(MinecraftClient mc) {
        if (mc == null) {
            return;
        }
        try {
            Object soundManager = mc.getSoundManager();
            if (soundManager == null) {
                return;
            }
            Object sound = PositionedSoundInstance.master(SoundEvents.UI_BUTTON_CLICK, 1.0f);
            if (!playSoundResolved) {
                resolvePlaySoundMethod(soundManager.getClass(), sound.getClass());
            }
            Method m = playSoundMethod;
            if (m != null) {
                m.invoke(soundManager, sound);
            }
        } catch (Throwable ignored) {
            // Never block a button action if sound internals fail.
        }
    }

    private static synchronized void resolvePlaySoundMethod(Class<?> soundManagerClass, Class<?> soundClass) {
        if (playSoundResolved) {
            return;
        }
        playSoundResolved = true;

        Set<String> candidateNames = new HashSet<>();
        candidateNames.add("method_4873");
        candidateNames.add("play");
        try {
            var resolver = FabricLoader.getInstance().getMappingResolver();
            candidateNames.add(resolver.mapMethodName(
                    "intermediary",
                    "net.minecraft.class_1144",
                    "method_4873",
                    "(Lnet/minecraft/class_1113;)V"
            ));
        } catch (Throwable ignored) {
        }

        // Match by candidate name + single assignable parameter (ignoring return type completely).
        for (Method m : soundManagerClass.getMethods()) {
            if (m.getParameterCount() == 1
                    && candidateNames.contains(m.getName())
                    && m.getParameterTypes()[0].isAssignableFrom(soundClass)) {
                playSoundMethod = m;
                return;
            }
        }
    }

    /**
     * Return-type-agnostic wrapper for {@code Window.getScaleFactor()} ({@code method_4495}),
     * avoiding {@code NoSuchMethodError} when the return type changed from {@code double}
     * (1.21.4) to {@code int} (1.21.6+ / 1.21.11+).
     */
    public static double getScaleFactor(MinecraftClient mc) {
        if (mc == null || mc.getWindow() == null) {
            return 1.0;
        }
        Object window = mc.getWindow();
        if (!scaleFactorResolved) {
            resolveScaleFactorMethod(window.getClass());
        }
        Method m = getScaleFactorMethod;
        if (m != null) {
            try {
                Object ret = m.invoke(window);
                if (ret instanceof Number n) {
                    double v = n.doubleValue();
                    if (v > 0.0 && Double.isFinite(v)) {
                        return v;
                    }
                }
            } catch (Throwable ignored) {
                // Fall back to 1.0 if a future release changes Window internals.
            }
        }
        return 1.0;
    }

    private static synchronized void resolveScaleFactorMethod(Class<?> windowClass) {
        if (scaleFactorResolved) {
            return;
        }
        scaleFactorResolved = true;

        Set<String> candidateNames = new HashSet<>();
        candidateNames.add("method_4495");
        candidateNames.add("getScaleFactor");
        try {
            var resolver = FabricLoader.getInstance().getMappingResolver();
            candidateNames.add(resolver.mapMethodName(
                    "intermediary",
                    "net.minecraft.class_1041",
                    "method_4495",
                    "()D"
            ));
            candidateNames.add(resolver.mapMethodName(
                    "intermediary",
                    "net.minecraft.class_1041",
                    "method_4495",
                    "()I"
            ));
        } catch (Throwable ignored) {
        }

        // Match by candidate name + zero parameters (ignoring return type completely).
        for (Method m : windowClass.getMethods()) {
            if (m.getParameterCount() == 0 && candidateNames.contains(m.getName())) {
                getScaleFactorMethod = m;
                return;
            }
        }
    }

    /**
     * Cross-version full-texture draw helper (scaled cleanly to {@code w x h}).
     * Supports both {@code RenderPipeline} (1.21.6+ / 1.21.11+) and
     * {@code Function<Identifier, RenderLayer>} (1.21.2–1.21.5).
     * Returns {@code true} when invoked successfully.
     */
    public static boolean drawTexture(DrawContext ctx, Identifier id, int x, int y, int w, int h) {
        if (ctx == null || id == null) {
            return false;
        }
        if (!drawTexResolved) {
            resolveDrawTextureMethod();
        }
        if (drawTexMethod != null && drawTexLayerArg != null) {
            try {
                drawTexMethod.invoke(ctx, drawTexLayerArg, id, x, y, 0.0f, 0.0f, w, h, w, h);
                return true;
            } catch (Throwable ignored) {
            }
        }
        return false;
    }

    private static synchronized void resolveDrawTextureMethod() {
        if (drawTexResolved) {
            return;
        }
        drawTexResolved = true;
        var resolver = FabricLoader.getInstance().getMappingResolver();

        // Path A: 1.21.6+ / 1.21.11+ RenderPipelines.GUI_TEXTURED (class_10799 / field_56883).
        try {
            String mappedPipelines = resolver.mapClassName("intermediary", "net.minecraft.class_10799");
            Class<?> pipelines = Class.forName(mappedPipelines);
            String mappedField = resolver.mapFieldName(
                    "intermediary",
                    "net.minecraft.class_10799",
                    "field_56883",
                    "Lcom/mojang/blaze3d/pipeline/RenderPipeline;"
            );
            Object guiTextured = pipelines.getField(mappedField).get(null);
            for (Method m : DrawContext.class.getMethods()) {
                if (m.getParameterCount() == 10 && matchesDrawTexTail(m.getParameterTypes())) {
                    if (m.getParameterTypes()[0].isInstance(guiTextured)) {
                        drawTexMethod = m;
                        drawTexLayerArg = guiTextured;
                        return;
                    }
                }
            }
        } catch (Throwable ignored) {
        }

        // Path B: 1.21.2–1.21.5 Function<Identifier, RenderLayer> (class_1921 / method_62277).
        try {
            String mappedRl = resolver.mapClassName("intermediary", "net.minecraft.class_1921");
            Class<?> rl = Class.forName(mappedRl);
            String mappedMethod = resolver.mapMethodName(
                    "intermediary",
                    "net.minecraft.class_1921",
                    "method_62277",
                    "(Lnet/minecraft/class_2960;)Lnet/minecraft/class_1921;"
            );
            Method getGui = rl.getMethod(mappedMethod, Identifier.class);
            Function<Identifier, Object> fn = id -> {
                try {
                    return getGui.invoke(null, id);
                } catch (Throwable t) {
                    return null;
                }
            };
            for (Method m : DrawContext.class.getMethods()) {
                if (m.getParameterCount() == 10 && matchesDrawTexTail(m.getParameterTypes())) {
                    if (Function.class.isAssignableFrom(m.getParameterTypes()[0])) {
                        drawTexMethod = m;
                        drawTexLayerArg = fn;
                        return;
                    }
                }
            }
        } catch (Throwable ignored) {
        }
    }

    private static boolean matchesDrawTexTail(Class<?>[] p) {
        return p[1] == Identifier.class
                && p[2] == int.class
                && p[3] == int.class
                && p[4] == float.class
                && p[5] == float.class
                && p[6] == int.class
                && p[7] == int.class
                && p[8] == int.class
                && p[9] == int.class;
    }
}
