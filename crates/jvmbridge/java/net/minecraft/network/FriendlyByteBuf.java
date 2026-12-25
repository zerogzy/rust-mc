package net.minecraft.network;

import io.netty.buffer.ByteBuf;
import net.rmc.Extra;

/** 只当参数类型用：桥还没有网络包。 */
public class FriendlyByteBuf extends ByteBuf {
    @Extra
    private FriendlyByteBuf() {}
}
