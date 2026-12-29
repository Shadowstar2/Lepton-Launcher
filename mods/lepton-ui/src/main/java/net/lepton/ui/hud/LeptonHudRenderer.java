package net.lepton.ui.hud;

import net.lepton.ui.LeptonTheme;
import net.lepton.ui.hud.LeptonHudConfig.HudModule;
import net.lepton.ui.hud.LeptonHudConfig.ModuleConfig;
import net.minecraft.client.MinecraftClient;
import net.minecraft.client.font.TextRenderer;
import net.minecraft.client.gui.DrawContext;
import net.minecraft.entity.EquipmentSlot;
import net.minecraft.item.ItemStack;
import net.minecraft.text.Text;
import net.minecraft.util.math.BlockPos;

import java.util.ArrayList;
import java.util.List;

/**
 * Modern translucent dark-mode QoL HUD module renderer with per-module matrix scaling.
 * Zero outlines, labels, or resize handles are drawn during active locked-cursor gameplay.
 */
public final class LeptonHudRenderer {
    // Axis colors (soft, high-contrast against dark translucent card)
    private static final int COLOR_X = 0xFFFCA5A5;
    private static final int COLOR_Y = 0xFF86EFAC;
    private static final int COLOR_Z = 0xFF7DD3FC;

    // Durability colors
    private static final int COLOR_DUR_HIGH = 0xFF4ADE80;
    private static final int COLOR_DUR_MED = 0xFFFBBF24;
    private static final int COLOR_DUR_LOW = 0xFFF87171;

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

    /** Renders enabled HUD modules with optional highlight border for the single hovered/active module. */
    public static List<Bounds> renderAll(
            DrawContext ctx,
            MinecraftClient mc,
            boolean interactive,
            HudModule highlighted
    ) {
        List<Bounds> allBounds = new ArrayList<>(4);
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
        String unit = " FPS";
        int baseW = tr.getWidth(value) + tr.getWidth(unit) + 20;
        int baseH = 18;
        float scale = LeptonHudConfig.clampScale(mod.scale);
        int w = Math.max(10, Math.round(baseW * scale));
        int h = Math.max(10, Math.round(baseH * scale));
        int x = clampX(mod.x, w, sw);
        int y = clampY(mod.y, h, sh);
        int border = accent ? LeptonTheme.HUD_ACCENT_BORDER : LeptonTheme.HUD_CARD_BORDER;

        boolean pushed = LeptonTheme.pushScaled(ctx, x, y, scale);
        int ox = pushed ? 0 : x;
        int oy = pushed ? 0 : y;

        LeptonTheme.drawModernCard(ctx, ox, oy, baseW, baseH, LeptonTheme.HUD_CARD_BG, border);
        // Subtle 4px rounded cyan dot
        ctx.fill(ox + 6, oy + 7, ox + 10, oy + 11, LeptonTheme.ACCENT_CYAN);
        int vx = ox + 14;
        LeptonTheme.drawTextWithShadow(ctx, tr, Text.literal(value), vx, oy + 5, LeptonTheme.TEXT_PRIMARY);
        LeptonTheme.drawTextWithShadow(ctx, tr, Text.literal(unit), vx + tr.getWidth(value), oy + 5, LeptonTheme.TEXT_MUTED);

        if (pushed) {
            LeptonTheme.popScaled(ctx);
        }
        return new Bounds(HudModule.FPS, x, y, w, h, baseW, baseH, scale);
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
        int baseW = Math.max(valColX + maxValW, tr.getWidth(meta) + 2) + 14;
        int baseH = 56;
        float scale = LeptonHudConfig.clampScale(mod.scale);
        int w = Math.max(12, Math.round(baseW * scale));
        int h = Math.max(12, Math.round(baseH * scale));
        int x = clampX(mod.x, w, sw);
        int y = clampY(mod.y, h, sh);
        int border = accent ? LeptonTheme.HUD_ACCENT_BORDER : LeptonTheme.HUD_CARD_BORDER;

        boolean pushed = LeptonTheme.pushScaled(ctx, x, y, scale);
        int ox = pushed ? 0 : x;
        int oy = pushed ? 0 : y;

        LeptonTheme.drawModernCard(ctx, ox, oy, baseW, baseH, LeptonTheme.HUD_CARD_BG, border);
        LeptonTheme.drawTextWithShadow(ctx, tr, Text.literal("X"), ox + 7, oy + 6, COLOR_X);
        LeptonTheme.drawTextWithShadow(ctx, tr, Text.literal(xVal), ox + valColX, oy + 6, LeptonTheme.TEXT_PRIMARY);
        LeptonTheme.drawTextWithShadow(ctx, tr, Text.literal("Y"), ox + 7, oy + 17, COLOR_Y);
        LeptonTheme.drawTextWithShadow(ctx, tr, Text.literal(yVal), ox + valColX, oy + 17, LeptonTheme.TEXT_PRIMARY);
        LeptonTheme.drawTextWithShadow(ctx, tr, Text.literal("Z"), ox + 7, oy + 28, COLOR_Z);
        LeptonTheme.drawTextWithShadow(ctx, tr, Text.literal(zVal), ox + valColX, oy + 28, LeptonTheme.TEXT_PRIMARY);

        // Subtle hairline divider
        ctx.fill(ox + 7, oy + 39, ox + baseW - 7, oy + 40, 0x1AFFFFFF);
        LeptonTheme.drawTextWithShadow(ctx, tr, Text.literal(meta), ox + 7, oy + 43, LeptonTheme.TEXT_MUTED);

        if (pushed) {
            LeptonTheme.popScaled(ctx);
        }
        return new Bounds(HudModule.COORDINATES, x, y, w, h, baseW, baseH, scale);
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
        int baseH = keySize * 2 + gap * 3 + mouseH + spaceH;
        float scale = LeptonHudConfig.clampScale(mod.scale);
        int w = Math.max(12, Math.round(baseW * scale));
        int h = Math.max(12, Math.round(baseH * scale));
        int x = clampX(mod.x, w, sw);
        int y = clampY(mod.y, h, sh);

        boolean fwd = mc.options != null && mc.options.forwardKey.isPressed();
        boolean left = mc.options != null && mc.options.leftKey.isPressed();
        boolean back = mc.options != null && mc.options.backKey.isPressed();
        boolean right = mc.options != null && mc.options.rightKey.isPressed();
        boolean lmb = mc.options != null && mc.options.attackKey.isPressed();
        boolean rmb = mc.options != null && mc.options.useKey.isPressed();
        boolean jump = mc.options != null && mc.options.jumpKey.isPressed();

        boolean pushed = LeptonTheme.pushScaled(ctx, x, y, scale);
        int ox = pushed ? 0 : x;
        int oy = pushed ? 0 : y;

        // W
        drawKeycap(ctx, tr, ox + keySize + gap, oy, keySize, keySize, "W", fwd, accent);
        // A S D
        int r2y = oy + keySize + gap;
        drawKeycap(ctx, tr, ox, r2y, keySize, keySize, "A", left, accent);
        drawKeycap(ctx, tr, ox + keySize + gap, r2y, keySize, keySize, "S", back, accent);
        drawKeycap(ctx, tr, ox + (keySize + gap) * 2, r2y, keySize, keySize, "D", right, accent);
        // LMB / RMB
        int r3y = r2y + keySize + gap;
        int halfW = (baseW - gap) / 2;
        drawKeycap(ctx, tr, ox, r3y, halfW, mouseH, "LMB", lmb, accent);
        drawKeycap(ctx, tr, ox + halfW + gap, r3y, baseW - halfW - gap, mouseH, "RMB", rmb, accent);
        // Spacebar
        int r4y = r3y + mouseH + gap;
        drawSpaceKey(ctx, ox, r4y, baseW, spaceH, jump, accent);

        if (pushed) {
            LeptonTheme.popScaled(ctx);
        }
        return new Bounds(HudModule.KEYSTROKES, x, y, w, h, baseW, baseH, scale);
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
            boolean accent
    ) {
        int fill = active ? BG_KEY_ACTIVE : BG_KEY_IDLE;
        int border = active ? LeptonTheme.ACCENT_CYAN : (accent ? LeptonTheme.HUD_ACCENT_BORDER : LeptonTheme.HUD_CARD_BORDER);
        int fg = active ? FG_KEY_ACTIVE : LeptonTheme.TEXT_PRIMARY;
        LeptonTheme.drawModernCard(ctx, x, y, w, h, fill, border);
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
            boolean accent
    ) {
        int fill = active ? BG_KEY_ACTIVE : BG_KEY_IDLE;
        int border = active ? LeptonTheme.ACCENT_CYAN : (accent ? LeptonTheme.HUD_ACCENT_BORDER : LeptonTheme.HUD_CARD_BORDER);
        int barColor = active ? FG_KEY_ACTIVE : LeptonTheme.TEXT_MUTED;
        LeptonTheme.drawModernCard(ctx, x, y, w, h, fill, border);
        int barW = w / 2;
        int barX = x + (w - barW) / 2;
        int barY = y + h / 2;
        ctx.fill(barX, barY, barX + barW, barY + 1, barColor);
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
            try {
                ItemStack held = mc.player.getMainHandStack();
                if (held != null && !held.isEmpty()) {
                    items.add(held);
                }
            } catch (Throwable ignored) {
            }
        }

        float scale = LeptonHudConfig.clampScale(mod.scale);
        int border = accent ? LeptonTheme.HUD_ACCENT_BORDER : LeptonTheme.HUD_CARD_BORDER;

        if (items.isEmpty()) {
            if (!interactive) {
                return new Bounds(HudModule.ARMOR_STATUS, mod.x, mod.y, 0, 0, 0, 0, scale);
            }
            int baseW = 68;
            int baseH = 22;
            int w = Math.max(12, Math.round(baseW * scale));
            int h = Math.max(12, Math.round(baseH * scale));
            int x = clampX(mod.x, w, sw);
            int y = clampY(mod.y, h, sh);
            boolean pushed = LeptonTheme.pushScaled(ctx, x, y, scale);
            int ox = pushed ? 0 : x;
            int oy = pushed ? 0 : y;
            LeptonTheme.drawModernCard(ctx, ox, oy, baseW, baseH, LeptonTheme.HUD_CARD_BG_SOFT, border);
            LeptonTheme.drawCenteredTextWithShadow(ctx, tr, Text.literal("Armor"), ox + baseW / 2, oy + 7, LeptonTheme.TEXT_MUTED);
            if (pushed) {
                LeptonTheme.popScaled(ctx);
            }
            return new Bounds(HudModule.ARMOR_STATUS, x, y, w, h, baseW, baseH, scale);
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
                col = ratio > 0.5f ? COLOR_DUR_HIGH : (ratio > 0.2f ? COLOR_DUR_MED : COLOR_DUR_LOW);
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
        int w = Math.max(12, Math.round(baseW * scale));
        int h = Math.max(12, Math.round(baseH * scale));
        int x = clampX(mod.x, w, sw);
        int y = clampY(mod.y, h, sh);

        boolean pushed = LeptonTheme.pushScaled(ctx, x, y, scale);
        int ox = pushed ? 0 : x;
        int oy = pushed ? 0 : y;

        LeptonTheme.drawModernCard(ctx, ox, oy, baseW, baseH, LeptonTheme.HUD_CARD_BG, border);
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
            if (ratio >= 0.0f && maxTextW > 0) {
                int barW = Math.max(12, maxTextW);
                int fillW = Math.max(1, Math.round(barW * ratio));
                ctx.fill(ox + 25, ry + 15, ox + 25 + barW, ry + 16, 0x26FFFFFF);
                ctx.fill(ox + 25, ry + 15, ox + 25 + fillW, ry + 16, colors.get(i));
            }
        }

        if (pushed) {
            LeptonTheme.popScaled(ctx);
        }
        return new Bounds(HudModule.ARMOR_STATUS, x, y, w, h, baseW, baseH, scale);
    }

    public static int clampX(int x, int w, int sw) {
        return Math.max(2, Math.min(x, Math.max(2, sw - w - 2)));
    }

    public static int clampY(int y, int h, int sh) {
        return Math.max(2, Math.min(y, Math.max(2, sh - h - 2)));
    }

    private static String capitalize(String s) {
        if (s == null || s.isEmpty()) return "North";
        return Character.toUpperCase(s.charAt(0)) + s.substring(1).toLowerCase();
    }

    private static String prettifyId(String path) {
        if (path == null || path.isEmpty()) return "Unknown";
        String[] parts = path.split("_");
        StringBuilder sb = new StringBuilder(path.length());
        for (int i = 0; i < parts.length; i++) {
            if (parts[i].isEmpty()) continue;
            if (!sb.isEmpty()) sb.append(' ');
            sb.append(Character.toUpperCase(parts[i].charAt(0)));
            if (parts[i].length() > 1) {
                sb.append(parts[i].substring(1));
            }
        }
        return sb.toString();
    }
}
