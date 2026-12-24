package net.minecraft.core.particles;

import net.rmc.Extra;

public interface ParticleOptions {
    /** 引擎里的粒子 id，不知道是 null。 */
    @Extra
    default String rmcId() {
        return null;
    }
}
