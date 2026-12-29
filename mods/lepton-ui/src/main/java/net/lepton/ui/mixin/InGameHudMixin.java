package net.lepton.ui.mixin;

import net.lepton.ui.freelook.FreelookController;
import net.lepton.ui.hud.LeptonHudRenderer;
import net.lepton.ui.hud.LeptonHudScreen;
import net.minecraft.client.MinecraftClient;
import net.minecraft.client.gui.DrawContext;
import net.minecraft.client.gui.hud.InGameHud;
import net.minecraft.client.gui.screen.ingame.InventoryScreen;
import net.minecraft.client.render.RenderTickCounter;
import org.lwjgl.glfw.GLFW;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.Unique;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

/**
 * Renders enabled Lepton QoL HUD modules and polls edge-triggered Right Shift
 * to open {@link LeptonHudScreen} without extra dependencies or keybind conflicts.
 */
@Mixin(InGameHud.class)
public abstract class InGameHudMixin {
    @Unique
    private boolean lepton$wasRightShiftDown = false;

    @Inject(method = "render", at = @At("TAIL"))
    private void lepton$renderHudAndPollMenu(
            DrawContext ctx,
            RenderTickCounter tickCounter,
            CallbackInfo ci
    ) {
        MinecraftClient mc = MinecraftClient.getInstance();
        if (mc == null || mc.getWindow() == null) {
            return;
        }

        boolean rshiftDown = false;
        try {
            long handle = mc.getWindow().getHandle();
            rshiftDown = GLFW.glfwGetKey(handle, GLFW.GLFW_KEY_RIGHT_SHIFT) == GLFW.GLFW_PRESS;
        } catch (Throwable ignored) {
        }

        boolean rshiftPressed = rshiftDown && !this.lepton$wasRightShiftDown;
        this.lepton$wasRightShiftDown = rshiftDown;

        if (rshiftPressed && mc.currentScreen == null && mc.player != null) {
            FreelookController.update(mc);
            mc.setScreen(new LeptonHudScreen());
            return;
        }

        FreelookController.update(mc);

        if (mc.player != null && !mc.options.hudHidden
                && (mc.currentScreen == null || mc.currentScreen instanceof InventoryScreen)) {
            if (mc.currentScreen == null) {
                LeptonHudRenderer.sampleClicks(mc);
            }
            LeptonHudRenderer.renderAll(ctx, mc, false, null);
        }
    }

    @Inject(
            method = "renderStatusEffectOverlay",
            at = @At("HEAD"),
            cancellable = true,
            require = 0
    )
    private void lepton$hideVanillaHudEffects(
            DrawContext ctx,
            RenderTickCounter tickCounter,
            CallbackInfo ci
    ) {
        if (net.lepton.ui.hud.LeptonHudConfig.get().potionEffects.enabled) {
            ci.cancel();
        }
    }
}
