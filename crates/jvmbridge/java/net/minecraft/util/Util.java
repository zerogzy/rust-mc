package net.minecraft.util;

import com.mojang.logging.LogUtils;
import java.util.concurrent.CompletionException;
import java.util.concurrent.Executors;
import java.util.concurrent.ForkJoinPool;
import java.util.concurrent.ForkJoinWorkerThread;
import java.util.concurrent.atomic.AtomicInteger;
import net.minecraft.TracingExecutor;
import org.slf4j.Logger;

/**
 * 原版的工具类，只有模组用到的两个线程池。个数和名字照 26.3，和引擎自己的后台线程分开、优先级低一档
 * （openspec 变更 bridge-threading，design.md D8）；没有读 max.bg.threads。
 */
public class Util {
    private static final Logger LOGGER = LogUtils.getLogger();
    private static final int PRIORITY = Thread.NORM_PRIORITY - 1;

    /** 用到时才建。 */
    private static final class Background {
        static final TracingExecutor EXECUTOR = make();

        private static TracingExecutor make() {
            AtomicInteger count = new AtomicInteger(1);
            return new TracingExecutor(new ForkJoinPool(maxAllowedExecutorThreads(), pool -> {
                ForkJoinWorkerThread thread = new ForkJoinWorkerThread(pool) {};
                thread.setName("Worker-Main-" + count.getAndIncrement());
                thread.setPriority(PRIORITY);
                return thread;
            }, Util::onThreadException, true));
        }
    }

    /** 用到时才建。原版的不是守护线程，它关游戏时等这些线程；引擎不等，所以这里是。 */
    private static final class Io {
        static final TracingExecutor EXECUTOR = make();

        private static TracingExecutor make() {
            AtomicInteger count = new AtomicInteger(1);
            return new TracingExecutor(Executors.newCachedThreadPool(task -> {
                Thread thread = new Thread(task, "IO-Worker-" + count.getAndIncrement());
                thread.setDaemon(true);
                thread.setPriority(PRIORITY);
                thread.setUncaughtExceptionHandler(Util::onThreadException);
                return thread;
            }));
        }
    }

    public static int maxAllowedExecutorThreads() {
        return Mth.clamp(Runtime.getRuntime().availableProcessors() - 1, 1, 255);
    }

    public static TracingExecutor backgroundExecutor() {
        return Background.EXECUTOR;
    }

    public static TracingExecutor ioPool() {
        return Io.EXECUTOR;
    }

    private static void onThreadException(Thread thread, Throwable throwable) {
        LOGGER.error("Caught exception in thread {}", thread, throwable instanceof CompletionException ? throwable.getCause() : throwable);
    }
}
