package net.lepton.ui.mixin;

import net.lepton.ui.LeptonTheme;
import net.lepton.ui.hud.LeptonHudConfig;
import net.minecraft.client.MinecraftClient;
import net.minecraft.client.gui.DrawContext;
import net.minecraft.client.gui.hud.PlayerListHud;
import net.minecraft.scoreboard.Scoreboard;
import net.minecraft.scoreboard.ScoreboardObjective;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.Unique;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

/**
 * Scales the multiplayer Tab list cleanly around top-center so large server lists
 * stay compact and proportional to the active GUI scale (or the user's override).
 *
 * Uses {@link LeptonTheme#pushScaled} for full compatibility across Minecraft 1.21.4–1.21.11+.
 */
@Mixin(PlayerListHud.class)
public abstract class PlayerListHudMixin {
    @Unique
    private boolean lepton$tabPushed = false;

    @Inject(method = "render", at = @At("HEAD"), require = 0)
    private void lepton$pushTabScale(
            DrawContext ctx,
            int scaledWindowWidth,
            Scoreboard scoreboard,
            ScoreboardObjective objective,
            CallbackInfo ci
    ) {
        this.lepton$tabPushed = false;
        MinecraftClient mc = MinecraftClient.getInstance();
        if (mc == null || mc.getWindow() == null) {
            return;
        }
        double guiScale = mc.getWindow().getScaleFactor();
        float scale = LeptonHudConfig.get().effectiveTabScale(guiScale);
        if (Math.abs(scale - 1.0f) < 0.01f) {
            return;
        }
        // Keep top-center (scaledWindowWidth/2, 8) pinned while shrinking cleanly.
        float cx = scaledWindowWidth * 0.5f;
        float topY = 8.0f;
        float tx = cx * (1.0f - scale);
        float ty = topY * (1.0f - scale);
        this.lepton$tabPushed = LeptonTheme.pushScaled(ctx, tx, ty, scale);
    }

    @Inject(method = "render", at = @At("RETURN"), require = 0)
    private void lepton$popTabScale(
            DrawContext ctx,
            int scaledWindowWidth,
            Scoreboard scoreboard,
            ScoreboardObjective objective,
            CallbackInfo ci
    ) {
        if (this.lepton$tabPushed) {
            this.lepton$tabPushed = false;
            LeptonTheme.popScaled(ctx);
        }
    }
}
