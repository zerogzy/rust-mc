package net.minecraft.client;

import net.minecraft.util.thread.ReentrantBlockableEventLoop;
import net.rmc.Extra;
import rmc.bridge.Threads;

/** 客户端。只有线程和任务的那一部分；player、level、options 这些没有。专用服务器上装不进这个类。 */
public class Minecraft extends ReentrantBlockableEventLoop<Runnable> {
    private static final Minecraft INSTANCE = new Minecraft();

    private Minecraft() {
        super("Client", true);
    }

    public static Minecraft getInstance() {
        return INSTANCE;
    }

    @Override
    public Thread getRunningThread() {
        return Threads.client();
    }

    @Override
    public Runnable wrapRunnable(Runnable runnable) {
        return runnable;
    }

    @Override
    protected boolean shouldRun(Runnable task) {
        return true;
    }

    @Extra
    @Override
    protected void rmcQueued() {
        Threads.queued(true);
    }

    /** 照 disconnect。 */
    @Extra
    public void rmcDropTasks() {
        this.dropAllTasks();
    }

    /** 引擎每帧收完包以后调。 */
    @Extra
    public void rmcRunTasks() {
        this.runAllTasks();
    }
}
