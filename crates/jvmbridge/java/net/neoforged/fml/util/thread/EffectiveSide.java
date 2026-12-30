package net.neoforged.fml.util.thread;

import net.neoforged.fml.LogicalSide;

/** 照线程组说是哪一边；不在 SidedThreadGroups 里的都算客户端。 */
public final class EffectiveSide {
    private EffectiveSide() {}

    public static LogicalSide get() {
        return Thread.currentThread().getThreadGroup() instanceof SidedThreadGroup group ? group.getSide() : LogicalSide.CLIENT;
    }
}
