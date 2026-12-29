package net.lepton.ui.mixin;

import net.lepton.ui.hud.LeptonHudConfig;
import net.minecraft.client.gui.DrawContext;
import net.minecraft.client.gui.screen.ingame.StatusEffectsDisplay;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

/**
 * Suppresses vanilla Minecraft's large inventory {@link StatusEffectsDisplay} panel whenever
 * Lepton's compact, scalable {@code Potion Effects} HUD module is enabled, preventing
 * duplicate potion cards and screen clutter.
 *
 * Uses {@code require = 0} so future MC signature changes never break startup.
 */
@Mixin(StatusEffectsDisplay.class)
public abstract class StatusEffectsDisplayMixin {
    @Inject(method = "drawStatusEffects(Lnet/minecraft/client/gui/DrawContext;II)V", at = @At("HEAD"), cancellable = true, require = 0)
    private void lepton$hideVanillaInventoryEffects(
            DrawContext ctx,
            int mouseX,
            int mouseY,
            CallbackInfo ci
    ) {
        if (LeptonHudConfig.get().potionEffects.enabled) {
            ci.cancel();
        }
    }
}
