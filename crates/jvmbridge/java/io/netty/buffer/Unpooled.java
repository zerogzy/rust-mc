package io.netty.buffer;

/** netty 的同名类里常用的几个。都在堆上，不用放回。 */
public final class Unpooled {
    private Unpooled() {}

    public static final ByteBuf EMPTY_BUFFER = wrappedBuffer(new byte[0]);

    public static ByteBuf buffer() {
        return buffer(256);
    }

    public static ByteBuf buffer(int initialCapacity) {
        return new Heap(new ByteBuf.Mem(new byte[initialCapacity], 0));
    }

    /** 和给的数组共用内容。 */
    public static ByteBuf wrappedBuffer(byte[] array) {
        return new Heap(new ByteBuf.Mem(array, array.length));
    }

    public static ByteBuf copiedBuffer(byte[] array) {
        return wrappedBuffer(array.clone());
    }

    static final class Heap extends ByteBuf {
        Heap(ByteBuf.Mem mem) {
            super(mem);
        }
    }
}
