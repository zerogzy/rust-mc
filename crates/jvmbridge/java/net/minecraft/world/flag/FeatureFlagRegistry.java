package net.minecraft.world.flag;

import net.rmc.Extra;

public class FeatureFlagRegistry {
    private final FeatureFlagSet allFlags;

    @Extra
    FeatureFlagRegistry(FeatureFlagSet allFlags) {
        this.allFlags = allFlags;
    }

    public boolean isSubset(FeatureFlagSet set) {
        return set.isSubsetOf(this.allFlags);
    }

    public FeatureFlagSet allFlags() {
        return this.allFlags;
    }
}
