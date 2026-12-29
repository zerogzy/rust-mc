package rmc.bridge;

import net.minecraft.client.multiplayer.ClientLevel;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.world.level.Level;

/** 现在的回调算哪一边的：右键、放方块这些，客户端先预测一遍，服务端再做一遍，和原版一样两边都调模组。 */
public final class Sides {
    private Sides() {}

    public static boolean client() {
        return Native.clientSide();
    }

    /** 交给模组的世界。只在服务端有的回调直接用 ServerLevel.INSTANCE。 */
    public static Level level() {
        return client() ? ClientLevel.INSTANCE : ServerLevel.INSTANCE;
    }
}
