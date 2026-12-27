package io.netty.buffer;

/** 只有 buffer()：都在堆上。 */
public interface ByteBufAllocator {
    ByteBufAllocator DEFAULT = Unpooled::buffer;

    ByteBuf buffer(int initialCapacity);

    default ByteBuf buffer() {
        return this.buffer(256);
    }
}
