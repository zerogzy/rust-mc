package net.minecraft.world.level;

import io.netty.buffer.ByteBuf;
import net.minecraft.core.BlockPos;
import net.minecraft.network.FriendlyByteBuf;
import net.minecraft.network.codec.StreamCodec;

/** 没做：Codec、按区域算、列举一片。 */
public record ChunkPos(int x, int z) {
    public static final StreamCodec<ByteBuf, ChunkPos> STREAM_CODEC =
            StreamCodec.of(FriendlyByteBuf::writeChunkPos, input -> FriendlyByteBuf.readChunkPos(input));
    public static final ChunkPos ZERO = new ChunkPos(0, 0);

    public static ChunkPos containing(BlockPos pos) {
        return new ChunkPos(pos.getX() >> 4, pos.getZ() >> 4);
    }

    public static ChunkPos unpack(long key) {
        return new ChunkPos((int) key, (int) (key >> 32));
    }

    public static long pack(int x, int z) {
        return x & 0xFFFFFFFFL | (long) z << 32;
    }

    public long pack() {
        return pack(this.x, this.z);
    }

    public int getMinBlockX() {
        return this.x << 4;
    }

    public int getMinBlockZ() {
        return this.z << 4;
    }

    public int getMaxBlockX() {
        return this.getMinBlockX() + 15;
    }

    public int getMaxBlockZ() {
        return this.getMinBlockZ() + 15;
    }

    @Override
    public String toString() {
        return "[" + this.x + ", " + this.z + "]";
    }
}
