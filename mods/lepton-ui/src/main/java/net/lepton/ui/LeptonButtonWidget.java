package net.lepton.ui;

import net.minecraft.client.MinecraftClient;
import net.minecraft.client.font.TextRenderer;
import net.minecraft.client.gui.DrawContext;
import net.minecraft.client.gui.widget.ButtonWidget;
import net.minecraft.text.Text;

/**
 * Minimal dark-mode Lepton button matching the launcher UI (#161920, #262B36, #38BDF8 hover).
 */
public class LeptonButtonWidget extends ButtonWidget {
    private final boolean dangerHover;

    public LeptonButtonWidget(
            int x,
            int y,
            int width,
            int height,
            Text message,
            PressAction onPress,
            boolean dangerHover
    ) {
        super(x, y, width, height, message, onPress, DEFAULT_NARRATION_SUPPLIER);
        this.dangerHover = dangerHover;
    }

    @Override
    protected void renderWidget(DrawContext ctx, int mouseX, int mouseY, float delta) {
        boolean hovered = this.active && this.isHovered();
        int fill;
        int border;
        int textColor;

        if (!this.active) {
            fill = 0x8012151C;
            border = 0xFF1F2430;
            textColor = LeptonTheme.TEXT_DIM;
        } else if (dangerHover) {
            fill = hovered ? LeptonTheme.BG_QUIT_HOVER : LeptonTheme.BG_QUIT;
            border = hovered ? LeptonTheme.BORDER_QUIT_HOVER : LeptonTheme.BORDER_SUBTLE;
            textColor = hovered ? LeptonTheme.TEXT_QUIT_HOVER : LeptonTheme.TEXT_MUTED;
        } else {
            fill = hovered ? LeptonTheme.BG_SURFACE_HOVER : LeptonTheme.BG_SURFACE;
            border = hovered ? LeptonTheme.BORDER_ACCENT : LeptonTheme.BORDER_SUBTLE;
            textColor = LeptonTheme.TEXT_PRIMARY;
        }

        LeptonTheme.drawRoundedBox(ctx, this.getX(), this.getY(), this.width, this.height, fill, border);

        TextRenderer tr = MinecraftClient.getInstance().textRenderer;
        int textY = this.getY() + (this.height - tr.fontHeight) / 2 + 1;
        ctx.drawCenteredTextWithShadow(tr, this.getMessage(), this.getX() + this.width / 2, textY, textColor);
    }
}
