package net.minecraft.core;

import io.netty.buffer.ByteBuf;
import java.util.UUID;
import net.minecraft.network.FriendlyByteBuf;
import net.minecraft.network.codec.StreamCodec;

/** 只有 STREAM_CODEC。 */
public final class UUIDUtil {
    public static final StreamCodec<ByteBuf, UUID> STREAM_CODEC =
            StreamCodec.of(FriendlyByteBuf::writeUUID, input -> FriendlyByteBuf.readUUID(input));

    private UUIDUtil() {}
}
