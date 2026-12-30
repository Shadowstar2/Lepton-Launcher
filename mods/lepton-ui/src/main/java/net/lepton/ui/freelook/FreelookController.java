package net.lepton.ui.freelook;

import net.lepton.ui.hud.LeptonHudConfig;
import net.minecraft.client.MinecraftClient;
import net.minecraft.client.option.GameOptions;
import net.minecraft.client.option.KeyBinding;
import net.minecraft.client.option.Perspective;
import net.minecraft.client.util.InputUtil;
import net.minecraft.util.Identifier;
import net.minecraft.util.math.MathHelper;
import org.lwjgl.glfw.GLFW;

import java.lang.reflect.Constructor;
import java.lang.reflect.Field;
import java.lang.reflect.Method;
import java.lang.reflect.Modifier;
import java.util.Arrays;
import java.util.Locale;

/**
 * Strictly client-side hold-to-use Freelook (Perspective) camera controller.
 * Keeps the player's actual yaw, pitch, body direction, and movement direction locked
 * while temporarily orbiting in third-person back view.
 *
 * Registers a vanilla {@link KeyBinding} (default {@code Left Alt}) without Fabric API,
 * using constructor reflection so it works across both Minecraft 1.21.4–1.21.8 ({@code String}
 * category) and 1.21.9+ / 1.21.11+ ({@code KeyBinding.Category}).
 */
public final class FreelookController {
    private static final String KEY_TRANSLATION = "key.lepton-ui.freelook";
    private static final String LEGACY_CATEGORY = "category.lepton-ui";

    private static volatile KeyBinding keyBinding = null;
    private static boolean active = false;
    private static boolean wasKeyDown = false;
    private static float cameraYaw = 0.0f;
    private static float cameraPitch = 0.0f;
    private static Perspective previousPerspective = Perspective.FIRST_PERSON;

    private FreelookController() {}

    /** Registers the Freelook keybind inside {@link GameOptions#allKeys} once before options load. */
    public static KeyBinding[] appendKeyBinding(KeyBinding[] existing) {
        if (keyBinding == null) {
            keyBinding = createKeyBinding();
        }
        if (keyBinding == null) {
            return existing;
        }
        for (KeyBinding kb : existing) {
            if (kb == keyBinding || (kb != null && KEY_TRANSLATION.equals(kb.getTranslationKey()))) {
                return existing;
            }
        }
        KeyBinding[] expanded = Arrays.copyOf(existing, existing.length + 1);
        expanded[existing.length] = keyBinding;
        return expanded;
    }

    private static KeyBinding createKeyBinding() {
        for (Constructor<?> ctor : KeyBinding.class.getConstructors()) {
            Class<?>[] p = ctor.getParameterTypes();
            if (p.length == 4
                    && p[0] == String.class
                    && p[1] == InputUtil.Type.class
                    && p[2] == int.class) {
                try {
                    Object categoryArg;
                    if (p[3] == String.class) {
                        categoryArg = LEGACY_CATEGORY;
                    } else {
                        categoryArg = resolveCategoryObject(p[3]);
                    }
                    if (categoryArg != null) {
                        return (KeyBinding) ctor.newInstance(
                                KEY_TRANSLATION,
                                InputUtil.Type.KEYSYM,
                                GLFW.GLFW_KEY_LEFT_ALT,
                                categoryArg
                        );
                    }
                } catch (Throwable ignored) {
                }
            }
        }
        return null;
    }

    private static Object resolveCategoryObject(Class<?> categoryClass) {
        // Prefer registering our own "lepton-ui:controls" category via static (Identifier) -> Category.
        for (Method m : categoryClass.getMethods()) {
            if (Modifier.isStatic(m.getModifiers())
                    && m.getParameterCount() == 1
                    && m.getParameterTypes()[0] == Identifier.class
                    && categoryClass.isAssignableFrom(m.getReturnType())) {
                try {
                    Object created = m.invoke(null, Identifier.of("lepton-ui", "controls"));
                    if (created != null) {
                        return created;
                    }
                } catch (Throwable ignored) {
                }
            }
        }
        // Fallback: reuse the last public static Category constant (typically MISC).
        Object fallback = null;
        for (Field f : categoryClass.getFields()) {
            if (Modifier.isStatic(f.getModifiers()) && categoryClass.isAssignableFrom(f.getType())) {
                try {
                    Object val = f.get(null);
                    if (val != null) {
                        fallback = val;
                    }
                } catch (Throwable ignored) {
                }
            }
        }
        return fallback;
    }

    /** Updates Freelook hold/toggle state every rendered frame and restores perspective cleanly on exit. */
    public static void update(MinecraftClient mc) {
        if (mc == null || mc.options == null) {
            return;
        }
        LeptonHudConfig cfg = LeptonHudConfig.get();
        boolean canUse = cfg.freelook.enabled
                && mc.player != null
                && mc.world != null
                && mc.currentScreen == null;

        boolean keyDown = canUse && isKeyHeld(mc);
        boolean keyPressed = keyDown && !wasKeyDown;
        wasKeyDown = keyDown;

        boolean shouldBeActive;
        if (!canUse) {
            shouldBeActive = false;
        } else if (cfg.freelookToggleMode) {
            shouldBeActive = keyPressed ? !active : active;
        } else {
            shouldBeActive = keyDown;
        }

        if (shouldBeActive && !active) {
            previousPerspective = mc.options.getPerspective();
            cameraYaw = mc.player.getYaw();
            cameraPitch = MathHelper.clamp(mc.player.getPitch(), -90.0f, 90.0f);
            mc.options.setPerspective(Perspective.THIRD_PERSON_BACK);
            active = true;
        } else if (!shouldBeActive && active) {
            active = false;
            if (previousPerspective != null) {
                mc.options.setPerspective(previousPerspective);
            }
        }
    }

    private static boolean isKeyHeld(MinecraftClient mc) {
        if (keyBinding != null) {
            try {
                if (keyBinding.isPressed()) {
                    return true;
                }
            } catch (Throwable ignored) {
            }
            return false;
        }
        // Fallback if KeyBinding constructor reflection ever fails.
        try {
            return mc.getWindow() != null
                    && GLFW.glfwGetKey(mc.getWindow().getHandle(), GLFW.GLFW_KEY_LEFT_ALT) == GLFW.GLFW_PRESS;
        } catch (Throwable ignored) {
            return false;
        }
    }

    public static boolean isActive() {
        return active;
    }

    public static float getCameraYaw() {
        return cameraYaw;
    }

    public static float getCameraPitch() {
        return cameraPitch;
    }

    /** Redirects vanilla mouse deltas (already scaled by sensitivity & invert-Y) into camera orbit angles. */
    public static void addLookDelta(double cursorDeltaX, double cursorDeltaY) {
        LeptonHudConfig cfg = LeptonHudConfig.get();
        float sens = LeptonHudConfig.clampFreelookSensitivity(cfg.freelookSensitivity);
        float ySign = cfg.freelookInvertY ? -1.0f : 1.0f;
        cameraPitch = MathHelper.clamp(cameraPitch + (float) (cursorDeltaY * 0.15) * sens * ySign, -90.0f, 90.0f);
        cameraYaw += (float) (cursorDeltaX * 0.15) * sens;
    }

    /** Returns a compact uppercase display badge for the currently bound Freelook key. */
    public static String getBoundKeyLabel() {
        if (keyBinding == null) {
            return "LALT";
        }
        try {
            String raw = keyBinding.getBoundKeyLocalizedText().getString();
            if (raw == null || raw.isBlank()) {
                return "NONE";
            }
            String upper = raw.trim().toUpperCase(Locale.ROOT);
            return switch (upper) {
                case "LEFT ALT" -> "LALT";
                case "RIGHT ALT" -> "RALT";
                case "LEFT SHIFT" -> "LSHIFT";
                case "RIGHT SHIFT" -> "RSHIFT";
                case "LEFT CONTROL" -> "LCTRL";
                case "RIGHT CONTROL" -> "RCTRL";
                default -> upper.length() > 7 ? upper.substring(0, 7) : upper;
            };
        } catch (Throwable ignored) {
            return "LALT";
        }
    }
}
