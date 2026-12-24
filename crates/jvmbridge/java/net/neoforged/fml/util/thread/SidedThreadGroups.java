package net.neoforged.fml.util.thread;

/** 引擎跑世界的线程附着到 JVM 时用 SERVER（compat-bridge-2 design.md D9）。 */
public final class SidedThreadGroups {
    public static final SidedThreadGroup CLIENT = new SidedThreadGroup("CLIENT");
    public static final SidedThreadGroup SERVER = new SidedThreadGroup("SERVER");

    private SidedThreadGroups() {}
}
