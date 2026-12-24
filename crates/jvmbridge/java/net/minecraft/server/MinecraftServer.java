package net.minecraft.server;

import net.minecraft.server.level.ServerLevel;
import net.rmc.Extra;

/** 单机里只有一个，刻数由每刻事件带来。 */
public abstract class MinecraftServer {
    @Extra
    public static final MinecraftServer INSTANCE = new MinecraftServer() {};

    private int tickCount;

    @Extra
    protected MinecraftServer() {}

    public int getTickCount() {
        return this.tickCount;
    }

    @Extra
    public void rmcTick(int tick) {
        this.tickCount = tick;
    }

    public final ServerLevel overworld() {
        return ServerLevel.INSTANCE;
    }
}
