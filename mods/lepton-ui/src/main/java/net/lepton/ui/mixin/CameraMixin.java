package net.lepton.ui.mixin;

import net.lepton.ui.freelook.FreelookController;
import net.minecraft.client.render.Camera;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.ModifyArgs;
import org.spongepowered.asm.mixin.injection.invoke.arg.Args;

/**
 * Overrides camera rotation arguments on all {@link Camera#setRotation(float, float)}
 * calls inside {@link Camera#update} (avoiding fragile {@code ordinal} offsets caused by
 * the minecart controller branch added in newer 1.21.x releases).
 *
 * Keeps {@code setPos} and third-person {@code clipToSpace} collision math intact so the
 * camera orbits cleanly around the player at the normal F5 distance.
 */
@Mixin(Camera.class)
public abstract class CameraMixin {
    @ModifyArgs(
            method = "update",
            at = @At(
                    value = "INVOKE",
                    target = "Lnet/minecraft/client/render/Camera;setRotation(FF)V"
            ),
            require = 0
    )
    private void lepton$overrideFreelookRotation(Args args) {
        if (FreelookController.isActive()) {
            args.set(0, FreelookController.getCameraYaw());
            args.set(1, FreelookController.getCameraPitch());
        }
    }
}
