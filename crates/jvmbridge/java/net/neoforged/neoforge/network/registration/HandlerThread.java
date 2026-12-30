package net.neoforged.neoforge.network.registration;

/** 处理器在哪条线程上跑：服务端、客户端自己的，还是网络线程（openspec 变更 bridge-threading，design.md D7）。 */
public enum HandlerThread {
    MAIN,
    NETWORK
}
