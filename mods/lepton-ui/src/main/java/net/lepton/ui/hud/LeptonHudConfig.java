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
 * Uses Minecraft's bundled Gson — zero external mod dependencies.
 */
public final class LeptonHudConfig {
    private static final Gson GSON = new GsonBuilder().setPrettyPrinting().create();
    private static volatile LeptonHudConfig instance;

    public static final class ModuleConfig {
        public boolean enabled;
        public int x;
        public int y;

        public ModuleConfig() {}

        public ModuleConfig(boolean enabled, int x, int y) {
            this.enabled = enabled;
            this.x = x;
            this.y = y;
        }
    }

    public ModuleConfig fps = new ModuleConfig(true, 8, 8);
    public ModuleConfig coordinates = new ModuleConfig(true, 8, 30);
    public ModuleConfig keystrokes = new ModuleConfig(false, 8, 92);
    public ModuleConfig armorStatus = new ModuleConfig(true, 8, 178);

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

    public void resetPositions() {
        ensureDefaults();
        this.fps.x = 8;
        this.fps.y = 8;
        this.coordinates.x = 8;
        this.coordinates.y = 30;
        this.keystrokes.x = 8;
        this.keystrokes.y = 92;
        this.armorStatus.x = 8;
        this.armorStatus.y = 178;
        save();
    }

    public void ensureDefaults() {
        if (this.fps == null) this.fps = new ModuleConfig(true, 8, 8);
        if (this.coordinates == null) this.coordinates = new ModuleConfig(true, 8, 30);
        if (this.keystrokes == null) this.keystrokes = new ModuleConfig(false, 8, 92);
        if (this.armorStatus == null) this.armorStatus = new ModuleConfig(true, 8, 178);
    }

    public ModuleConfig module(HudModule id) {
        ensureDefaults();
        return switch (id) {
            case FPS -> this.fps;
            case COORDINATES -> this.coordinates;
            case KEYSTROKES -> this.keystrokes;
            case ARMOR_STATUS -> this.armorStatus;
        };
    }

    public enum HudModule {
        FPS("FPS Counter"),
        COORDINATES("Coordinates"),
        KEYSTROKES("Keystrokes"),
        ARMOR_STATUS("Armor Status");

        public final String displayName;

        HudModule(String displayName) {
            this.displayName = displayName;
        }
    }
}
