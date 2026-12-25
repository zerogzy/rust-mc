package net.minecraft.world.flag;

import net.rmc.Extra;

/** 引擎没有实验性开关：只有"原版"这一组，什么都算开着。 */
public final class FeatureFlagSet {
    private static final FeatureFlagSet EMPTY = new FeatureFlagSet(0L);

    private final long mask;

    @Extra
    FeatureFlagSet(long mask) {
        this.mask = mask;
    }

    public static FeatureFlagSet of() {
        return EMPTY;
    }

    public boolean isEmpty() {
        return this.mask == 0L;
    }

    public boolean isSubsetOf(FeatureFlagSet set) {
        return (this.mask & ~set.mask) == 0L;
    }

    @Override
    public boolean equals(Object o) {
        return o instanceof FeatureFlagSet other && this.mask == other.mask;
    }

    @Override
    public int hashCode() {
        return Long.hashCode(this.mask);
    }
}
