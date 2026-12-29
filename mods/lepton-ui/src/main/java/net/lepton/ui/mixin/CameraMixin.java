package net.lepton.ui.mixin;

import net.lepton.ui.freelook.FreelookController;
import net.minecraft.client.render.Camera;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.ModifyVariable;

/**
 * Overrides yaw and pitch directly at {@link Camera#setRotation(float, float)}
 * ({@code method_19325(FF)V}) rather than targeting {@code Camera#update} whose first
 * parameter changed between Minecraft 1.21.4 ({@code BlockView}) and 1.21.11 ({@code World}).
 *
 * Keeps {@code setPos} and third-person {@code clipToSpace} collision math intact so the
 * camera orbits cleanly around the player at the normal F5 distance.
 */
@Mixin(Camera.class)
public abstract class CameraMixin {
    @ModifyVariable(
            method = "setRotation",
            at = @At("HEAD"),
            argsOnly = true,
            ordinal = 0,
            require = 0
    )
    private float lepton$overrideFreelookYaw(float yaw) {
        return FreelookController.isActive() ? FreelookController.getCameraYaw() : yaw;
    }

    @ModifyVariable(
            method = "setRotation",
            at = @At("HEAD"),
            argsOnly = true,
            ordinal = 1,
            require = 0
    )
    private float lepton$overrideFreelookPitch(float pitch) {
        return FreelookController.isActive() ? FreelookController.getCameraPitch() : pitch;
    }
}
