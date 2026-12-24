package net.neoforged.fml.config;

import java.util.Locale;
import net.rmc.Extra;

public final class ModConfig {
    private final Type type;
    private final IConfigSpec spec;
    private final String fileName;
    private final String modId;

    @Extra
    public ModConfig(Type type, IConfigSpec spec, String modId, String fileName) {
        this.type = type;
        this.spec = spec;
        this.modId = modId;
        this.fileName = fileName;
    }

    public Type getType() {
        return this.type;
    }

    public String getFileName() {
        return this.fileName;
    }

    public IConfigSpec getSpec() {
        return this.spec;
    }

    public String getModId() {
        return this.modId;
    }

    public enum Type {
        CLIENT,
        LOCAL,
        SYNCED,
        STARTUP;

        public String extension() {
            return this.name().toLowerCase(Locale.ROOT);
        }
    }
}
