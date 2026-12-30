package net.lepton.ui.hud;

import net.lepton.ui.LeptonTheme;
import net.lepton.ui.hud.LeptonHudConfig.HudModule;
import net.lepton.ui.hud.LeptonHudConfig.ModuleConfig;
import net.minecraft.client.MinecraftClient;
import net.minecraft.client.font.TextRenderer;
import net.minecraft.client.gui.DrawContext;
import net.minecraft.client.network.PlayerListEntry;
import net.minecraft.entity.EquipmentSlot;
import net.minecraft.entity.LivingEntity;
import net.minecraft.entity.effect.StatusEffectInstance;
import net.minecraft.item.ItemStack;
import net.minecraft.text.Text;
import net.minecraft.util.Identifier;
import net.minecraft.util.math.BlockPos;
import org.lwjgl.glfw.GLFW;

import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.Collection;
import java.util.Deque;
import java.util.List;
import java.util.Locale;

/**
 * Modern translucent dark-mode QoL HUD module renderer with isolated per-module matrix scaling.
 * Supports FPS, Saturation, Potion Effects, Ping, CPS, Coordinates, Keystrokes, and Armor.
 */
public final class LeptonHudRenderer {
    // Axis colors
    private static final int COLOR_X = 0xFFFCA5A5;
    private static final int COLOR_Y = 0xFF86EFAC;
    private static final int COLOR_Z = 0xFF7DD3FC;

    // Status colors
    private static final int COLOR_GOOD = 0xFF4ADE80;
    private static final int COLOR_WARN = 0xFFFBBF24;
    private static final int COLOR_BAD = 0xFFF87171;
    private static final int COLOR_SAT_HALF = 0xFFEAB308;   // #eab308

    // Keystroke colors
    private static final int BG_KEY_IDLE = 0x990C1018;
    private static final int BG_KEY_ACTIVE = 0xD938BDF8;
    private static final int FG_KEY_ACTIVE = 0xFF0A0E14;

    private static final EquipmentSlot[] ARMOR_SLOTS = {
            EquipmentSlot.HEAD,
            EquipmentSlot.CHEST,
            EquipmentSlot.LEGS,
            EquipmentSlot.FEET
    };

    // Lightweight 1-second sliding click timestamps for CPS counter
    private static final Deque<Long> LEFT_CLICKS = new ArrayDeque<>();
    private static final Deque<Long> RIGHT_CLICKS = new ArrayDeque<>();
    private static boolean prevLmb = false;
    private static boolean prevRmb = false;

    public record Bounds(
            HudModule module,
            int x,
            int y,
            int width,
            int height,
            int baseWidth,
            int baseHeight,
            float scale
    ) {
        public boolean contains(int mx, int my) {
            return mx >= x && mx < x + width && my >= y && my < y + height;
        }
    }

    private LeptonHudRenderer() {}

    /** Samples mouse click edges during gameplay so CPS stays accurate. */
    public static void sampleClicks(MinecraftClient mc) {
        if (mc == null || mc.getWindow() == null || mc.currentScreen != null) {
            prevLmb = false;
            prevRmb = false;
            return;
        }
        try {
            long handle = mc.getWindow().getHandle();
            long now = System.currentTimeMillis();
            boolean lmb = GLFW.glfwGetMouseButton(handle, GLFW.GLFW_MOUSE_BUTTON_LEFT) == GLFW.GLFW_PRESS;
            boolean rmb = GLFW.glfwGetMouseButton(handle, GLFW.GLFW_MOUSE_BUTTON_RIGHT) == GLFW.GLFW_PRESS;
            if (lmb && !prevLmb) {
                LEFT_CLICKS.addLast(now);
            }
            if (rmb && !prevRmb) {
                RIGHT_CLICKS.addLast(now);
            }
            prevLmb = lmb;
            prevRmb = rmb;
            pruneClicks(LEFT_CLICKS, now);
            pruneClicks(RIGHT_CLICKS, now);
        } catch (Throwable ignored) {
        }
    }

    private static void pruneClicks(Deque<Long> q, long now) {
        while (!q.isEmpty() && now - q.peekFirst() > 1000L) {
            q.pollFirst();
        }
    }

    /** Renders enabled HUD modules with optional highlight border on the single hovered/active module. */
    public static List<Bounds> renderAll(
            DrawContext ctx,
            MinecraftClient mc,
            boolean interactive,
            HudModule highlighted
    ) {
        List<Bounds> allBounds = new ArrayList<>(8);
        if (mc == null || mc.textRenderer == null) {
            return allBounds;
        }
        LeptonHudConfig cfg = LeptonHudConfig.get();
        cfg.ensureDefaults();
        TextRenderer tr = mc.textRenderer;
        int sw = mc.getWindow().getScaledWidth();
        int sh = mc.getWindow().getScaledHeight();

        if (cfg.fps.enabled) {
            allBounds.add(renderFps(ctx, mc, tr, cfg.fps, sw, sh, interactive && highlighted == HudModule.FPS));
        }
        if (cfg.saturation.enabled) {
            renderSaturationOverlay(ctx, mc, cfg.saturation, sw, sh);
        }
        if (cfg.potionEffects.enabled) {
            allBounds.add(renderPotionEffects(ctx, mc, tr, cfg.potionEffects, sw, sh, interactive, interactive && highlighted == HudModule.POTION_EFFECTS));
        }
        if (cfg.ping.enabled) {
            allBounds.add(renderPing(ctx, mc, tr, cfg.ping, sw, sh, interactive && highlighted == HudModule.PING));
        }
        if (cfg.cps.enabled) {
            allBounds.add(renderCps(ctx, tr, cfg.cps, sw, sh, interactive && highlighted == HudModule.CPS));
        }
        if (cfg.coordinates.enabled) {
            allBounds.add(renderCoordinates(ctx, mc, tr, cfg.coordinates, sw, sh, interactive && highlighted == HudModule.COORDINATES));
        }
        if (cfg.keystrokes.enabled) {
            allBounds.add(renderKeystrokes(ctx, mc, tr, cfg.keystrokes, sw, sh, interactive && highlighted == HudModule.KEYSTROKES));
        }
        if (cfg.armorStatus.enabled) {
            allBounds.add(renderArmorStatus(ctx, mc, tr, cfg.armorStatus, sw, sh, interactive, interactive && highlighted == HudModule.ARMOR_STATUS));
        }
        return allBounds;
    }

    private static Bounds renderFps(
            DrawContext ctx,
            MinecraftClient mc,
            TextRenderer tr,
            ModuleConfig mod,
            int sw,
            int sh,
            boolean accent
    ) {
        String value = Integer.toString(mc.getCurrentFps());
        String unit = mod.showLabel ? " FPS" : "";
        int accentCol = LeptonHudConfig.resolvedAccent(HudModule.FPS, mod);
        int baseW = tr.getWidth(value) + tr.getWidth(unit) + 20;
        int baseH = 18;
        return drawScaled(ctx, HudModule.FPS, mod, baseW, baseH, sw, sh, (ox, oy) -> {
            drawModuleCard(ctx, ox, oy, baseW, baseH, mod.showBackground, LeptonTheme.HUD_CARD_BG, accent);
            ctx.fill(ox + 6, oy + 7, ox + 10, oy + 11, accentCol);
            int vx = ox + 14;
            LeptonTheme.drawTextWithShadow(ctx, tr, Text.literal(value), vx, oy + 5, LeptonTheme.TEXT_PRIMARY);
            if (!unit.isEmpty()) {
                LeptonTheme.drawTextWithShadow(ctx, tr, Text.literal(unit), vx + tr.getWidth(value), oy + 5, LeptonTheme.TEXT_MUTED);
            }
        });
    }

    /**
     * Renders an AppleSkin/Lunar-style golden saturation outline directly over Minecraft's
     * vanilla hunger bar (`right = sw / 2 + 91`, `y = sh - 39`, 10 drumsticks × 8px step).
     * Uses {@code interactionManager.hasStatusBars()} (never removed {@code isCreative()})
     * for full compatibility across Minecraft 1.21.4–1.21.11+.
     */
    private static void renderSaturationOverlay(
            DrawContext ctx,
            MinecraftClient mc,
            ModuleConfig mod,
            int sw,
            int sh
    ) {
        if (mc.player == null || mc.interactionManager == null) {
            return;
        }
        try {
            if (!mc.interactionManager.hasStatusBars()) {
                return;
            }
            if (mc.player.getVehicle() instanceof LivingEntity) {
                return;
            }
            float sat = Math.max(0.0f, Math.min(20.0f, mc.player.getHungerManager().getSaturationLevel()));
            if (sat <= 0.01f) {
                return;
            }

            int fullCol = LeptonHudConfig.resolvedAccent(HudModule.SATURATION, mod);
            int halfCol = fullCol == LeptonHudConfig.DEFAULT_SAT_COLOR ? COLOR_SAT_HALF : fullCol;
            int tintCol = mod.showFill ? ((0x26 << 24) | (fullCol & 0x00FFFFFF)) : 0;

            int right = sw / 2 + 91;
            int y = sh - 39;
            for (int i = 0; i < 10; i++) {
                float rem = sat - i * 2.0f;
                if (rem <= 0.01f) {
                    break;
                }
                int x = right - i * 8 - 9;
                if (rem >= 1.99f) {
                    // Crisp razor-sharp 9x9 golden box frame + optional soft translucent sheen.
                    if (tintCol != 0) {
                        ctx.fill(x + 1, y + 1, x + 8, y + 8, tintCol);
                    }
                    ctx.fill(x, y, x + 9, y + 1, fullCol);
                    ctx.fill(x, y + 8, x + 9, y + 9, fullCol);
                    ctx.fill(x, y + 1, x + 1, y + 8, fullCol);
                    ctx.fill(x + 8, y + 1, x + 9, y + 8, fullCol);
                } else {
                    // Crisp right-half amber box frame (matching vanilla half drumsticks).
                    int left = rem >= 1.0f ? (x + 4) : (x + 5);
                    if (tintCol != 0) {
                        ctx.fill(left + 1, y + 1, x + 8, y + 8, tintCol);
                    }
                    ctx.fill(left, y, x + 9, y + 1, halfCol);
                    ctx.fill(left, y + 8, x + 9, y + 9, halfCol);
                    ctx.fill(left, y + 1, left + 1, y + 8, halfCol);
                    ctx.fill(x + 8, y + 1, x + 9, y + 8, halfCol);
                }
            }
        } catch (Throwable ignored) {
        }
    }

    private static Bounds renderPotionEffects(
            DrawContext ctx,
            MinecraftClient mc,
            TextRenderer tr,
            ModuleConfig mod,
            int sw,
            int sh,
            boolean interactive,
            boolean accent
    ) {
        List<String> names = new ArrayList<>();
        List<String> timers = new ArrayList<>();
        List<Integer> colors = new ArrayList<>();
        List<Identifier> icons = new ArrayList<>();

        if (mc.player != null) {
            try {
                Collection<StatusEffectInstance> effects = mc.player.getStatusEffects();
                for (StatusEffectInstance inst : effects) {
                    var entry = inst.getEffectType();
                    String name = entry.value().getName().getString();
                    int amp = inst.getAmplifier();
                    if (amp > 0) {
                        name = name + " " + toRoman(amp + 1);
                    }
                    String time = inst.isInfinite() ? "\u221E" : formatTicks(inst.getDuration());
                    boolean beneficial = entry.value().isBeneficial();
                    Identifier iconId = null;
                    try {
                        var keyOpt = entry.getKey();
                        if (keyOpt.isPresent()) {
                            Identifier effectId = keyOpt.get().getValue();
                            iconId = Identifier.of(
                                    effectId.getNamespace(),
                                    "textures/mob_effect/" + effectId.getPath() + ".png"
                            );
                        }
                    } catch (Throwable ignored) {
                    }
                    names.add(name);
                    timers.add(time);
                    colors.add(beneficial ? LeptonTheme.ACCENT_CYAN : COLOR_BAD);
                    icons.add(iconId);
                }
            } catch (Throwable ignored) {
            }
        }

        if (names.isEmpty()) {
            if (!interactive) {
                return new Bounds(HudModule.POTION_EFFECTS, mod.x, mod.y, 0, 0, 0, 0, LeptonHudConfig.clampScale(mod.scale));
            }
            int baseW = 84;
            int baseH = 22;
            return drawScaled(ctx, HudModule.POTION_EFFECTS, mod, baseW, baseH, sw, sh, (ox, oy) -> {
                drawModuleCard(ctx, ox, oy, baseW, baseH, mod.showBackground, LeptonTheme.HUD_CARD_BG_SOFT, accent);
                LeptonTheme.drawCenteredTextWithShadow(ctx, tr, Text.literal("Potion Effects"), ox + baseW / 2, oy + 7, LeptonTheme.TEXT_MUTED);
            });
        }

        int rowH = 14;
        int iconSize = mod.showIcons ? 11 : 0;
        int iconGap = mod.showIcons ? 5 : 4;
        int maxNameW = 0;
        int maxTimeW = 0;
        for (int i = 0; i < names.size(); i++) {
            maxNameW = Math.max(maxNameW, tr.getWidth(names.get(i)));
            if (mod.showLabel) {
                maxTimeW = Math.max(maxTimeW, tr.getWidth(timers.get(i)));
            }
        }
        int baseW = 5 + iconSize + iconGap + maxNameW + (mod.showLabel ? (8 + maxTimeW) : 0) + 5;
        int baseH = names.size() * rowH + 6;

        return drawScaled(ctx, HudModule.POTION_EFFECTS, mod, baseW, baseH, sw, sh, (ox, oy) -> {
            drawModuleCard(ctx, ox, oy, baseW, baseH, mod.showBackground, LeptonTheme.HUD_CARD_BG_SOFT, accent);
            for (int i = 0; i < names.size(); i++) {
                int ry = oy + 3 + i * rowH;
                int textX = ox + 5;
                if (mod.showIcons) {
                    int iconX = ox + 5;
                    int iconY = ry + (rowH - iconSize) / 2;
                    Identifier iconId = icons.get(i);
                    boolean drewIcon = iconId != null && LeptonTheme.drawTexture(ctx, iconId, iconX, iconY, iconSize, iconSize);
                    if (!drewIcon) {
                        ctx.fill(iconX + 3, ry + 5, iconX + 7, ry + 9, colors.get(i));
                    }
                    textX = iconX + iconSize + iconGap;
                }
                int textY = ry + (rowH - tr.fontHeight) / 2 + 1;
                LeptonTheme.drawTextWithShadow(ctx, tr, Text.literal(names.get(i)), textX, textY, LeptonTheme.TEXT_PRIMARY);
                if (mod.showLabel) {
                    String t = timers.get(i);
                    LeptonTheme.drawTextWithShadow(
                            ctx,
                            tr,
                            Text.literal(t),
                            ox + baseW - 5 - tr.getWidth(t),
                            textY,
                            LeptonTheme.TEXT_MUTED
                    );
                }
            }
        });
    }

    private static Bounds renderPing(
            DrawContext ctx,
            MinecraftClient mc,
            TextRenderer tr,
            ModuleConfig mod,
            int sw,
            int sh,
            boolean accent
    ) {
        int ping = 0;
        if (mc.player != null && mc.getNetworkHandler() != null) {
            try {
                PlayerListEntry entry = mc.getNetworkHandler().getPlayerListEntry(mc.player.getUuid());
                if (entry != null) {
                    ping = Math.max(0, entry.getLatency());
                }
            } catch (Throwable ignored) {
            }
        }
        String value = Integer.toString(ping);
        String unit = mod.showLabel ? " ms" : "";
        int dotColor = ping < 60 ? COLOR_GOOD : (ping < 150 ? COLOR_WARN : COLOR_BAD);
        int baseW = tr.getWidth(value) + tr.getWidth(unit) + 20;
        int baseH = 18;
        return drawScaled(ctx, HudModule.PING, mod, baseW, baseH, sw, sh, (ox, oy) -> {
            drawModuleCard(ctx, ox, oy, baseW, baseH, mod.showBackground, LeptonTheme.HUD_CARD_BG, accent);
            ctx.fill(ox + 6, oy + 7, ox + 10, oy + 11, dotColor);
            int vx = ox + 14;
            LeptonTheme.drawTextWithShadow(ctx, tr, Text.literal(value), vx, oy + 5, LeptonTheme.TEXT_PRIMARY);
            if (!unit.isEmpty()) {
                LeptonTheme.drawTextWithShadow(ctx, tr, Text.literal(unit), vx + tr.getWidth(value), oy + 5, LeptonTheme.TEXT_MUTED);
            }
        });
    }

    private static Bounds renderCps(
            DrawContext ctx,
            TextRenderer tr,
            ModuleConfig mod,
            int sw,
            int sh,
            boolean accent
    ) {
        long now = System.currentTimeMillis();
        pruneClicks(LEFT_CLICKS, now);
        pruneClicks(RIGHT_CLICKS, now);
        String text = LEFT_CLICKS.size() + " | " + RIGHT_CLICKS.size();
        String suffix = mod.showLabel ? " CPS" : "";
        int accentCol = LeptonHudConfig.resolvedAccent(HudModule.CPS, mod);
        int baseW = tr.getWidth(text) + tr.getWidth(suffix) + 14;
        int baseH = 18;
        return drawScaled(ctx, HudModule.CPS, mod, baseW, baseH, sw, sh, (ox, oy) -> {
            drawModuleCard(ctx, ox, oy, baseW, baseH, mod.showBackground, LeptonTheme.HUD_CARD_BG, accent);
            LeptonTheme.drawTextWithShadow(ctx, tr, Text.literal(text), ox + 7, oy + 5, accentCol == LeptonTheme.ACCENT_CYAN ? LeptonTheme.TEXT_PRIMARY : accentCol);
            if (!suffix.isEmpty()) {
                LeptonTheme.drawTextWithShadow(ctx, tr, Text.literal(suffix), ox + 7 + tr.getWidth(text), oy + 5, LeptonTheme.TEXT_MUTED);
            }
        });
    }

    private static Bounds renderCoordinates(
            DrawContext ctx,
            MinecraftClient mc,
            TextRenderer tr,
            ModuleConfig mod,
            int sw,
            int sh,
            boolean accent
    ) {
        int px = 0, py = 0, pz = 0;
        String facing = "North";
        String biome = "Plains";

        if (mc.player != null) {
            BlockPos pos = mc.player.getBlockPos();
            px = pos.getX();
            py = pos.getY();
            pz = pos.getZ();
            facing = capitalize(mc.player.getHorizontalFacing().asString());
            if (mc.world != null) {
                try {
                    biome = mc.world.getBiome(pos)
                            .getKey()
                            .map(k -> prettifyId(k.getValue().getPath()))
                            .orElse("Unknown");
                } catch (Throwable ignored) {
                    biome = "Unknown";
                }
            }
        }

        String xVal = Integer.toString(px);
        String yVal = Integer.toString(py);
        String zVal = Integer.toString(pz);
        String meta = facing + " \u2022 " + biome;

        int valColX = 18;
        int maxValW = Math.max(tr.getWidth(xVal), Math.max(tr.getWidth(yVal), tr.getWidth(zVal)));
        int baseW = (mod.showMeta ? Math.max(valColX + maxValW, tr.getWidth(meta) + 2) : (valColX + maxValW)) + 14;
        int baseH = mod.showMeta ? 56 : 41;

        return drawScaled(ctx, HudModule.COORDINATES, mod, baseW, baseH, sw, sh, (ox, oy) -> {
            drawModuleCard(ctx, ox, oy, baseW, baseH, mod.showBackground, LeptonTheme.HUD_CARD_BG, accent);
            LeptonTheme.drawTextWithShadow(ctx, tr, Text.literal("X"), ox + 7, oy + 6, COLOR_X);
            LeptonTheme.drawTextWithShadow(ctx, tr, Text.literal(xVal), ox + valColX, oy + 6, LeptonTheme.TEXT_PRIMARY);
            LeptonTheme.drawTextWithShadow(ctx, tr, Text.literal("Y"), ox + 7, oy + 17, COLOR_Y);
            LeptonTheme.drawTextWithShadow(ctx, tr, Text.literal(yVal), ox + valColX, oy + 17, LeptonTheme.TEXT_PRIMARY);
            LeptonTheme.drawTextWithShadow(ctx, tr, Text.literal("Z"), ox + 7, oy + 28, COLOR_Z);
            LeptonTheme.drawTextWithShadow(ctx, tr, Text.literal(zVal), ox + valColX, oy + 28, LeptonTheme.TEXT_PRIMARY);
            if (mod.showMeta) {
                ctx.fill(ox + 7, oy + 39, ox + baseW - 7, oy + 40, 0x1AFFFFFF);
                LeptonTheme.drawTextWithShadow(ctx, tr, Text.literal(meta), ox + 7, oy + 43, LeptonTheme.TEXT_MUTED);
            }
        });
    }

    private static Bounds renderKeystrokes(
            DrawContext ctx,
            MinecraftClient mc,
            TextRenderer tr,
            ModuleConfig mod,
            int sw,
            int sh,
            boolean accent
    ) {
        int keySize = 22;
        int gap = 3;
        int mouseH = 18;
        int spaceH = 13;
        int baseW = keySize * 3 + gap * 2;
        int baseH = keySize * 2 + gap
                + (mod.showMouse ? (gap + mouseH) : 0)
                + (mod.showSpace ? (gap + spaceH) : 0);
        int activeCol = LeptonHudConfig.resolvedAccent(HudModule.KEYSTROKES, mod);

        boolean fwd = mc.options != null && mc.options.forwardKey.isPressed();
        boolean left = mc.options != null && mc.options.leftKey.isPressed();
        boolean back = mc.options != null && mc.options.backKey.isPressed();
        boolean right = mc.options != null && mc.options.rightKey.isPressed();
        boolean lmb = mc.options != null && mc.options.attackKey.isPressed();
        boolean rmb = mc.options != null && mc.options.useKey.isPressed();
        boolean jump = mc.options != null && mc.options.jumpKey.isPressed();

        return drawScaled(ctx, HudModule.KEYSTROKES, mod, baseW, baseH, sw, sh, (ox, oy) -> {
            drawKeycap(ctx, tr, ox + keySize + gap, oy, keySize, keySize, "W", fwd, mod.showBackground, activeCol, accent);
            int curY = oy + keySize + gap;
            drawKeycap(ctx, tr, ox, curY, keySize, keySize, "A", left, mod.showBackground, activeCol, accent);
            drawKeycap(ctx, tr, ox + keySize + gap, curY, keySize, keySize, "S", back, mod.showBackground, activeCol, accent);
            drawKeycap(ctx, tr, ox + (keySize + gap) * 2, curY, keySize, keySize, "D", right, mod.showBackground, activeCol, accent);
            curY += keySize;
            if (mod.showMouse) {
                curY += gap;
                int halfW = (baseW - gap) / 2;
                drawKeycap(ctx, tr, ox, curY, halfW, mouseH, "LMB", lmb, mod.showBackground, activeCol, accent);
                drawKeycap(ctx, tr, ox + halfW + gap, curY, baseW - halfW - gap, mouseH, "RMB", rmb, mod.showBackground, activeCol, accent);
                curY += mouseH;
            }
            if (mod.showSpace) {
                curY += gap;
                drawSpaceKey(ctx, ox, curY, baseW, spaceH, jump, mod.showBackground, activeCol, accent);
            }
        });
    }

    private static void drawKeycap(
            DrawContext ctx,
            TextRenderer tr,
            int x,
            int y,
            int w,
            int h,
            String label,
            boolean active,
            boolean showBg,
            int activeCol,
            boolean accent
    ) {
        int activeFill = ((showBg ? 0xD9 : 0xB3) << 24) | (activeCol & 0x00FFFFFF);
        int fill = active ? activeFill : (showBg ? BG_KEY_IDLE : 0x00000000);
        int border = active
                ? activeCol
                : (accent ? LeptonTheme.HUD_ACCENT_BORDER : (showBg ? LeptonTheme.HUD_CARD_BORDER : 0x00000000));
        int fg = active ? FG_KEY_ACTIVE : LeptonTheme.TEXT_PRIMARY;
        if ((fill >>> 24) != 0 || (border >>> 24) != 0) {
            LeptonTheme.drawModernCard(ctx, x, y, w, h, fill, border);
        }
        int textY = y + (h - tr.fontHeight) / 2 + 1;
        LeptonTheme.drawCenteredTextWithShadow(ctx, tr, Text.literal(label), x + w / 2, textY, fg);
    }

    private static void drawSpaceKey(
            DrawContext ctx,
            int x,
            int y,
            int w,
            int h,
            boolean active,
            boolean showBg,
            int activeCol,
            boolean accent
    ) {
        int activeFill = ((showBg ? 0xD9 : 0xB3) << 24) | (activeCol & 0x00FFFFFF);
        int fill = active ? activeFill : (showBg ? BG_KEY_IDLE : 0x00000000);
        int border = active
                ? activeCol
                : (accent ? LeptonTheme.HUD_ACCENT_BORDER : (showBg ? LeptonTheme.HUD_CARD_BORDER : 0x00000000));
        int barColor = active ? FG_KEY_ACTIVE : (showBg ? LeptonTheme.TEXT_MUTED : LeptonTheme.TEXT_PRIMARY);
        if ((fill >>> 24) != 0 || (border >>> 24) != 0) {
            LeptonTheme.drawModernCard(ctx, x, y, w, h, fill, border);
        }
        int barW = w / 2;
        ctx.fill(x + (w - barW) / 2, y + h / 2, x + (w - barW) / 2 + barW, y + h / 2 + 1, barColor);
    }

    private static Bounds renderArmorStatus(
            DrawContext ctx,
            MinecraftClient mc,
            TextRenderer tr,
            ModuleConfig mod,
            int sw,
            int sh,
            boolean interactive,
            boolean accent
    ) {
        List<ItemStack> items = new ArrayList<>(5);
        if (mc.player != null) {
            for (EquipmentSlot slot : ARMOR_SLOTS) {
                try {
                    ItemStack stack = mc.player.getEquippedStack(slot);
                    if (stack != null && !stack.isEmpty()) {
                        items.add(stack);
                    }
                } catch (Throwable ignored) {
                }
            }
            if (mod.showHeldItem) {
                try {
                    ItemStack held = mc.player.getMainHandStack();
                    if (held != null && !held.isEmpty()) {
                        items.add(held);
                    }
                } catch (Throwable ignored) {
                }
            }
        }

        if (items.isEmpty()) {
            if (!interactive) {
                return new Bounds(HudModule.ARMOR_STATUS, mod.x, mod.y, 0, 0, 0, 0, LeptonHudConfig.clampScale(mod.scale));
            }
            int baseW = 68;
            int baseH = 22;
            return drawScaled(ctx, HudModule.ARMOR_STATUS, mod, baseW, baseH, sw, sh, (ox, oy) -> {
                drawModuleCard(ctx, ox, oy, baseW, baseH, mod.showBackground, LeptonTheme.HUD_CARD_BG_SOFT, accent);
                LeptonTheme.drawCenteredTextWithShadow(ctx, tr, Text.literal("Armor"), ox + baseW / 2, oy + 7, LeptonTheme.TEXT_MUTED);
            });
        }

        int rowH = 19;
        int maxTextW = 0;
        List<String> labels = new ArrayList<>(items.size());
        List<Integer> colors = new ArrayList<>(items.size());
        List<Float> ratios = new ArrayList<>(items.size());

        for (ItemStack stack : items) {
            String txt;
            int col;
            float ratio = -1.0f;
            if (stack.isDamageable() && stack.getMaxDamage() > 0) {
                int remaining = Math.max(0, stack.getMaxDamage() - stack.getDamage());
                ratio = (float) remaining / stack.getMaxDamage();
                txt = Integer.toString(remaining);
                col = ratio > 0.5f ? COLOR_GOOD : (ratio > 0.2f ? COLOR_WARN : COLOR_BAD);
            } else {
                txt = stack.getCount() > 1 ? ("x" + stack.getCount()) : "";
                col = LeptonTheme.TEXT_MUTED;
            }
            labels.add(txt);
            colors.add(col);
            ratios.add(ratio);
            maxTextW = Math.max(maxTextW, tr.getWidth(txt));
        }

        int baseW = Math.max(28, 25 + (maxTextW > 0 ? maxTextW + 8 : 0));
        int baseH = items.size() * rowH + 6;
        final int finalMaxTextW = maxTextW;

        return drawScaled(ctx, HudModule.ARMOR_STATUS, mod, baseW, baseH, sw, sh, (ox, oy) -> {
            drawModuleCard(ctx, ox, oy, baseW, baseH, mod.showBackground, LeptonTheme.HUD_CARD_BG, accent);
            for (int i = 0; i < items.size(); i++) {
                int ry = oy + 3 + i * rowH;
                try {
                    ctx.drawItem(items.get(i), ox + 5, ry + 1);
                } catch (Throwable ignored) {
                }
                String txt = labels.get(i);
                if (!txt.isEmpty()) {
                    LeptonTheme.drawTextWithShadow(ctx, tr, Text.literal(txt), ox + 25, ry + 5, colors.get(i));
                }
                float ratio = ratios.get(i);
                if (mod.showDurabilityBar && ratio >= 0.0f && finalMaxTextW > 0) {
                    int barW = Math.max(12, finalMaxTextW);
                    int fillW = Math.max(1, Math.round(barW * ratio));
                    ctx.fill(ox + 25, ry + 15, ox + 25 + barW, ry + 16, 0x26FFFFFF);
                    ctx.fill(ox + 25, ry + 15, ox + 25 + fillW, ry + 16, colors.get(i));
                }
            }
        });
    }

    private static void drawModuleCard(
            DrawContext ctx,
            int x,
            int y,
            int w,
            int h,
            boolean showBg,
            int bgColor,
            boolean accent
    ) {
        if (showBg) {
            int border = accent ? LeptonTheme.HUD_ACCENT_BORDER : LeptonTheme.HUD_CARD_BORDER;
            LeptonTheme.drawModernCard(ctx, x, y, w, h, bgColor, border);
        } else if (accent) {
            // Keep bounding box visible while hovering/dragging even with background disabled.
            LeptonTheme.drawModernCard(ctx, x, y, w, h, 0x00000000, LeptonTheme.HUD_ACCENT_BORDER);
        }
    }

    @FunctionalInterface
    private interface Drawer {
        void draw(int originX, int originY);
    }

    /** Isolates every module render inside push/pop so transforms never bleed onto UI buttons. */
    private static Bounds drawScaled(
            DrawContext ctx,
            HudModule module,
            ModuleConfig mod,
            int baseW,
            int baseH,
            int sw,
            int sh,
            Drawer drawer
    ) {
        float scale = LeptonHudConfig.clampScale(mod.scale);
        int w = Math.max(10, Math.round(baseW * scale));
        int h = Math.max(10, Math.round(baseH * scale));
        int x = clampX(mod.x, w, sw);
        int y = clampY(mod.y, h, sh);

        boolean pushed = LeptonTheme.pushScaled(ctx, x, y, scale);
        try {
            drawer.draw(pushed ? 0 : x, pushed ? 0 : y);
        } finally {
            if (pushed) {
                LeptonTheme.popScaled(ctx);
            }
        }
        return new Bounds(module, x, y, w, h, baseW, baseH, scale);
    }

    public static int clampX(int x, int w, int sw) {
        return Math.max(2, Math.min(x, Math.max(2, sw - w - 2)));
    }

    public static int clampY(int y, int h, int sh) {
        return Math.max(2, Math.min(y, Math.max(2, sh - h - 2)));
    }

    private static String formatTicks(int ticks) {
        int secs = Math.max(0, ticks / 20);
        if (secs >= 3600) {
            return (secs / 3600) + "h";
        }
        return String.format(Locale.ROOT, "%d:%02d", secs / 60, secs % 60);
    }

    private static String toRoman(int n) {
        return switch (n) {
            case 1 -> "I";
            case 2 -> "II";
            case 3 -> "III";
            case 4 -> "IV";
            case 5 -> "V";
            default -> Integer.toString(n);
        };
    }

    private static String capitalize(String s) {
        if (s == null || s.isEmpty()) return "North";
        return Character.toUpperCase(s.charAt(0)) + s.substring(1).toLowerCase(Locale.ROOT);
    }

    private static String prettifyId(String path) {
        if (path == null || path.isEmpty()) return "Unknown";
        String[] parts = path.split("_");
        StringBuilder sb = new StringBuilder(path.length());
        for (String part : parts) {
            if (part.isEmpty()) continue;
            if (!sb.isEmpty()) sb.append(' ');
            sb.append(Character.toUpperCase(part.charAt(0)));
            if (part.length() > 1) {
                sb.append(part.substring(1));
            }
        }
        return sb.toString();
    }
}
