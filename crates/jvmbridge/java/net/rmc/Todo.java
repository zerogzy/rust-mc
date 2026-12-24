package net.rmc;

import java.util.Set;
import java.util.concurrent.ConcurrentHashMap;
import rmc.bridge.Native;

/** 引擎还没有对应功能的原版方法：第一次被调到时写一条警告，之后不再重复。 */
public final class Todo {
    private static final Set<String> SEEN = ConcurrentHashMap.newKeySet();

    private Todo() {}

    public static void once(String what) {
        if (SEEN.add(what)) {
            Native.log(1, "兼容桥：" + what + " 还没有对应的功能，调用被忽略");
        }
    }
}
