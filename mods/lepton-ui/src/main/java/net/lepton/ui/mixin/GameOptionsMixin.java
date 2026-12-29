package net.lepton.ui.mixin;

import net.lepton.ui.freelook.FreelookController;
import net.minecraft.client.option.GameOptions;
import net.minecraft.client.option.KeyBinding;
import org.spongepowered.asm.mixin.Final;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.Mutable;
import org.spongepowered.asm.mixin.Shadow;
import org.spongepowered.asm.mixin.Unique;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

/**
 * Registers the Freelook keybinding directly into {@link GameOptions#allKeys} before
 * {@code options.txt} is loaded so it is rebindable in Minecraft Controls without Fabric API.
 */
@Mixin(GameOptions.class)
public abstract class GameOptionsMixin {
    @Shadow
    @Final
    @Mutable
    public KeyBinding[] allKeys;

    @Unique
    private boolean lepton$keyRegistered = false;

    @Inject(method = "load", at = @At("HEAD"), require = 0)
    private void lepton$registerFreelookKey(CallbackInfo ci) {
        if (!this.lepton$keyRegistered && this.allKeys != null) {
            this.lepton$keyRegistered = true;
            this.allKeys = FreelookController.appendKeyBinding(this.allKeys);
        }
    }
}
