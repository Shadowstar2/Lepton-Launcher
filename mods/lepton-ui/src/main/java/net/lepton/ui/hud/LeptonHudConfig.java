package net.lepton.ui.hud;

import com.google.gson.Gson;
import com.google.gson.GsonBuilder;
import net.fabricmc.loader.api.FabricLoader;

import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;

/**
 * Persistent JSON configuration for the Lepton QoL HUD overlay (`config/lepton-ui.json`).
 * Stores per-module visibility, screen position, and scale factor.
 * Only {@link HudModule#FPS} is enabled by default on first launch or reset.
 */
public final class LeptonHudConfig {
    public static final float MIN_SCALE = 0.5f;
    public static final float MAX_SCALE = 2.5f;
    public static final float DEFAULT_SCALE = 1.0f;
    public static final float DEFAULT_POTIONS_SCALE = 0.85f;
    public static final float TAB_MIN_SCALE = 0.4f;
    public static final float TAB_MAX_SCALE = 1.2f;

    private static final Gson GSON = new GsonBuilder().setPrettyPrinting().create();
    private static volatile LeptonHudConfig instance;

    public static final class ModuleConfig {
        public boolean enabled;
        public int x;
        public int y;
        public float scale = DEFAULT_SCALE;
        public boolean showBackground = true;

        public ModuleConfig() {}

        public ModuleConfig(boolean enabled, int x, int y, float scale) {
            this.enabled = enabled;
            this.x = x;
            this.y = y;
            this.scale = clampScale(scale);
            this.showBackground = true;
        }
    }

    // Only FPS is enabled by default on fresh configs.
    public ModuleConfig fps = new ModuleConfig(true, 10, 10, DEFAULT_SCALE);
    public ModuleConfig saturation = new ModuleConfig(false, 10, 34, DEFAULT_SCALE);
    public ModuleConfig potionEffects = new ModuleConfig(false, 10, 62, DEFAULT_POTIONS_SCALE);
    public ModuleConfig ping = new ModuleConfig(false, 10, 106, DEFAULT_SCALE);
    public ModuleConfig cps = new ModuleConfig(false, 10, 130, DEFAULT_SCALE);
    public ModuleConfig coordinates = new ModuleConfig(false, 10, 154, DEFAULT_SCALE);
    public ModuleConfig keystrokes = new ModuleConfig(false, 10, 218, DEFAULT_SCALE);
    public ModuleConfig armorStatus = new ModuleConfig(false, 10, 306, DEFAULT_SCALE);
    public ModuleConfig freelook = new ModuleConfig(false, 0, 0, DEFAULT_SCALE);
    /// Tab list scale factor (`0.0` = auto-scale smoothly based on GUI scale; otherwise `0.4`..=`1.2`).
    public float tabListScale = 0.0f;

    public static float clampTabScale(float raw) {
        if (Float.isNaN(raw) || Float.isInfinite(raw) || raw <= 0.0f) {
            return 0.0f;
        }
        return Math.max(TAB_MIN_SCALE, Math.min(TAB_MAX_SCALE, raw));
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
        this.saturation = new ModuleConfig(false, 10, 34, DEFAULT_SCALE);
        this.potionEffects = new ModuleConfig(false, 10, 62, DEFAULT_POTIONS_SCALE);
        this.ping = new ModuleConfig(false, 10, 106, DEFAULT_SCALE);
        this.cps = new ModuleConfig(false, 10, 130, DEFAULT_SCALE);
        this.coordinates = new ModuleConfig(false, 10, 154, DEFAULT_SCALE);
        this.keystrokes = new ModuleConfig(false, 10, 218, DEFAULT_SCALE);
        this.armorStatus = new ModuleConfig(false, 10, 306, DEFAULT_SCALE);
        this.freelook = new ModuleConfig(false, 0, 0, DEFAULT_SCALE);
        this.tabListScale = 0.0f;
        save();
    }

    public void ensureDefaults() {
        if (this.fps == null) this.fps = new ModuleConfig(true, 10, 10, DEFAULT_SCALE);
        if (this.saturation == null) this.saturation = new ModuleConfig(false, 10, 34, DEFAULT_SCALE);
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
