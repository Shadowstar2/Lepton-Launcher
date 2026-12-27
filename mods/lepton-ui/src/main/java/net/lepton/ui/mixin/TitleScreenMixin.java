package net.lepton.ui.mixin;

import net.fabricmc.loader.api.FabricLoader;
import net.lepton.ui.LeptonButtonWidget;
import net.lepton.ui.LeptonIconButton;
import net.lepton.ui.LeptonTheme;
import net.minecraft.SharedConstants;
import net.minecraft.client.MinecraftClient;
import net.minecraft.client.gui.DrawContext;
import net.minecraft.client.gui.Element;
import net.minecraft.client.gui.screen.Screen;
import net.minecraft.client.gui.screen.TitleScreen;
import net.minecraft.client.gui.screen.multiplayer.MultiplayerScreen;
import net.minecraft.client.gui.screen.option.AccessibilityOptionsScreen;
import net.minecraft.client.gui.screen.option.LanguageOptionsScreen;
import net.minecraft.client.gui.screen.option.OptionsScreen;
import net.minecraft.client.gui.screen.pack.PackScreen;
import net.minecraft.client.gui.screen.world.SelectWorldScreen;
import net.minecraft.client.realms.gui.screen.RealmsMainScreen;
import net.minecraft.client.render.RenderLayer;
import net.minecraft.text.Text;
import net.minecraft.util.Identifier;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.Unique;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

/**
 * Replaces the vanilla TitleScreen layout with Lepton Launcher's clean dark-mode title screen.
 * No store, no cosmetics, no promos, no Mojang copyright sprawl.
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

        // Top-right compact utility icon bar.
        int iconSize = 28;
        int iconGap = 6;
        int topY = 12;
        int rightX = this.width - 14 - iconSize;

        // Accessibility
        this.addDrawableChild(new LeptonIconButton(
                rightX,
                topY,
                LeptonIconButton.Icon.ACCESSIBILITY,
                Text.literal("Accessibility"),
                btn -> mc.setScreen(new AccessibilityOptionsScreen(this, mc.options))
        ));
        rightX -= (iconSize + iconGap);

        // Language
        this.addDrawableChild(new LeptonIconButton(
                rightX,
                topY,
                LeptonIconButton.Icon.LANGUAGE,
                Text.literal("Language"),
                btn -> mc.setScreen(new LanguageOptionsScreen(this, mc.options, mc.getLanguageManager()))
        ));
        rightX -= (iconSize + iconGap);

        // Resource Packs
        this.addDrawableChild(new LeptonIconButton(
                rightX,
                topY,
                LeptonIconButton.Icon.RESOURCE_PACKS,
                Text.literal("Resource Packs"),
                btn -> mc.setScreen(new PackScreen(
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

        // Mods (opens Mod Menu if installed)
        boolean modMenuLoaded = FabricLoader.getInstance().isModLoaded("modmenu");
        LeptonIconButton modsBtn = new LeptonIconButton(
                rightX,
                topY,
                LeptonIconButton.Icon.MODS,
                Text.literal(modMenuLoaded ? "Mods" : "Mods (install Mod Menu)"),
                btn -> lepton$openModMenu(mc)
        );
        modsBtn.active = modMenuLoaded;
        this.addDrawableChild(modsBtn);
        rightX -= (iconSize + iconGap);

        // Options
        this.addDrawableChild(new LeptonIconButton(
                rightX,
                topY,
                LeptonIconButton.Icon.OPTIONS,
                Text.literal("Options"),
                btn -> mc.setScreen(new OptionsScreen(this, mc.options))
        ));

        // Center stack: Singleplayer, Multiplayer, Realms, separated Quit Game.
        int centerX = this.width / 2 - BUTTON_WIDTH / 2;
        int startY = this.height / 2 - 14;

        this.addDrawableChild(new LeptonButtonWidget(
                centerX,
                startY,
                BUTTON_WIDTH,
                BUTTON_HEIGHT,
                Text.literal("Singleplayer"),
                btn -> mc.setScreen(new SelectWorldScreen(this)),
                false
        ));

        this.addDrawableChild(new LeptonButtonWidget(
                centerX,
                startY + (BUTTON_HEIGHT + BUTTON_GAP),
                BUTTON_WIDTH,
                BUTTON_HEIGHT,
                Text.literal("Multiplayer"),
                btn -> mc.setScreen(new MultiplayerScreen(this)),
                false
        ));

        this.addDrawableChild(new LeptonButtonWidget(
                centerX,
                startY + (BUTTON_HEIGHT + BUTTON_GAP) * 2,
                BUTTON_WIDTH,
                BUTTON_HEIGHT,
                Text.literal("Realms"),
                btn -> mc.setScreen(new RealmsMainScreen(this)),
                false
        ));

        this.addDrawableChild(new LeptonButtonWidget(
                centerX,
                startY + (BUTTON_HEIGHT + BUTTON_GAP) * 3 + 12,
                BUTTON_WIDTH,
                BUTTON_HEIGHT,
                Text.literal("Quit Game"),
                btn -> mc.scheduleStop(),
                true
        ));
    }

    @Inject(method = "render", at = @At("HEAD"), cancellable = true)
    private void lepton$renderCustomScreen(DrawContext ctx, int mouseX, int mouseY, float delta, CallbackInfo ci) {
        ci.cancel();
        MinecraftClient mc = this.client;
        if (mc == null) {
            return;
        }

        // Softly darkened live Minecraft panorama background.
        this.renderPanoramaBackground(ctx, delta);
        ctx.fillGradient(0, 0, this.width, this.height, LeptonTheme.SCRIM_TOP, LeptonTheme.SCRIM_BOTTOM);

        // Top-left minimal player avatar/name pill.
        String username = mc.getSession() != null ? mc.getSession().getUsername() : "Player";
        int pillPadX = 10;
        int nameW = this.textRenderer.getWidth(username);
        int pillW = nameW + 30;
        int pillH = 24;
        int pillX = 14;
        int pillY = 14;
        LeptonTheme.drawRoundedBox(ctx, pillX, pillY, pillW, pillH, LeptonTheme.BG_PILL, LeptonTheme.BORDER_SUBTLE);
        // Subtle cyan player status dot.
        ctx.fill(pillX + pillPadX, pillY + 9, pillX + pillPadX + 6, pillY + 15, LeptonTheme.ACCENT_CYAN);
        ctx.drawTextWithShadow(
                this.textRenderer,
                Text.literal(username),
                pillX + pillPadX + 12,
                pillY + 8,
                LeptonTheme.TEXT_PRIMARY
        );

        // Center Lepton emblem + wordmark.
        int iconSize = 48;
        int brandTopY = this.height / 2 - 96;
        int iconX = this.width / 2 - iconSize / 2;
        ctx.drawTexture(
                RenderLayer::getGuiTextured,
                LEPTON_ICON,
                iconX,
                brandTopY,
                0.0f,
                0.0f,
                iconSize,
                iconSize,
                iconSize,
                iconSize
        );
        ctx.drawCenteredTextWithShadow(
                this.textRenderer,
                Text.literal("LEPTON"),
                this.width / 2,
                brandTopY + iconSize + 8,
                LeptonTheme.TEXT_PRIMARY
        );

        // Draw our dark-mode buttons and top-right icon buttons.
        for (Element child : this.children()) {
            if (child instanceof net.minecraft.client.gui.Drawable drawable) {
                drawable.render(ctx, mouseX, mouseY, delta);
            }
        }

        // Minimal centered bottom footer (no copyright sprawl).
        String versionName = SharedConstants.getGameVersion().getName();
        String footer = "Lepton \u2022 Minecraft " + versionName + " (Fabric)";
        ctx.drawCenteredTextWithShadow(
                this.textRenderer,
                Text.literal(footer),
                this.width / 2,
                this.height - 18,
                LeptonTheme.TEXT_DIM
        );
    }

    @Unique
    private void lepton$openModMenu(MinecraftClient mc) {
        try {
            Class<?> modsScreenClass = Class.forName("com.terraformersmc.modmenu.gui.ModsScreen");
            Screen modsScreen = (Screen) modsScreenClass.getConstructor(Screen.class).newInstance(this);
            mc.setScreen(modsScreen);
        } catch (Throwable ignored) {
            // Mod Menu not present or incompatible; fail silently.
        }
    }
}
