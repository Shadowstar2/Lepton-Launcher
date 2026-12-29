package net.lepton.ui.mixin;

import net.lepton.ui.freelook.FreelookController;
import net.minecraft.client.MinecraftClient;
import net.minecraft.entity.Entity;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

/**
 * Redirects local player mouse-look deltas into {@link FreelookController} while Freelook
 * is held so the player's actual yaw, pitch, body direction, and movement remain locked.
 */
@Mixin(Entity.class)
public abstract class EntityMixin {
    @Inject(method = "changeLookDirection", at = @At("HEAD"), cancellable = true, require = 0)
    private void lepton$redirectLookDirection(double cursorDeltaX, double cursorDeltaY, CallbackInfo ci) {
        if (!FreelookController.isActive()) {
            return;
        }
        MinecraftClient mc = MinecraftClient.getInstance();
        if (mc != null && (Object) this == mc.player) {
            FreelookController.addLookDelta(cursorDeltaX, cursorDeltaY);
            ci.cancel();
        }
    }
}
