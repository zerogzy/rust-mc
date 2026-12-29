package net.minecraft.server;

import java.util.concurrent.RejectedExecutionException;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.util.thread.ReentrantBlockableEventLoop;
import net.rmc.Extra;
import rmc.bridge.Threads;

/** 一个进程里只有一个，刻数由每刻事件带来。任务队列照 26.3，什么时候办由引擎定（openspec 变更 bridge-threading，design.md D2）。 */
public abstract class MinecraftServer extends ReentrantBlockableEventLoop<TickTask> {
    @Extra
    public static final MinecraftServer INSTANCE = new MinecraftServer() {};

    private volatile int tickCount;
    /** 打开世界的那条线程，引擎就在它上面走刻；还没有世界时是 null。 */
    private volatile Thread serverThread;
    /** 没有开着的世界。 */
    private volatile boolean stopped = true;
    /** 下一刻什么时候开始，System.nanoTime 的钟。 */
    private long nextTickTimeNanos;

    @Extra
    protected MinecraftServer() {
        super("Server", true);
    }

    public int getTickCount() {
        return this.tickCount;
    }

    @Extra
    public void rmcTick(int tick) {
        this.tickCount = tick;
    }

    @Extra
    public void rmcRunOn(Thread thread) {
        // 原版每个世界一个新的服务器对象：上一个世界没办的不带过来
        this.dropAllTasks();
        this.serverThread = thread;
        this.stopped = false;
    }

    @Extra
    public void rmcStop() {
        this.stopped = true;
    }

    /** 办排在最前面的一件，离下一刻还有 left 纳秒。返回值见 Threads.runOne。 */
    @Extra
    public int rmcRunOne(long left) {
        this.nextTickTimeNanos = System.nanoTime() + left;
        int did = this.pollTask() ? 1 : 0;
        return this.getPendingTasksCount() > 0 ? did | 2 : did;
    }

    private boolean haveTime() {
        return this.runningTask() || System.nanoTime() - this.nextTickTimeNanos < 0;
    }

    @Override
    public TickTask wrapRunnable(Runnable runnable) {
        return new TickTask(this.tickCount, runnable);
    }

    @Override
    protected boolean shouldRun(TickTask task) {
        return task.getTick() + 3 < this.tickCount || this.haveTime();
    }

    @Override
    public boolean scheduleExecutables() {
        return super.scheduleExecutables() && !this.isStopped();
    }

    @Override
    public void executeIfPossible(Runnable command) {
        if (this.isStopped()) {
    @Extra
            throw new RejectedExecutionException("Server already shutting down");
        }
        super.executeIfPossible(command);
    }

    @Override
    protected void rmcQueued() {
        Threads.queued(false);
    }

    public boolean isStopped() {
        return this.stopped;
    }

    @Override
    public Thread getRunningThread() {
        return this.serverThread;
    }

    public final ServerLevel overworld() {
        return ServerLevel.INSTANCE;
    }
}
