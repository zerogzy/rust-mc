package net.minecraft.util.thread;

import com.mojang.logging.LogUtils;
import java.util.Queue;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.ConcurrentLinkedQueue;
import java.util.concurrent.Executor;
import java.util.concurrent.locks.LockSupport;
import java.util.function.BooleanSupplier;
import java.util.function.Supplier;
import net.rmc.Extra;
import org.slf4j.Logger;

/**
 * 一条线程的任务队列，行为照 26.3 的同名类（openspec 变更 bridge-threading，design.md D2）。
 * 没有的：性能采样、delayCrash 那几个（引擎没有崩溃报告）。
 */
public abstract class BlockableEventLoop<R extends Runnable> implements Executor, TaskScheduler<R> {
    public static final long BLOCK_TIME_NANOS = 100000L;
    private static final Logger LOGGER = LogUtils.getLogger();

    private final String name;
    private final Queue<R> pendingRunnables = new ConcurrentLinkedQueue<>();
    private int blockingCount;

    protected BlockableEventLoop(String name, boolean propagatesCrashes) {
        this.name = name;
    }

    protected abstract boolean shouldRun(R task);

    protected abstract Thread getRunningThread();

    /** 排进来一个：告诉引擎有事做，叫醒在等的那条线程。 */
    @Extra
    protected abstract void rmcQueued();

    public boolean isSameThread() {
        return Thread.currentThread() == this.getRunningThread();
    }

    protected boolean scheduleExecutables() {
        return !this.isSameThread();
    }

    public int getPendingTasksCount() {
        return this.pendingRunnables.size();
    }

    @Override
    public String name() {
        return this.name;
    }

    public <V> CompletableFuture<V> submit(Supplier<V> supplier) {
        return this.scheduleExecutables() ? CompletableFuture.supplyAsync(supplier, this) : CompletableFuture.completedFuture(supplier.get());
    }

    /** 公开、出错写日志是 NeoForge 加的：这个结果常常没有人看。 */
    public CompletableFuture<Void> submitAsync(Runnable runnable) {
        return CompletableFuture.<Void>supplyAsync(() -> {
            runnable.run();
            return null;
        }, this).exceptionallyCompose(e -> {
            LOGGER.error("Error executing task on {}", this.name(), e);
            return CompletableFuture.failedStage(e);
        });
    }

    public CompletableFuture<Void> submit(Runnable runnable) {
        if (this.scheduleExecutables()) {
            return this.submitAsync(runnable);
        }
        runnable.run();
        return CompletableFuture.completedFuture(null);
    }

    public void executeBlocking(Runnable runnable) {
        if (!this.isSameThread()) {
            this.submitAsync(runnable).join();
        } else {
            runnable.run();
        }
    }

    @Override
    public void schedule(R r) {
        this.pendingRunnables.add(r);
        // 先排进去再说，不然引擎可能醒来看到的是空的
        this.rmcQueued();
        LockSupport.unpark(this.getRunningThread());
    }

    @Override
    public void execute(Runnable command) {
        R task = this.wrapRunnable(command);
        if (this.scheduleExecutables()) {
            this.schedule(task);
        } else {
            this.doRunTask(task);
        }
    }

    public void executeIfPossible(Runnable command) {
        this.execute(command);
    }

    protected void dropAllTasks() {
        this.pendingRunnables.clear();
    }

    protected void runAllTasks() {
        while (this.pollTask()) {
        }
    }

    protected boolean shouldRunAllTasks() {
        return this.blockingCount > 0;
    }

    protected boolean pollTask() {
        R task = this.pendingRunnables.peek();
        if (task == null || !this.shouldRunAllTasks() && !this.shouldRun(task)) {
            return false;
        }
        this.doRunTask(this.pendingRunnables.remove());
        return true;
    }

    public void managedBlock(BooleanSupplier condition) {
        this.blockingCount++;
        try {
            while (!condition.getAsBoolean()) {
                if (!this.pollTask()) {
                    this.waitForTasks();
                }
            }
        } finally {
            this.blockingCount--;
        }
    }

    protected void waitForTasks() {
        Thread.yield();
        LockSupport.parkNanos("waiting for tasks", BLOCK_TIME_NANOS);
    }

    protected void doRunTask(R task) {
        try {
            task.run();
        } catch (Exception e) {
            LOGGER.error("Error executing task on {}", this.name(), e);
        }
    }
}
