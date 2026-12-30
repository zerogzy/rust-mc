package net.neoforged.fml;

import java.util.concurrent.CompletableFuture;
import java.util.concurrent.CompletionException;
import java.util.concurrent.ConcurrentLinkedDeque;
import java.util.function.Function;
import java.util.function.Supplier;
import rmc.bridge.Errors;
import rmc.bridge.ModLoading;
import rmc.bridge.Native;

/**
 * 启动阶段一个事件里排的任务：全部模组的监听跑完以后按交的先后做（FML 12.0.17）。
 *
 * <p>和 FML 不同：有任务抛异常时，FML 做完全部再停下启动；这里写一条错误，接着启动。
 */
public class DeferredWorkQueue {
    private static final class TaskInfo {
        final ModContainer owner;
        Runnable task;
        CompletableFuture<?> future;

        TaskInfo(ModContainer owner) {
            this.owner = owner;
        }
    }

    // 监听可以从自己的线程交
    private final ConcurrentLinkedDeque<TaskInfo> tasks = new ConcurrentLinkedDeque<>();
    private final String name;

    public DeferredWorkQueue(String name) {
        this.name = name;
    }

    public void runTasks() {
        for (TaskInfo t : this.tasks) {
            String mod = t.owner.getModId();
            String before = ModLoading.enter(mod);
            try {
                t.task.run();
            } finally {
                ModLoading.enter(before);
            }
            t.future.whenComplete((ok, e) -> {
                if (e != null) {
                    Throwable why = e instanceof CompletionException && e.getCause() != null ? e.getCause() : e;
                    Native.log(2, "模组 " + mod + " 在 " + this.name + " 里排的任务出错：" + Errors.text(why));
                }
            });
        }
    }

    public CompletableFuture<Void> enqueueWork(ModContainer modInfo, Runnable work) {
        return this.enqueueWork(modInfo, t -> CompletableFuture.runAsync(work, r -> t.task = r));
    }

    public <T> CompletableFuture<T> enqueueWork(ModContainer modInfo, Supplier<T> work) {
        return this.enqueueWork(modInfo, t -> CompletableFuture.supplyAsync(work, r -> t.task = r));
    }

    private <T> CompletableFuture<T> enqueueWork(ModContainer modInfo, Function<TaskInfo, CompletableFuture<T>> work) {
        TaskInfo t = new TaskInfo(modInfo);
        CompletableFuture<T> future = work.apply(t);
        t.future = future;
        this.tasks.add(t);
        return future;
    }
}
