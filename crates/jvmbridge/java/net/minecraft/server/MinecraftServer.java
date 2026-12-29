package net.minecraft.server;

import net.minecraft.server.level.ServerLevel;
import net.rmc.Extra;

/** 一个进程里只有一个，刻数由每刻事件带来。 */
public abstract class MinecraftServer {
    @Extra
    public static final MinecraftServer INSTANCE = new MinecraftServer() {};

    private volatile int tickCount;
    /** 打开世界的那条线程，引擎就在它上面走刻；还没有世界时是 null。 */
    private volatile Thread serverThread;

    @Extra
    protected MinecraftServer() {}

    public int getTickCount() {
        return this.tickCount;
    }

    @Extra
    public void rmcTick(int tick) {
        this.tickCount = tick;
    }

    @Extra
    public void rmcRunOn(Thread thread) {
        this.serverThread = thread;
    }

    public Thread getRunningThread() {
        return this.serverThread;
    }

    public boolean isSameThread() {
        return Thread.currentThread() == this.getRunningThread();
    }

    public final ServerLevel overworld() {
        return ServerLevel.INSTANCE;
    }
}
