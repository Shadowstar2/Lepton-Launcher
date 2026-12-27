package net.lepton.ui;

import net.minecraft.client.MinecraftClient;
import net.minecraft.client.gui.DrawContext;
import net.minecraft.client.gui.widget.ButtonWidget;
import net.minecraft.text.Text;

/**
 * Compact 28x28 dark-mode icon button for the top-right utility bar.
 */
public class LeptonIconButton extends ButtonWidget {
    public enum Icon {
        OPTIONS,
        MODS,
        RESOURCE_PACKS,
        LANGUAGE,
        ACCESSIBILITY
    }

    private final Icon icon;
    private final Text tooltipText;

    public LeptonIconButton(int x, int y, Icon icon, Text tooltipText, PressAction onPress) {
        super(x, y, 28, 28, tooltipText, onPress, DEFAULT_NARRATION_SUPPLIER);
        this.icon = icon;
        this.tooltipText = tooltipText;
    }

    @Override
    protected void renderWidget(DrawContext ctx, int mouseX, int mouseY, float delta) {
        boolean hovered = this.active && this.isHovered();
        int fill = hovered ? LeptonTheme.BG_SURFACE_HOVER : LeptonTheme.BG_SURFACE;
        int border = hovered ? LeptonTheme.BORDER_ACCENT : LeptonTheme.BORDER_SUBTLE;
        int fg = !this.active
                ? LeptonTheme.TEXT_DIM
                : (hovered ? LeptonTheme.ACCENT_CYAN : LeptonTheme.TEXT_PRIMARY);

        LeptonTheme.drawRoundedBox(ctx, this.getX(), this.getY(), this.width, this.height, fill, border);

        int cx = this.getX() + this.width / 2;
        int cy = this.getY() + this.height / 2;
        drawIcon(ctx, cx, cy, fg);

        if (hovered && this.tooltipText != null) {
            ctx.drawTooltip(MinecraftClient.getInstance().textRenderer, this.tooltipText, mouseX, mouseY);
        }
    }

    private void drawIcon(DrawContext ctx, int cx, int cy, int c) {
        switch (icon) {
            case OPTIONS -> {
                // Crisp minimal sliders icon.
                ctx.fill(cx - 5, cy - 3, cx + 5, cy - 2, c);
                ctx.fill(cx - 3, cy - 4, cx - 1, cy - 1, c);
                ctx.fill(cx - 5, cy + 2, cx + 5, cy + 3, c);
                ctx.fill(cx + 1, cy + 1, cx + 3, cy + 4, c);
            }
            case MODS -> {
                // 2x2 modular grid icon.
                ctx.fill(cx - 5, cy - 5, cx - 1, cy - 1, c);
                ctx.fill(cx + 1, cy - 5, cx + 5, cy - 1, c);
                ctx.fill(cx - 5, cy + 1, cx - 1, cy + 5, c);
                ctx.fill(cx + 1, cy + 1, cx + 5, cy + 5, c);
            }
            case RESOURCE_PACKS -> {
                // Layered stack icon.
                ctx.fill(cx - 5, cy - 4, cx + 5, cy - 2, c);
                ctx.fill(cx - 5, cy - 1, cx + 5, cy + 1, c);
                ctx.fill(cx - 5, cy + 2, cx + 5, cy + 4, c);
            }
            case LANGUAGE -> {
                // Minimal globe/grid icon.
                ctx.fill(cx - 5, cy - 5, cx + 5, cy - 4, c);
                ctx.fill(cx - 5, cy + 4, cx + 5, cy + 5, c);
                ctx.fill(cx - 5, cy - 5, cx - 4, cy + 5, c);
                ctx.fill(cx + 4, cy - 5, cx + 5, cy + 5, c);
                ctx.fill(cx - 5, cy, cx + 5, cy + 1, c);
                ctx.fill(cx, cy - 5, cx + 1, cy + 5, c);
            }
            case ACCESSIBILITY -> {
                // Minimal figure icon.
                ctx.fill(cx - 1, cy - 5, cx + 2, cy - 2, c);
                ctx.fill(cx - 5, cy - 1, cx + 6, cy, c);
                ctx.fill(cx - 1, cy, cx + 2, cy + 3, c);
                ctx.fill(cx - 3, cy + 3, cx - 1, cy + 6, c);
                ctx.fill(cx + 2, cy + 3, cx + 4, cy + 6, c);
            }
        }
    }
}
