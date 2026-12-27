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
 * Lightweight dark-mode QoL HUD module renderer for Lepton UI.
 * Uses {@link LeptonTheme#drawTextWithShadow} for cross-version compatibility across
 * Minecraft 1.21.4 through 1.21.11+.
 */
public final class LeptonHudRenderer {
    // Axis colors matching dark-mode readability
    private static final int COLOR_X = 0xFFF87171;
    private static final int COLOR_Y = 0xFF4ADE80;
    private static final int COLOR_Z = 0xFF38BDF8;

    // Durability colors
    private static final int COLOR_DUR_HIGH = 0xFF4ADE80;
    private static final int COLOR_DUR_MED = 0xFFFBBF24;
    private static final int COLOR_DUR_LOW = 0xFFF87171;

    // Keystroke colors
    private static final int BG_KEY_IDLE = 0xCC161920;
    private static final int BG_KEY_ACTIVE = 0xEB38BDF8;
    private static final int FG_KEY_ACTIVE = 0xFF0A0E14;

    private static final EquipmentSlot[] ARMOR_SLOTS = {
            EquipmentSlot.HEAD,
            EquipmentSlot.CHEST,
            EquipmentSlot.LEGS,
            EquipmentSlot.FEET
    };

    public record Bounds(HudModule module, int x, int y, int width, int height) {
        public boolean contains(int mx, int my) {
            return mx >= x && mx < x + width && my >= y && my < y + height;
        }
    }

    private LeptonHudRenderer() {}

    /** Renders enabled HUD modules (or all modules with edit outlines when {@code editMode} is true). */
    public static List<Bounds> renderAll(DrawContext ctx, MinecraftClient mc, boolean editMode) {
        List<Bounds> allBounds = new ArrayList<>(4);
        if (mc == null || mc.textRenderer == null) {
            return allBounds;
        }
        LeptonHudConfig cfg = LeptonHudConfig.get();
        cfg.ensureDefaults();
        TextRenderer tr = mc.textRenderer;
        int sw = mc.getWindow().getScaledWidth();
        int sh = mc.getWindow().getScaledHeight();

        if (editMode || cfg.fps.enabled) {
            Bounds b = renderFps(ctx, mc, tr, cfg.fps, sw, sh, editMode);
            allBounds.add(b);
        }
        if (editMode || cfg.coordinates.enabled) {
            Bounds b = renderCoordinates(ctx, mc, tr, cfg.coordinates, sw, sh, editMode);
            allBounds.add(b);
        }
        if (editMode || cfg.keystrokes.enabled) {
            Bounds b = renderKeystrokes(ctx, mc, tr, cfg.keystrokes, sw, sh, editMode);
            allBounds.add(b);
        }
        if (editMode || cfg.armorStatus.enabled) {
            Bounds b = renderArmorStatus(ctx, mc, tr, cfg.armorStatus, sw, sh, editMode);
            allBounds.add(b);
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
            boolean editMode
    ) {
        String label = mc.getCurrentFps() + " FPS";
        int w = tr.getWidth(label) + 22;
        int h = 18;
        int x = clampX(mod.x, w, sw);
        int y = clampY(mod.y, h, sh);
        int border = editMode ? LeptonTheme.BORDER_ACCENT : LeptonTheme.BORDER_SUBTLE;

        LeptonTheme.drawRoundedBox(ctx, x, y, w, h, LeptonTheme.BG_PILL, border);
        ctx.fill(x + 7, y + 7, x + 11, y + 11, LeptonTheme.ACCENT_CYAN);
        LeptonTheme.drawTextWithShadow(ctx, tr, Text.literal(label), x + 15, y + 5, LeptonTheme.TEXT_PRIMARY);
        if (editMode) {
            drawEditTag(ctx, tr, x, y, "FPS", mod.enabled);
        }
        return new Bounds(HudModule.FPS, x, y, w, h);
    }

    private static Bounds renderCoordinates(
            DrawContext ctx,
            MinecraftClient mc,
            TextRenderer tr,
            ModuleConfig mod,
            int sw,
            int sh,
            boolean editMode
    ) {
        int px = 0, py = 0, pz = 0;
        String facing = "North";
        String biome = "Plains";

        if (mc.player != null) {
            BlockPos pos = mc.player.getBlockPos();
            px = pos.getX();
            py = pos.getY();
            pz = pos.getZ();
            String dir = mc.player.getHorizontalFacing().asString();
            facing = capitalize(dir);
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

        int line1W = tr.getWidth("X " + xVal);
        int line2W = tr.getWidth("Y " + yVal);
        int line3W = tr.getWidth("Z " + zVal);
        int metaW = tr.getWidth(meta);
        int w = Math.max(Math.max(line1W, line2W), Math.max(line3W, metaW)) + 16;
        int h = 54;
        int x = clampX(mod.x, w, sw);
        int y = clampY(mod.y, h, sh);
        int border = editMode ? LeptonTheme.BORDER_ACCENT : LeptonTheme.BORDER_SUBTLE;

        LeptonTheme.drawRoundedBox(ctx, x, y, w, h, LeptonTheme.BG_PILL, border);
        drawAxisRow(ctx, tr, x + 8, y + 6, "X", COLOR_X, xVal);
        drawAxisRow(ctx, tr, x + 8, y + 17, "Y", COLOR_Y, yVal);
        drawAxisRow(ctx, tr, x + 8, y + 28, "Z", COLOR_Z, zVal);
        LeptonTheme.drawTextWithShadow(ctx, tr, Text.literal(meta), x + 8, y + 40, LeptonTheme.TEXT_MUTED);

        if (editMode) {
            drawEditTag(ctx, tr, x, y, "Coordinates", mod.enabled);
        }
        return new Bounds(HudModule.COORDINATES, x, y, w, h);
    }

    private static void drawAxisRow(
            DrawContext ctx,
            TextRenderer tr,
            int x,
            int y,
            String axis,
            int axisColor,
            String value
    ) {
        LeptonTheme.drawTextWithShadow(ctx, tr, Text.literal(axis), x, y, axisColor);
        int offset = tr.getWidth(axis) + 5;
        LeptonTheme.drawTextWithShadow(ctx, tr, Text.literal(value), x + offset, y, LeptonTheme.TEXT_PRIMARY);
    }

    private static Bounds renderKeystrokes(
            DrawContext ctx,
            MinecraftClient mc,
            TextRenderer tr,
            ModuleConfig mod,
            int sw,
            int sh,
            boolean editMode
    ) {
        int keySize = 22;
        int gap = 2;
        int totalW = keySize * 3 + gap * 2;
        int mouseH = 18;
        int spaceH = 14;
        int totalH = keySize * 2 + gap * 3 + mouseH + spaceH;
        int x = clampX(mod.x, totalW, sw);
        int y = clampY(mod.y, totalH, sh);

        boolean fwd = mc.options != null && mc.options.forwardKey.isPressed();
        boolean left = mc.options != null && mc.options.leftKey.isPressed();
        boolean back = mc.options != null && mc.options.backKey.isPressed();
        boolean right = mc.options != null && mc.options.rightKey.isPressed();
        boolean lmb = mc.options != null && mc.options.attackKey.isPressed();
        boolean rmb = mc.options != null && mc.options.useKey.isPressed();
        boolean jump = mc.options != null && mc.options.jumpKey.isPressed();

        // W
        drawKeycap(ctx, tr, x + keySize + gap, y, keySize, keySize, "W", fwd, editMode);
        // A S D
        int row2Y = y + keySize + gap;
        drawKeycap(ctx, tr, x, row2Y, keySize, keySize, "A", left, editMode);
        drawKeycap(ctx, tr, x + keySize + gap, row2Y, keySize, keySize, "S", back, editMode);
        drawKeycap(ctx, tr, x + (keySize + gap) * 2, row2Y, keySize, keySize, "D", right, editMode);
        // LMB / RMB
        int row3Y = row2Y + keySize + gap;
        int halfW = (totalW - gap) / 2;
        drawKeycap(ctx, tr, x, row3Y, halfW, mouseH, "LMB", lmb, editMode);
        drawKeycap(ctx, tr, x + halfW + gap, row3Y, totalW - halfW - gap, mouseH, "RMB", rmb, editMode);
        // Spacebar
        int row4Y = row3Y + mouseH + gap;
        drawSpaceKey(ctx, x, row4Y, totalW, spaceH, jump, editMode);

        if (editMode) {
            drawEditTag(ctx, tr, x, y, "Keystrokes", mod.enabled);
        }
        return new Bounds(HudModule.KEYSTROKES, x, y, totalW, totalH);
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
            boolean editMode
    ) {
        int fill = active ? BG_KEY_ACTIVE : BG_KEY_IDLE;
        int border = (active || editMode) ? LeptonTheme.BORDER_ACCENT : LeptonTheme.BORDER_SUBTLE;
        int fg = active ? FG_KEY_ACTIVE : LeptonTheme.TEXT_PRIMARY;
        LeptonTheme.drawRoundedBox(ctx, x, y, w, h, fill, border);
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
            boolean editMode
    ) {
        int fill = active ? BG_KEY_ACTIVE : BG_KEY_IDLE;
        int border = (active || editMode) ? LeptonTheme.BORDER_ACCENT : LeptonTheme.BORDER_SUBTLE;
        int barColor = active ? FG_KEY_ACTIVE : LeptonTheme.TEXT_MUTED;
        LeptonTheme.drawRoundedBox(ctx, x, y, w, h, fill, border);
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
            boolean editMode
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

        if (items.isEmpty()) {
            if (!editMode) {
                return new Bounds(HudModule.ARMOR_STATUS, mod.x, mod.y, 0, 0);
            }
            int w = 68;
            int h = 24;
            int x = clampX(mod.x, w, sw);
            int y = clampY(mod.y, h, sh);
            LeptonTheme.drawRoundedBox(ctx, x, y, w, h, LeptonTheme.BG_PILL, LeptonTheme.BORDER_ACCENT);
            LeptonTheme.drawCenteredTextWithShadow(
                    ctx,
                    tr,
                    Text.literal("Armor Status"),
                    x + w / 2,
                    y + 8,
                    LeptonTheme.TEXT_MUTED
            );
            drawEditTag(ctx, tr, x, y, "Armor", mod.enabled);
            return new Bounds(HudModule.ARMOR_STATUS, x, y, w, h);
        }

        int rowH = 18;
        int maxTextW = 0;
        List<String> labels = new ArrayList<>(items.size());
        List<Integer> colors = new ArrayList<>(items.size());

        for (ItemStack stack : items) {
            String txt;
            int col;
            if (stack.isDamageable() && stack.getMaxDamage() > 0) {
                int remaining = Math.max(0, stack.getMaxDamage() - stack.getDamage());
                float ratio = (float) remaining / stack.getMaxDamage();
                txt = Integer.toString(remaining);
                col = ratio > 0.5f ? COLOR_DUR_HIGH : (ratio > 0.2f ? COLOR_DUR_MED : COLOR_DUR_LOW);
            } else {
                txt = stack.getCount() > 1 ? ("x" + stack.getCount()) : "";
                col = LeptonTheme.TEXT_MUTED;
            }
            labels.add(txt);
            colors.add(col);
            maxTextW = Math.max(maxTextW, tr.getWidth(txt));
        }

        int w = Math.max(26, 24 + (maxTextW > 0 ? maxTextW + 6 : 0));
        int h = items.size() * rowH + 6;
        int x = clampX(mod.x, w, sw);
        int y = clampY(mod.y, h, sh);
        int border = editMode ? LeptonTheme.BORDER_ACCENT : LeptonTheme.BORDER_SUBTLE;

        LeptonTheme.drawRoundedBox(ctx, x, y, w, h, LeptonTheme.BG_PILL, border);
        for (int i = 0; i < items.size(); i++) {
            int ry = y + 3 + i * rowH;
            try {
                ctx.drawItem(items.get(i), x + 4, ry + 1);
            } catch (Throwable ignored) {
            }
            String txt = labels.get(i);
            if (!txt.isEmpty()) {
                LeptonTheme.drawTextWithShadow(ctx, tr, Text.literal(txt), x + 23, ry + 5, colors.get(i));
            }
        }

        if (editMode) {
            drawEditTag(ctx, tr, x, y, "Armor", mod.enabled);
        }
        return new Bounds(HudModule.ARMOR_STATUS, x, y, w, h);
    }

    private static void drawEditTag(
            DrawContext ctx,
            TextRenderer tr,
            int x,
            int y,
            String name,
            boolean enabled
    ) {
        String tag = enabled ? name : (name + " (off)");
        int tagY = Math.max(1, y - 10);
        int color = enabled ? LeptonTheme.ACCENT_CYAN : LeptonTheme.TEXT_DIM;
        LeptonTheme.drawTextWithShadow(ctx, tr, Text.literal(tag), x + 2, tagY, color);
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
