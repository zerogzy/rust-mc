package net.minecraft.client;

import rmc.bridge.Threads;

/** 客户端。只有线程和任务的那一部分；player、level、options 这些没有。 */
public class Minecraft {
    private static final Minecraft INSTANCE = new Minecraft();

    private Minecraft() {}

    public static Minecraft getInstance() {
        return INSTANCE;
    }

    public boolean isSameThread() {
        return Thread.currentThread() == this.getRunningThread();
    }

    protected Thread getRunningThread() {
        return Threads.client();
    }
}
