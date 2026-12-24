package net.neoforged.fml.event.lifecycle;

import java.util.concurrent.CompletableFuture;
import java.util.function.Supplier;
import net.neoforged.fml.ModContainer;
import net.rmc.Extra;

/** 桥里模组一个一个来，排的活当场就做。 */
public abstract class ParallelDispatchEvent extends ModLifecycleEvent {
    @Extra
    protected ParallelDispatchEvent(ModContainer container) {
        super(container);
    }

    public CompletableFuture<Void> enqueueWork(Runnable work) {
        work.run();
        return CompletableFuture.completedFuture(null);
    }

    public <T> CompletableFuture<T> enqueueWork(Supplier<T> work) {
        return CompletableFuture.completedFuture(work.get());
    }
}
