package net.neoforged.neoforge.network.registration;

/** 桥里的处理器都在世界的回调里跑，两种一样。 */
public enum HandlerThread {
    MAIN,
    NETWORK
}
