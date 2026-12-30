package net.neoforged.fml.util.thread;

import net.neoforged.fml.LogicalSide;

/** 引擎跑世界的线程附着到 JVM 时用 SERVER（compat-bridge-2 design.md D9）。 */
public final class SidedThreadGroups {
    public static final SidedThreadGroup CLIENT = new SidedThreadGroup(LogicalSide.CLIENT);
    public static final SidedThreadGroup SERVER = new SidedThreadGroup(LogicalSide.SERVER);

    private SidedThreadGroups() {}
}
