package net.lepton.ui.mixin;

import net.lepton.ui.hud.LeptonHudInteraction;
import net.minecraft.client.MinecraftClient;
import net.minecraft.client.gui.DrawContext;
import net.minecraft.client.gui.screen.ChatScreen;
import net.minecraft.client.gui.screen.GameMenuScreen;
import net.minecraft.client.gui.screen.Screen;
import net.minecraft.client.gui.screen.ingame.InventoryScreen;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

/**
 * Enables direct drag-to-move and diagonal corner-to-scale on HUD modules whenever the
 * cursor is free inside Chat, Pause, or Inventory without requiring an {@code Edit HUD} mode.
 */
@Mixin(Screen.class)
public abstract class ScreenMixin {
    @Inject(method = "render", at = @At("TAIL"))
    private void lepton$renderDirectHudControls(
            DrawContext ctx,
            int mouseX,
            int mouseY,
            float delta,
            CallbackInfo ci
    ) {
        Object self = this;
        boolean supported = self instanceof ChatScreen
                || self instanceof GameMenuScreen
                || self instanceof InventoryScreen;
        if (!supported) {
            return;
        }
        MinecraftClient mc = MinecraftClient.getInstance();
        if (mc == null || mc.player == null || mc.world == null || mc.options.hudHidden) {
            return;
        }
        if (mc.mouse != null && mc.mouse.isCursorLocked()) {
            return;
        }
        // Don't intercept drags while the player is holding an item stack in their inventory.
        boolean holdingItem = false;
        if (self instanceof InventoryScreen inv) {
            try {
                holdingItem = !inv.getScreenHandler().getCursorStack().isEmpty();
            } catch (Throwable ignored) {
            }
        }
        LeptonHudInteraction.renderAndInteract(ctx, mc, mouseX, mouseY, holdingItem);
    }
}
