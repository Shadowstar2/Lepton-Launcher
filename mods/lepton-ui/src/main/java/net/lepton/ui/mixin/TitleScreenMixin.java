package net.lepton.ui.mixin;

import net.fabricmc.loader.api.FabricLoader;
import net.lepton.ui.LeptonButton;
import net.lepton.ui.LeptonTheme;
import net.minecraft.client.MinecraftClient;
import net.minecraft.client.gui.DrawContext;
import net.minecraft.client.gui.screen.Screen;
import net.minecraft.client.gui.screen.TitleScreen;
import net.minecraft.client.gui.screen.multiplayer.MultiplayerScreen;
import net.minecraft.client.gui.screen.option.AccessibilityOptionsScreen;
import net.minecraft.client.gui.screen.option.LanguageOptionsScreen;
import net.minecraft.client.gui.screen.option.OptionsScreen;
import net.minecraft.client.gui.screen.pack.PackScreen;
import net.minecraft.client.gui.screen.world.SelectWorldScreen;
import net.minecraft.client.realms.gui.screen.RealmsMainScreen;
import net.minecraft.text.Text;
import net.minecraft.util.Identifier;
import org.lwjgl.glfw.GLFW;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.Unique;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

import java.lang.reflect.Method;
import java.util.ArrayList;
import java.util.List;
import java.util.function.Function;
import java.util.function.Supplier;

/**
 * Version-resilient dark-mode TitleScreen replacement for Lepton Launcher.
 *
 * Avoids subclassing {@code ButtonWidget}/{@code PressableWidget} and avoids hooking
 * {@code mouseClicked} directly (which changed signature in 1.21.9+/1.21.11).
 * All buttons are plain {@link LeptonButton} structs drawn and hit-tested directly.
 */
@Mixin(TitleScreen.class)
public abstract class TitleScreenMixin extends Screen {
    @Unique
    private static final Identifier LEPTON_ICON = Identifier.of("lepton-ui", "icon.png");

    @Unique
    private static final int BUTTON_WIDTH = 220;
    @Unique
    private static final int BUTTON_HEIGHT = 24;
    @Unique
    private static final int BUTTON_GAP = 6;

    @Unique
    private final List<LeptonButton> lepton$buttons = new ArrayList<>();

    @Unique
    private boolean lepton$wasLeftDown = false;

    @Unique
    private String lepton$cachedVersion = "1.21.x";

    @Unique
    private boolean lepton$logoDrawResolved = false;

    @Unique
    private Method lepton$drawTexMethod = null;

    @Unique
    private Object lepton$drawTexLayerArg = null;

    protected TitleScreenMixin(Text title) {
        super(title);
    }

    @Inject(method = "init", at = @At("TAIL"))
    private void lepton$buildCustomLayout(CallbackInfo ci) {
        MinecraftClient mc = this.client;
        if (mc == null) {
            return;
        }

        // Remove all default vanilla buttons/logo controls.
        this.clearChildren();
        this.lepton$buttons.clear();
        this.lepton$wasLeftDown = lepton$isLeftMouseDown(mc);
        this.lepton$cachedVersion = lepton$resolveMcVersion();

        // Top-right compact utility icon bar (22x22 buttons, tight 4px gap).
        int iconSize = 22;
        int iconGap = 4;
        int topY = 10;
        int rightX = this.width - 10 - iconSize;

        lepton$buttons.add(new LeptonButton(
                rightX,
                topY,
                iconSize,
                iconSize,
                LeptonButton.Kind.ICON_ACCESSIBILITY,
                "Accessibility",
                true,
                () -> lepton$safeSetScreen(mc, () -> new AccessibilityOptionsScreen(this, mc.options))
        ));
        rightX -= (iconSize + iconGap);

        lepton$buttons.add(new LeptonButton(
                rightX,
                topY,
                iconSize,
                iconSize,
                LeptonButton.Kind.ICON_LANGUAGE,
                "Language",
                true,
                () -> lepton$safeSetScreen(mc, () -> new LanguageOptionsScreen(this, mc.options, mc.getLanguageManager()))
        ));
        rightX -= (iconSize + iconGap);

        lepton$buttons.add(new LeptonButton(
                rightX,
                topY,
                iconSize,
                iconSize,
                LeptonButton.Kind.ICON_RESOURCE_PACKS,
                "Resource Packs",
                true,
                () -> lepton$safeSetScreen(mc, () -> new PackScreen(
                        mc.getResourcePackManager(),
                        manager -> {
                            mc.options.refreshResourcePacks(manager);
                            mc.setScreen(this);
                        },
                        mc.getResourcePackDir(),
                        Text.translatable("resourcePack.title")
                ))
        ));
        rightX -= (iconSize + iconGap);

        // Conditional Shaders button when Iris is installed.
        if (FabricLoader.getInstance().isModLoaded("iris")) {
            lepton$buttons.add(new LeptonButton(
                    rightX,
                    topY,
                    iconSize,
                    iconSize,
                    LeptonButton.Kind.ICON_SHADERS,
                    "Shaders",
                    true,
                    () -> lepton$openIrisShaders(mc)
            ));
            rightX -= (iconSize + iconGap);
        }

        boolean modMenuLoaded = FabricLoader.getInstance().isModLoaded("modmenu");
        lepton$buttons.add(new LeptonButton(
                rightX,
                topY,
                iconSize,
                iconSize,
                LeptonButton.Kind.ICON_MODS,
                modMenuLoaded ? "Mods" : "Mods (install Mod Menu)",
                modMenuLoaded,
                () -> lepton$openModMenu(mc)
        ));
        rightX -= (iconSize + iconGap);

        lepton$buttons.add(new LeptonButton(
                rightX,
                topY,
                iconSize,
                iconSize,
                LeptonButton.Kind.ICON_OPTIONS,
                "Options",
                true,
                () -> lepton$safeSetScreen(mc, () -> new OptionsScreen(this, mc.options))
        ));

        // Center stack shifted higher for balanced vertical breathing room.
        int centerX = this.width / 2 - BUTTON_WIDTH / 2;
        int startY = lepton$stackStartY();

        lepton$buttons.add(new LeptonButton(
                centerX,
                startY,
                BUTTON_WIDTH,
                BUTTON_HEIGHT,
                LeptonButton.Kind.TEXT,
                "Singleplayer",
                true,
                () -> lepton$safeSetScreen(mc, () -> new SelectWorldScreen(this))
        ));

        lepton$buttons.add(new LeptonButton(
                centerX,
                startY + (BUTTON_HEIGHT + BUTTON_GAP),
                BUTTON_WIDTH,
                BUTTON_HEIGHT,
                LeptonButton.Kind.TEXT,
                "Multiplayer",
                true,
                () -> lepton$safeSetScreen(mc, () -> new MultiplayerScreen(this))
        ));

        lepton$buttons.add(new LeptonButton(
                centerX,
                startY + (BUTTON_HEIGHT + BUTTON_GAP) * 2,
                BUTTON_WIDTH,
                BUTTON_HEIGHT,
                LeptonButton.Kind.TEXT,
                "Realms",
                true,
                () -> lepton$safeSetScreen(mc, () -> new RealmsMainScreen(this))
        ));

        lepton$buttons.add(new LeptonButton(
                centerX,
                startY + (BUTTON_HEIGHT + BUTTON_GAP) * 3 + 12,
                BUTTON_WIDTH,
                BUTTON_HEIGHT,
                LeptonButton.Kind.TEXT_DANGER,
                "Quit Game",
                true,
                mc::scheduleStop
        ));
    }

    @Inject(method = "render", at = @At("HEAD"), cancellable = true)
    private void lepton$renderCustomScreen(DrawContext ctx, int mouseX, int mouseY, float delta, CallbackInfo ci) {
        ci.cancel();
        MinecraftClient mc = this.client;
        if (mc == null) {
            return;
        }

        // Edge-triggered left click polling avoids version-sensitive mouseClicked mixins.
        boolean leftDown = lepton$isLeftMouseDown(mc);
        if (leftDown && !this.lepton$wasLeftDown) {
            lepton$handleClick(mouseX, mouseY);
        }
        this.lepton$wasLeftDown = leftDown;

        // Softly darkened live Minecraft panorama background.
        try {
            this.renderPanoramaBackground(ctx, delta);
        } catch (Throwable ignored) {
            ctx.fill(0, 0, this.width, this.height, 0xFF0F1115);
        }
        ctx.fillGradient(0, 0, this.width, this.height, LeptonTheme.SCRIM_TOP, LeptonTheme.SCRIM_BOTTOM);

        // Top-left minimal player pill.
        String username = mc.getSession() != null ? mc.getSession().getUsername() : "Player";
        int pillPadX = 10;
        int nameW = this.textRenderer.getWidth(username);
        int pillW = nameW + 30;
        int pillH = 24;
        int pillX = 14;
        int pillY = 14;
        LeptonTheme.drawRoundedBox(ctx, pillX, pillY, pillW, pillH, LeptonTheme.BG_PILL, LeptonTheme.BORDER_SUBTLE);
        ctx.fill(pillX + pillPadX, pillY + 9, pillX + pillPadX + 6, pillY + 15, LeptonTheme.ACCENT_CYAN);
        LeptonTheme.drawTextWithShadow(
                ctx,
                this.textRenderer,
                Text.literal(username),
                pillX + pillPadX + 12,
                pillY + 8,
                LeptonTheme.TEXT_PRIMARY
        );

        // Center Lepton emblem + wordmark positioned cleanly above the shifted button stack.
        int iconSize = 48;
        int brandTopY = lepton$stackStartY() - 80;
        int iconX = this.width / 2 - iconSize / 2;
        lepton$drawLogo(ctx, iconX, brandTopY, iconSize);
        LeptonTheme.drawCenteredTextWithShadow(
                ctx,
                this.textRenderer,
                Text.literal("LEPTON"),
                this.width / 2,
                brandTopY + iconSize + 8,
                LeptonTheme.TEXT_PRIMARY
        );

        // Render plain button structs and draw hovered icon tooltip last.
        String tooltip = null;
        for (LeptonButton button : this.lepton$buttons) {
            button.render(ctx, this.textRenderer, mouseX, mouseY);
            if (button.isIcon() && button.contains(mouseX, mouseY)) {
                tooltip = button.label;
            }
        }
        if (tooltip != null) {
            lepton$drawTooltipSafe(ctx, Text.literal(tooltip), mouseX, mouseY);
        }

        // Minimal centered bottom footer (no copyright sprawl).
        String footer = "Lepton \u2022 Minecraft " + this.lepton$cachedVersion + " (Fabric)";
        LeptonTheme.drawCenteredTextWithShadow(
                ctx,
                this.textRenderer,
                Text.literal(footer),
                this.width / 2,
                this.height - 18,
                LeptonTheme.TEXT_DIM
        );
    }

    @Unique
    private void lepton$handleClick(int mouseX, int mouseY) {
        for (LeptonButton button : this.lepton$buttons) {
            if (button.enabled && button.contains(mouseX, mouseY)) {
                LeptonTheme.playButtonClick(MinecraftClient.getInstance());
                try {
                    button.onClick.run();
                } catch (Throwable ignored) {
                    // Keep title screen alive if an optional screen fails to open.
                }
                return;
            }
        }
    }

    @Unique
    private static boolean lepton$isLeftMouseDown(MinecraftClient mc) {
        try {
            long handle = mc.getWindow().getHandle();
            return GLFW.glfwGetMouseButton(handle, GLFW.GLFW_MOUSE_BUTTON_LEFT) == GLFW.GLFW_PRESS;
        } catch (Throwable ignored) {
            return false;
        }
    }

    @Unique
    private void lepton$safeSetScreen(MinecraftClient mc, Supplier<Screen> factory) {
        try {
            mc.setScreen(factory.get());
        } catch (Throwable ignored) {
            // Defensive guard against version-specific screen constructor differences.
        }
    }

    @Unique
    private int lepton$stackStartY() {
        // Shifts logo + button stack noticeably upward while keeping comfortable top margin on small windows.
        return Math.max(108, this.height / 2 - 36);
    }

    @Unique
    private void lepton$openIrisShaders(MinecraftClient mc) {
        try {
            Class<?> irisScreenClass = Class.forName("net.irisshaders.iris.gui.screen.ShaderPackScreen");
            Screen shaderScreen = (Screen) irisScreenClass.getConstructor(Screen.class).newInstance(this);
            mc.setScreen(shaderScreen);
        } catch (Throwable ignored) {
            // Iris not present or incompatible; fail safely.
        }
    }

    @Unique
    private void lepton$openModMenu(MinecraftClient mc) {
        try {
            Class<?> modsScreenClass = Class.forName("com.terraformersmc.modmenu.gui.ModsScreen");
            Screen modsScreen = (Screen) modsScreenClass.getConstructor(Screen.class).newInstance(this);
            mc.setScreen(modsScreen);
        } catch (Throwable ignored) {
            // Mod Menu not present or incompatible; fail safely.
        }
    }

    @Unique
    private void lepton$drawTooltipSafe(DrawContext ctx, Text text, int mouseX, int mouseY) {
        try {
            ctx.drawTooltip(this.textRenderer, text, mouseX, mouseY);
        } catch (Throwable ignored) {
            // Ignore tooltip signature differences on future releases.
        }
    }

    @Unique
    private static String lepton$resolveMcVersion() {
        try {
            return FabricLoader.getInstance()
                    .getModContainer("minecraft")
                    .map(c -> c.getMetadata().getVersion().getFriendlyString())
                    .orElse("1.21.x");
        } catch (Throwable ignored) {
            return "1.21.x";
        }
    }

    @Unique
    private void lepton$drawLogo(DrawContext ctx, int x, int y, int size) {
        if (!this.lepton$logoDrawResolved) {
            this.lepton$logoDrawResolved = true;
            lepton$resolveDrawTexture();
        }
        if (this.lepton$drawTexMethod != null && this.lepton$drawTexLayerArg != null) {
            try {
                this.lepton$drawTexMethod.invoke(
                        ctx,
                        this.lepton$drawTexLayerArg,
                        LEPTON_ICON,
                        x,
                        y,
                        0.0f,
                        0.0f,
                        size,
                        size,
                        size,
                        size
                );
                return;
            } catch (Throwable ignored) {
            }
        }
        // Pure vector fallback emblem if DrawContext.drawTexture signature changed in this MC version.
        LeptonTheme.drawRoundedBox(ctx, x, y, size, size, 0xFF0C101A, LeptonTheme.BORDER_ACCENT);
        int lx = x + size / 2 - 7;
        int ly = y + 11;
        ctx.fill(lx, ly, lx + 6, ly + 26, LeptonTheme.TEXT_PRIMARY);
        ctx.fill(lx, ly + 20, lx + 17, ly + 26, LeptonTheme.TEXT_PRIMARY);
        ctx.fill(x + size - 13, y + 11, x + size - 9, y + 15, LeptonTheme.ACCENT_CYAN);
    }

    @Unique
    private void lepton$resolveDrawTexture() {
        // Resolve the 10-arg DrawContext.drawTexture(layerOrPipeline, Identifier, x, y, u, v, w, h, tw, th)
        // by parameter shape so it works under intermediary mappings on every 1.21.x release.
        try {
            // Path A: 1.21.6+ / 1.21.11 RenderPipelines.GUI_TEXTURED (intermediary class_10799 / field_56883).
            String mappedPipelines = FabricLoader.getInstance()
                    .getMappingResolver()
                    .mapClassName("intermediary", "net.minecraft.class_10799");
            Class<?> pipelines = Class.forName(mappedPipelines);
            String mappedField = FabricLoader.getInstance()
                    .getMappingResolver()
                    .mapFieldName("intermediary", "net.minecraft.class_10799", "field_56883", "Lcom/mojang/blaze3d/pipeline/RenderPipeline;");
            Object guiTextured = pipelines.getField(mappedField).get(null);
            for (Method m : DrawContext.class.getMethods()) {
                if (m.getParameterCount() == 10 && lepton$matchesTailParams(m.getParameterTypes())) {
                    if (m.getParameterTypes()[0].isInstance(guiTextured)) {
                        this.lepton$drawTexMethod = m;
                        this.lepton$drawTexLayerArg = guiTextured;
                        return;
                    }
                }
            }
        } catch (Throwable ignored) {
        }
        try {
            // Path B: 1.21.2 - 1.21.5 Function<Identifier, RenderLayer> (intermediary class_1921 / method_62277).
            String mappedRl = FabricLoader.getInstance()
                    .getMappingResolver()
                    .mapClassName("intermediary", "net.minecraft.class_1921");
            Class<?> rl = Class.forName(mappedRl);
            String mappedMethod = FabricLoader.getInstance()
                    .getMappingResolver()
                    .mapMethodName("intermediary", "net.minecraft.class_1921", "method_62277", "(Lnet/minecraft/class_2960;)Lnet/minecraft/class_1921;");
            Method getGui = rl.getMethod(mappedMethod, Identifier.class);
            Function<Identifier, Object> fn = id -> {
                try {
                    return getGui.invoke(null, id);
                } catch (Throwable t) {
                    return null;
                }
            };
            for (Method m : DrawContext.class.getMethods()) {
                if (m.getParameterCount() == 10 && lepton$matchesTailParams(m.getParameterTypes())) {
                    if (Function.class.isAssignableFrom(m.getParameterTypes()[0])) {
                        this.lepton$drawTexMethod = m;
                        this.lepton$drawTexLayerArg = fn;
                        return;
                    }
                }
            }
        } catch (Throwable ignored) {
        }
    }

    @Unique
    private static boolean lepton$matchesTailParams(Class<?>[] p) {
        return p[1] == Identifier.class
                && p[2] == int.class && p[3] == int.class
                && p[4] == float.class && p[5] == float.class
                && p[6] == int.class && p[7] == int.class
                && p[8] == int.class && p[9] == int.class;
    }
}
