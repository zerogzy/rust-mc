package net.neoforged.fml.event.lifecycle;

import java.util.concurrent.CompletableFuture;
import java.util.function.Supplier;
import net.neoforged.fml.DeferredWorkQueue;
import net.neoforged.fml.ModContainer;

/** 桥里模组一个一个来，不并行；排的任务照 FML 等全部模组的监听跑完再做。 */
public abstract class ParallelDispatchEvent extends ModLifecycleEvent {
    private final DeferredWorkQueue workQueue;

    public ParallelDispatchEvent(ModContainer container, DeferredWorkQueue workQueue) {
        super(container);
        this.workQueue = workQueue;
    }

    public CompletableFuture<Void> enqueueWork(Runnable work) {
        return this.workQueue.enqueueWork(this.getContainer(), work);
    }

    public <T> CompletableFuture<T> enqueueWork(Supplier<T> work) {
        return this.workQueue.enqueueWork(this.getContainer(), work);
    }
}
