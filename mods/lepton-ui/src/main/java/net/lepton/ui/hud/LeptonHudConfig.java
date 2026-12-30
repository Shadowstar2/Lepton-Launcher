package net.lepton.ui.hud;

import com.google.gson.Gson;
import com.google.gson.GsonBuilder;
import net.fabricmc.loader.api.FabricLoader;
import net.lepton.ui.LeptonTheme;

import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;

/**
 * Persistent JSON configuration for the Lepton QoL HUD overlay (`config/lepton-ui.json`).
 * Stores per-module visibility, screen position, scale, styling, and module-specific options.
 * Only {@link HudModule#FPS} is enabled by default on first launch or reset.
 */
public final class LeptonHudConfig {
    public static final float MIN_SCALE = 0.5f;
    public static final float MAX_SCALE = 2.5f;
    public static final float DEFAULT_SCALE = 1.0f;
    public static final float DEFAULT_POTIONS_SCALE = 0.85f;
    public static final float TAB_MIN_SCALE = 0.4f;
    public static final float TAB_MAX_SCALE = 1.2f;
    public static final int DEFAULT_SAT_COLOR = 0xFFFACC15;

    /** Shared flagship dark-mode accent palette selectable per module. */
    public static final int[] ACCENT_PRESETS = {
            0xFF38BDF8, // Sky
            0xFF4ADE80, // Mint
            0xFFFACC15, // Gold
            0xFFF87171, // Coral
            0xFFA78BFA, // Violet
            0xFFF1F5F9  // White
    };

    private static final Gson GSON = new GsonBuilder().setPrettyPrinting().create();
    private static volatile LeptonHudConfig instance;

    public static final class ModuleConfig {
        public boolean enabled;
        public int x;
        public int y;
        public float scale = DEFAULT_SCALE;
        public boolean showBackground = true;
        public int accentColor = 0;

        // Module-specific optional toggles (kept on ModuleConfig so old JSON loads seamlessly).
        public boolean showLabel = true;         // FPS/Ping/CPS unit text, Potion duration
        public boolean showFill = true;          // Saturation soft gold sheen inside outline
        public boolean showIcons = true;         // Potion Effects native icons
        public boolean showMeta = true;          // Coordinates facing + biome row
        public boolean showMouse = true;         // Keystrokes LMB/RMB row
        public boolean showSpace = true;         // Keystrokes Space bar row
        public boolean showHeldItem = true;      // Armor module held main-hand item
        public boolean showDurabilityBar = true; // Armor durability progress bar

        public ModuleConfig() {}

        public ModuleConfig(boolean enabled, int x, int y, float scale) {
            this.enabled = enabled;
            this.x = x;
            this.y = y;
            this.scale = clampScale(scale);
            this.showBackground = true;
            this.accentColor = 0;
        }
    }

    // Only FPS is enabled by default on fresh configs.
    public ModuleConfig fps = new ModuleConfig(true, 10, 10, DEFAULT_SCALE);
    public ModuleConfig saturation = new ModuleConfig(false, 0, 0, DEFAULT_SCALE);
    public ModuleConfig potionEffects = new ModuleConfig(false, 10, 62, DEFAULT_POTIONS_SCALE);
    public ModuleConfig ping = new ModuleConfig(false, 10, 106, DEFAULT_SCALE);
    public ModuleConfig cps = new ModuleConfig(false, 10, 130, DEFAULT_SCALE);
    public ModuleConfig coordinates = new ModuleConfig(false, 10, 154, DEFAULT_SCALE);
    public ModuleConfig keystrokes = new ModuleConfig(false, 10, 218, DEFAULT_SCALE);
    public ModuleConfig armorStatus = new ModuleConfig(false, 10, 306, DEFAULT_SCALE);
    public ModuleConfig freelook = new ModuleConfig(false, 0, 0, DEFAULT_SCALE);

    // Freelook-specific settings
    public boolean freelookToggleMode = false;
    public float freelookSensitivity = 1.0f;
    public boolean freelookInvertY = false;

    /// Tab list scale factor (`0.0` = auto-scale smoothly based on GUI scale; otherwise `0.4`..=`1.2`).
    public float tabListScale = 0.0f;

    public static float clampTabScale(float raw) {
        if (Float.isNaN(raw) || Float.isInfinite(raw) || raw <= 0.0f) {
            return 0.0f;
        }
        return Math.max(TAB_MIN_SCALE, Math.min(TAB_MAX_SCALE, raw));
    }

    public static float clampFreelookSensitivity(float raw) {
        if (Float.isNaN(raw) || Float.isInfinite(raw) || raw <= 0.0f) {
            return 1.0f;
        }
        return Math.max(0.2f, Math.min(2.5f, raw));
    }

    /** Computes the effective Tab list scale for the active GUI scale factor. */
    public float effectiveTabScale(double guiScale) {
        float cfgScale = clampTabScale(this.tabListScale);
        if (cfgScale > 0.0f) {
            return cfgScale;
        }
        if (guiScale >= 4.0) return 0.60f;
        if (guiScale >= 3.0) return 0.70f;
        if (guiScale >= 2.0) return 0.85f;
        return 1.0f;
    }

    public static float clampScale(float raw) {
        if (Float.isNaN(raw) || Float.isInfinite(raw) || raw <= 0.0f) {
            return DEFAULT_SCALE;
        }
        return Math.max(MIN_SCALE, Math.min(MAX_SCALE, raw));
    }

    public static int resolvedAccent(HudModule mod, ModuleConfig cfg) {
        if (cfg != null && (cfg.accentColor >>> 24) != 0) {
            return cfg.accentColor;
        }
        return mod == HudModule.SATURATION ? DEFAULT_SAT_COLOR : LeptonTheme.ACCENT_CYAN;
    }

    public static LeptonHudConfig get() {
        LeptonHudConfig current = instance;
        if (current == null) {
            synchronized (LeptonHudConfig.class) {
                current = instance;
                if (current == null) {
                    current = load();
                    instance = current;
                }
            }
        }
        return current;
    }

    private static Path configPath() {
        return FabricLoader.getInstance().getConfigDir().resolve("lepton-ui.json");
    }

    public static LeptonHudConfig load() {
        Path path = configPath();
        if (Files.isRegularFile(path)) {
            try {
                String raw = Files.readString(path, StandardCharsets.UTF_8);
                LeptonHudConfig parsed = GSON.fromJson(raw, LeptonHudConfig.class);
                if (parsed != null) {
                    parsed.ensureDefaults();
                    return parsed;
                }
            } catch (Throwable ignored) {
                // Fall back to clean defaults if the config file is malformed.
            }
        }
        return new LeptonHudConfig();
    }

    public void save() {
        ensureDefaults();
        Path path = configPath();
        try {
            Files.createDirectories(path.getParent());
            Files.writeString(path, GSON.toJson(this), StandardCharsets.UTF_8);
        } catch (IOException ignored) {
            // Keep gameplay uninterrupted if disk write fails.
        }
    }

    /** Restores default positions, `scale = 1.0`, and `FPS`-only enabled defaults. */
    public void resetDefaults() {
        this.fps = new ModuleConfig(true, 10, 10, DEFAULT_SCALE);
        this.saturation = new ModuleConfig(false, 0, 0, DEFAULT_SCALE);
        this.potionEffects = new ModuleConfig(false, 10, 62, DEFAULT_POTIONS_SCALE);
        this.ping = new ModuleConfig(false, 10, 106, DEFAULT_SCALE);
        this.cps = new ModuleConfig(false, 10, 130, DEFAULT_SCALE);
        this.coordinates = new ModuleConfig(false, 10, 154, DEFAULT_SCALE);
        this.keystrokes = new ModuleConfig(false, 10, 218, DEFAULT_SCALE);
        this.armorStatus = new ModuleConfig(false, 10, 306, DEFAULT_SCALE);
        this.freelook = new ModuleConfig(false, 0, 0, DEFAULT_SCALE);
        this.freelookToggleMode = false;
        this.freelookSensitivity = 1.0f;
        this.freelookInvertY = false;
        this.tabListScale = 0.0f;
        save();
    }

    /** Resets a single module's position, scale, and options while keeping its enabled toggle. */
    public void resetModule(HudModule mod) {
        boolean wasEnabled = module(mod).enabled;
        switch (mod) {
            case FPS -> this.fps = new ModuleConfig(wasEnabled, 10, 10, DEFAULT_SCALE);
            case SATURATION -> this.saturation = new ModuleConfig(wasEnabled, 0, 0, DEFAULT_SCALE);
            case POTION_EFFECTS -> this.potionEffects = new ModuleConfig(wasEnabled, 10, 62, DEFAULT_POTIONS_SCALE);
            case PING -> this.ping = new ModuleConfig(wasEnabled, 10, 106, DEFAULT_SCALE);
            case CPS -> this.cps = new ModuleConfig(wasEnabled, 10, 130, DEFAULT_SCALE);
            case COORDINATES -> this.coordinates = new ModuleConfig(wasEnabled, 10, 154, DEFAULT_SCALE);
            case KEYSTROKES -> this.keystrokes = new ModuleConfig(wasEnabled, 10, 218, DEFAULT_SCALE);
            case ARMOR_STATUS -> this.armorStatus = new ModuleConfig(wasEnabled, 10, 306, DEFAULT_SCALE);
            case FREELOOK -> {
                this.freelook = new ModuleConfig(wasEnabled, 0, 0, DEFAULT_SCALE);
                this.freelookToggleMode = false;
                this.freelookSensitivity = 1.0f;
                this.freelookInvertY = false;
            }
        }
        save();
    }

    public void ensureDefaults() {
        if (this.fps == null) this.fps = new ModuleConfig(true, 10, 10, DEFAULT_SCALE);
        if (this.saturation == null) this.saturation = new ModuleConfig(false, 0, 0, DEFAULT_SCALE);
        if (this.potionEffects == null) this.potionEffects = new ModuleConfig(false, 10, 62, DEFAULT_POTIONS_SCALE);
        if (this.ping == null) this.ping = new ModuleConfig(false, 10, 106, DEFAULT_SCALE);
        if (this.cps == null) this.cps = new ModuleConfig(false, 10, 130, DEFAULT_SCALE);
        if (this.coordinates == null) this.coordinates = new ModuleConfig(false, 10, 154, DEFAULT_SCALE);
        if (this.keystrokes == null) this.keystrokes = new ModuleConfig(false, 10, 218, DEFAULT_SCALE);
        if (this.armorStatus == null) this.armorStatus = new ModuleConfig(false, 10, 306, DEFAULT_SCALE);
        if (this.freelook == null) this.freelook = new ModuleConfig(false, 0, 0, DEFAULT_SCALE);

        this.fps.scale = clampScale(this.fps.scale);
        this.saturation.scale = clampScale(this.saturation.scale);
        this.potionEffects.scale = clampScale(this.potionEffects.scale);
        this.ping.scale = clampScale(this.ping.scale);
        this.cps.scale = clampScale(this.cps.scale);
        this.coordinates.scale = clampScale(this.coordinates.scale);
        this.keystrokes.scale = clampScale(this.keystrokes.scale);
        this.armorStatus.scale = clampScale(this.armorStatus.scale);
        this.freelook.scale = clampScale(this.freelook.scale);
        this.freelookSensitivity = clampFreelookSensitivity(this.freelookSensitivity);
        this.tabListScale = clampTabScale(this.tabListScale);
    }

    public ModuleConfig module(HudModule id) {
        ensureDefaults();
        return switch (id) {
            case FPS -> this.fps;
            case SATURATION -> this.saturation;
            case POTION_EFFECTS -> this.potionEffects;
            case PING -> this.ping;
            case CPS -> this.cps;
            case COORDINATES -> this.coordinates;
            case KEYSTROKES -> this.keystrokes;
            case ARMOR_STATUS -> this.armorStatus;
            case FREELOOK -> this.freelook;
        };
    }

    public enum HudModule {
        FPS("FPS"),
        SATURATION("Saturation"),
        POTION_EFFECTS("Potion Effects"),
        PING("Ping"),
        CPS("CPS"),
        COORDINATES("Coordinates"),
        KEYSTROKES("Keystrokes"),
        ARMOR_STATUS("Armor"),
        FREELOOK("Freelook");

        public final String displayName;

        HudModule(String displayName) {
            this.displayName = displayName;
        }
    }
}
