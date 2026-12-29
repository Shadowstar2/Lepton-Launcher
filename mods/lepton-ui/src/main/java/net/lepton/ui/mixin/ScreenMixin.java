package net.lepton.ui.mixin;

import net.lepton.ui.hud.LeptonHudInteraction;
import net.minecraft.client.MinecraftClient;
import net.minecraft.client.gui.DrawContext;
import net.minecraft.client.gui.screen.ChatScreen;
import net.minecraft.client.gui.screen.GameMenuScreen;
import net.minecraft.client.gui.screen.Screen;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

/**
 * Enables direct drag-to-move and diagonal corner-to-scale on HUD modules inside
 * Chat and Pause screens only. Inventory renders HUD modules passively in the background
 * via {@link InGameHudMixin} so they are never editable or drawn on top of items/menus.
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
        if (!(self instanceof ChatScreen) && !(self instanceof GameMenuScreen)) {
            return;
        }
        MinecraftClient mc = MinecraftClient.getInstance();
        if (mc == null || mc.player == null || mc.world == null || mc.options.hudHidden) {
            return;
        }
        if (mc.mouse != null && mc.mouse.isCursorLocked()) {
            return;
        }
        LeptonHudInteraction.renderAndInteract(ctx, mc, mouseX, mouseY, false);
    }
}
