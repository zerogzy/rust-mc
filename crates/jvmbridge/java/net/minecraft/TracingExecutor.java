package net.minecraft;

import java.util.concurrent.Executor;
import java.util.concurrent.ExecutorService;

/** 原版的同名记录：包着一个线程池。forName、shutdownAndAwait 没做（只有模组的数据生成代码会拿到它，游戏里不跑）。 */
public record TracingExecutor(ExecutorService service) implements Executor {
    @Override
    public void execute(Runnable command) {
        this.service.execute(command);
    }
}
