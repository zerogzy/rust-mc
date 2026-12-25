package net.minecraft.world.flag;

public class FeatureFlags {
    public static final FeatureFlagSet VANILLA_SET = new FeatureFlagSet(1L);
    public static final FeatureFlagSet DEFAULT_FLAGS = VANILLA_SET;
    public static final FeatureFlagRegistry REGISTRY = new FeatureFlagRegistry(VANILLA_SET);
}
