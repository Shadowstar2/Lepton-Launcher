package net.lepton.ui;

import net.minecraft.client.font.TextRenderer;
import net.minecraft.client.gui.DrawContext;
import net.minecraft.text.Text;

/**
 * Plain data struct representing a Lepton title screen button or top-bar icon button.
 *
 * Intentionally does NOT extend {@code ButtonWidget}, {@code PressableWidget}, or
 * {@code ClickableWidget} so {@code lepton-ui} stays binary-compatible across Minecraft
 * releases (e.g., 1.21.4 through 1.21.11+).
 */
public final class LeptonButton {
    public enum Kind {
        TEXT,
        TEXT_DANGER,
        ICON_OPTIONS,
        ICON_MODS,
        ICON_SHADERS,
        ICON_RESOURCE_PACKS,
        ICON_LANGUAGE,
        ICON_ACCESSIBILITY
    }

    public final int x;
    public final int y;
    public final int width;
    public final int height;
    public final Kind kind;
    public final String label;
    public final boolean enabled;
    public final Runnable onClick;

    public LeptonButton(
            int x,
            int y,
            int width,
            int height,
            Kind kind,
            String label,
            boolean enabled,
            Runnable onClick
    ) {
        this.x = x;
        this.y = y;
        this.width = width;
        this.height = height;
        this.kind = kind;
        this.label = label;
        this.enabled = enabled;
        this.onClick = onClick;
    }

    public boolean contains(int mouseX, int mouseY) {
        return mouseX >= x && mouseX < x + width && mouseY >= y && mouseY < y + height;
    }

    public void render(DrawContext ctx, TextRenderer tr, int mouseX, int mouseY) {
        boolean hovered = enabled && contains(mouseX, mouseY);
        int fill;
        int border;
        int fg;

        if (!enabled) {
            fill = 0x8012151C;
            border = 0xFF1F2430;
            fg = LeptonTheme.TEXT_DIM;
        } else if (kind == Kind.TEXT_DANGER) {
            fill = hovered ? LeptonTheme.BG_QUIT_HOVER : LeptonTheme.BG_QUIT;
            border = hovered ? LeptonTheme.BORDER_QUIT_HOVER : LeptonTheme.BORDER_SUBTLE;
            fg = hovered ? LeptonTheme.TEXT_QUIT_HOVER : LeptonTheme.TEXT_MUTED;
        } else {
            fill = hovered ? LeptonTheme.BG_SURFACE_HOVER : LeptonTheme.BG_SURFACE;
            border = hovered ? LeptonTheme.BORDER_ACCENT : LeptonTheme.BORDER_SUBTLE;
            fg = isIcon() && hovered ? LeptonTheme.ACCENT_CYAN : LeptonTheme.TEXT_PRIMARY;
        }

        LeptonTheme.drawRoundedBox(ctx, x, y, width, height, fill, border);

        if (isIcon()) {
            int cx = x + width / 2;
            int cy = y + height / 2;
            drawIcon(ctx, cx, cy, fg);
        } else {
            int textY = y + (height - tr.fontHeight) / 2 + 1;
            LeptonTheme.drawCenteredTextWithShadow(ctx, tr, Text.literal(label), x + width / 2, textY, fg);
        }
    }

    public boolean isIcon() {
        return kind != Kind.TEXT && kind != Kind.TEXT_DANGER;
    }

    /** Crisp compact vector glyphs sized for 22x22 top-right utility buttons. */
    private void drawIcon(DrawContext ctx, int cx, int cy, int c) {
        switch (kind) {
            case ICON_OPTIONS -> {
                ctx.fill(cx - 4, cy - 2, cx + 4, cy - 1, c);
                ctx.fill(cx - 2, cy - 3, cx, cy, c);
                ctx.fill(cx - 4, cy + 2, cx + 4, cy + 3, c);
                ctx.fill(cx + 1, cy + 1, cx + 3, cy + 4, c);
            }
            case ICON_MODS -> {
                ctx.fill(cx - 4, cy - 4, cx - 1, cy - 1, c);
                ctx.fill(cx + 1, cy - 4, cx + 4, cy - 1, c);
                ctx.fill(cx - 4, cy + 1, cx - 1, cy + 4, c);
                ctx.fill(cx + 1, cy + 1, cx + 4, cy + 4, c);
            }
            case ICON_SHADERS -> {
                // Crisp 4-point sparkle/sun glyph for Iris shaders.
                ctx.fill(cx, cy - 4, cx + 1, cy + 5, c);
                ctx.fill(cx - 4, cy, cx + 5, cy + 1, c);
                ctx.fill(cx - 2, cy - 2, cx + 3, cy + 3, c);
            }
            case ICON_RESOURCE_PACKS -> {
                ctx.fill(cx - 4, cy - 3, cx + 4, cy - 2, c);
                ctx.fill(cx - 4, cy, cx + 4, cy + 1, c);
                ctx.fill(cx - 4, cy + 3, cx + 4, cy + 4, c);
            }
            case ICON_LANGUAGE -> {
                ctx.fill(cx - 4, cy - 4, cx + 4, cy - 3, c);
                ctx.fill(cx - 4, cy + 3, cx + 4, cy + 4, c);
                ctx.fill(cx - 4, cy - 4, cx - 3, cy + 4, c);
                ctx.fill(cx + 3, cy - 4, cx + 4, cy + 4, c);
                ctx.fill(cx - 4, cy, cx + 4, cy + 1, c);
                ctx.fill(cx, cy - 4, cx + 1, cy + 4, c);
            }
            case ICON_ACCESSIBILITY -> {
                ctx.fill(cx - 1, cy - 4, cx + 2, cy - 2, c);
                ctx.fill(cx - 4, cy - 1, cx + 5, cy, c);
                ctx.fill(cx - 1, cy, cx + 2, cy + 2, c);
                ctx.fill(cx - 2, cy + 2, cx - 1, cy + 5, c);
                ctx.fill(cx + 2, cy + 2, cx + 3, cy + 5, c);
            }
            default -> {}
        }
    }
}
