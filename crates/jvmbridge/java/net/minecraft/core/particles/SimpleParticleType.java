package net.minecraft.core.particles;

import net.rmc.Extra;

public class SimpleParticleType implements ParticleOptions {
    private final String id;

    protected SimpleParticleType(boolean overrideLimiter) {
        this.id = null;
    }

    @Extra
    SimpleParticleType(String name, boolean overrideLimiter) {
        this.id = "minecraft:" + name;
    }

    @Extra
    @Override
    public String rmcId() {
        return this.id;
    }
}
