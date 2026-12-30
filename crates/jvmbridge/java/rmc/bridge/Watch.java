package rmc.bridge;

import net.minecraft.server.MinecraftServer;

/**
 * 看着有没有互相等住（openspec 变更 bridge-threading，design.md D9）：别的线程等服务端线程办事等了 5 秒，服务端线程又停在
 * 模组的代码里，就写一条错误。只写日志，不替模组解开：原版在这种情况下也是卡死。
 */
final class Watch {
    private Watch() {}

    private static final long LIMIT = 5_000_000_000L;

    private static final class Holder {
        static final Thread THREAD = new Thread(Watch::run, "rmc-bridge-watch");

        static {
            THREAD.setDaemon(true);
            THREAD.start();
        }
    }

    /** 第一次有人等的时候才开。 */
    static void start() {
        Thread unused = Holder.THREAD;
    }

    private static void run() {
        while (true) {
            try {
                Thread.sleep(500);
            } catch (InterruptedException e) {
                return;
            }
            for (Far.Request r : Far.WAITING) {
                if (!r.reported && System.nanoTime() - r.since >= LIMIT) {
                    look(r);
                }
            }
        }
    }

    private static void look(Far.Request r) {
        Thread server = MinecraftServer.INSTANCE.getRunningThread();
        // 引擎自己在忙时它的 Java 栈是空的，不是互相等
        StackTraceElement[] stack = server == null ? new StackTraceElement[0] : server.getStackTrace();
        if (stack.length == 0 || r.done.isDone()) {
            return;
        }
        r.reported = true;
        Native.log(2, "兼容桥：线程 " + r.from.getName() + " 等服务端线程办 " + r.what + " 等了 5 秒，服务端线程停在模组的代码里，多半在互相等。"
                + "\n服务端线程 " + server.getName() + "：" + text(stack)
                + "\n在等的线程 " + r.from.getName() + "：" + text(r.from.getStackTrace()));
    }

    private static String text(StackTraceElement[] stack) {
        StringBuilder s = new StringBuilder();
        for (StackTraceElement e : stack) {
            s.append("\n    在 ").append(e.getClassName()).append('.').append(e.getMethodName()).append(':').append(e.getLineNumber());
        }
        return s.toString();
    }
}
