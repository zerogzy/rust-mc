package rmc.bridge;

import net.minecraft.server.MinecraftServer;

/** 引擎的线程里哪条是服务端、哪条是客户端（openspec 变更 bridge-threading，design.md D1）。 */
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

    /** 引擎调：这条线程上打开了世界，以后走刻的就是它。 */
    static void serverHere() {
        MinecraftServer.INSTANCE.rmcRunOn(Thread.currentThread());
    }
}
