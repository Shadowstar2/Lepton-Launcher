package net.lepton.ui.mixin;

import net.lepton.ui.freelook.FreelookController;
import net.minecraft.client.render.Camera;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.Shadow;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Redirect;

/**
 * Overrides camera rotation with Freelook orbit angles during {@link Camera#update}
 * while preserving normal third-person collision and distance behavior.
 */
@Mixin(Camera.class)
public abstract class CameraMixin {
    @Shadow
    protected abstract void setRotation(float yaw, float pitch);

    @Redirect(
            method = "update",
            at = @At(
                    value = "INVOKE",
                    target = "Lnet/minecraft/client/render/Camera;setRotation(FF)V",
                    ordinal = 0
            ),
            require = 0
    )
    private void lepton$overrideFreelookRotation(Camera self, float yaw, float pitch) {
        if (FreelookController.isActive()) {
            this.setRotation(FreelookController.getCameraYaw(), FreelookController.getCameraPitch());
        } else {
            this.setRotation(yaw, pitch);
        }
    }
}
