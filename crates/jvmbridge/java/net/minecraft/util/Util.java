package net.minecraft.util;

import java.util.concurrent.Executors;
import net.minecraft.TracingExecutor;

/** 原版的工具类，只有模组用到的 backgroundExecutor。 */
public class Util {
    /** 用到时才建线程池：只有模组的数据生成代码（游戏里不跑）会要它。 */
    private static final class Background {
        static final TracingExecutor EXECUTOR = new TracingExecutor(Executors.newCachedThreadPool(task -> {
            Thread t = new Thread(task, "Worker-Main");
            t.setDaemon(true);
            return t;
        }));
    }

    public static TracingExecutor backgroundExecutor() {
        return Background.EXECUTOR;
    }
}
