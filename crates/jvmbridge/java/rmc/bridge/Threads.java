package rmc.bridge;

import net.minecraft.client.Minecraft;
import net.minecraft.server.MinecraftServer;

/** 引擎的线程里哪条是服务端、哪条是客户端，和两边的任务队列什么时候办（openspec 变更 bridge-threading，design.md D1、D2）。 */
public final class Threads {
    private Threads() {}

    private static volatile Thread client;

    /** 客户端的线程附着上来了；换过身份再附着是新的对象。 */
    static void client(Thread thread) {
        client = thread;
    }

    /** 还没有客户端线程时是 null。 */
    public static Thread client() {
        return client;
    }

    /** 有任务排进来了。哪条线程都可能调。 */
    public static void queued(boolean client) {
        Native.queued(client);
    }

    /** 开着的是哪一次的世界，开、关都换一个：原版每次是一个新的服务器对象，桥只有一个，靠它认出上一次留下的事。 */
    private static volatile Object session = new Object();

    static Object session() {
        return session;
    }

    // ---- 引擎调的 ----

    /** 这条线程上打开了世界，以后走刻的就是它。 */
    static void serverHere() {
        session = new Object();
        MinecraftServer.INSTANCE.rmcRunOn(Thread.currentThread());
        // 上一个世界的刻数可能正好一样，别的线程手里的区段要作废
        Far.changed();
    }

    /** 服务端停了，存盘之前就说：以后交给它的任务在交的那条线程上当场执行。 */
    static int serverGone() {
        session = new Object();
        MinecraftServer.INSTANCE.rmcStop();
        Far.stopped();
        return 0;
    }

    /** 服务端排着几件。 */
    static int waiting() {
        return MinecraftServer.INSTANCE.getPendingTasksCount();
    }

    /** 客户端断开了。 */
    static int dropClient() {
        Minecraft.getInstance().rmcDropTasks();
        return 0;
    }

    /** 办服务端排在最前面的一件，离下一刻还有 left 纳秒。返回：1 办了，2 还有排着的，可以都有。 */
    static int runOne(long left) {
        return MinecraftServer.INSTANCE.rmcRunOne(left);
    }

    /** 办掉客户端排着的全部任务。 */
    static int runClient() {
        Minecraft.getInstance().rmcRunTasks();
        return 0;
    }
}
