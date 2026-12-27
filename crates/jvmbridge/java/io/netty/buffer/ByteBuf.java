package io.netty.buffer;

import java.nio.charset.Charset;
import java.util.Arrays;
import net.rmc.Extra;

/**
 * netty 的同名类：带读写位置的一段字节，大端。只有堆上的一种；引用计数是空的，用完由垃圾回收管。
 * 没做：小端、NIO、按字符读写、逐字节查找。
 */
public abstract class ByteBuf implements Comparable<ByteBuf> {
    /** 内容和读写位置。包一层的（FriendlyByteBuf）和被包的共用同一个。 */
    static final class Mem {
        byte[] bytes;
        /** 切出来的一段从哪开始；不是切出来的是 0。 */
        final int from;
        /** 切出来的不能变长。 */
        final boolean fixed;
        int capacity;
        int reader;
        int writer;
        int markedReader;
        int markedWriter;

        Mem(byte[] bytes, int written) {
            this(bytes, 0, bytes.length, false);
            this.writer = written;
        }

        Mem(byte[] bytes, int from, int capacity, boolean fixed) {
            this.bytes = bytes;
            this.from = from;
            this.capacity = capacity;
            this.fixed = fixed;
        }
    }

    private final Mem m;

    ByteBuf(Mem mem) {
        this.m = mem;
    }

    /** 包着另一个，读写都落在它上面。 */
    @Extra
    protected ByteBuf(ByteBuf source) {
        this(source.m);
    }

    // ---- 位置 ----

    public int capacity() {
        return this.m.capacity;
    }

    public ByteBufAllocator alloc() {
        return ByteBufAllocator.DEFAULT;
    }

    public int readerIndex() {
        return this.m.reader;
    }

    public ByteBuf readerIndex(int readerIndex) {
        if (readerIndex < 0 || readerIndex > this.m.writer) {
            throw new IndexOutOfBoundsException("readerIndex: " + readerIndex + " (expected: 0 <= readerIndex <= writerIndex(" + this.m.writer + "))");
        }
        this.m.reader = readerIndex;
        return this;
    }

    public int writerIndex() {
        return this.m.writer;
    }

    public ByteBuf writerIndex(int writerIndex) {
        if (writerIndex < this.m.reader || writerIndex > this.m.capacity) {
            throw new IndexOutOfBoundsException(
                    "writerIndex: " + writerIndex + " (expected: readerIndex(" + this.m.reader + ") <= writerIndex <= capacity(" + this.m.capacity + "))");
        }
        this.m.writer = writerIndex;
        return this;
    }

    public int readableBytes() {
        return this.m.writer - this.m.reader;
    }

    public boolean isReadable() {
        return this.readableBytes() > 0;
    }

    public boolean isReadable(int size) {
        return this.readableBytes() >= size;
    }

    public ByteBuf clear() {
        this.m.reader = 0;
        this.m.writer = 0;
        return this;
    }

    public ByteBuf markReaderIndex() {
        this.m.markedReader = this.m.reader;
        return this;
    }

    public ByteBuf resetReaderIndex() {
        return this.readerIndex(this.m.markedReader);
    }

    public ByteBuf markWriterIndex() {
        this.m.markedWriter = this.m.writer;
        return this;
    }

    public ByteBuf resetWriterIndex() {
        return this.writerIndex(this.m.markedWriter);
    }

    public ByteBuf ensureWritable(int size) {
        int need = this.m.writer + size;
        if (size < 0 || need < 0) {
            throw new IllegalArgumentException("minWritableBytes: " + size);
        }
        if (need > this.m.capacity) {
            if (this.m.fixed) {
                throw new IndexOutOfBoundsException("writerIndex(" + this.m.writer + ") + minWritableBytes(" + size + ") exceeds maxCapacity(" + this.m.capacity + ")");
            }
            this.m.bytes = Arrays.copyOf(this.m.bytes, Math.max(need, (int) Math.min(this.m.capacity * 2L, Integer.MAX_VALUE - 8)));
            this.m.capacity = this.m.bytes.length;
        }
        return this;
    }

    // ---- 按位置取和改 ----

    /** 第 index 个字节在数组里的下标，查过边界。 */
    private int at(int index, int length) {
        if (index < 0 || length < 0 || index > this.m.capacity - length) {
            throw new IndexOutOfBoundsException("index: " + index + ", length: " + length + " (expected: range(0, " + this.m.capacity + "))");
        }
        return this.m.from + index;
    }

    /** 从第 index 个起 n 个字节，大端拼成一个数，不带符号。 */
    private long get(int index, int n) {
        int at = this.at(index, n);
        long v = 0;
        for (int i = 0; i < n; i++) {
            v = v << 8 | this.m.bytes[at + i] & 0xFF;
        }
        return v;
    }

    private void set(int index, int n, long v) {
        int at = this.at(index, n);
        for (int i = n - 1; i >= 0; i--) {
            this.m.bytes[at + i] = (byte) v;
            v >>>= 8;
        }
    }

    public boolean getBoolean(int index) {
        return this.getByte(index) != 0;
    }

    public byte getByte(int index) {
        return (byte) this.get(index, 1);
    }

    public short getUnsignedByte(int index) {
        return (short) this.get(index, 1);
    }

    public short getShort(int index) {
        return (short) this.get(index, 2);
    }

    public int getUnsignedShort(int index) {
        return (int) this.get(index, 2);
    }

    public int getInt(int index) {
        return (int) this.get(index, 4);
    }

    public long getUnsignedInt(int index) {
        return this.get(index, 4);
    }

    public long getLong(int index) {
        return this.get(index, 8);
    }

    public float getFloat(int index) {
        return Float.intBitsToFloat(this.getInt(index));
    }

    public double getDouble(int index) {
        return Double.longBitsToDouble(this.getLong(index));
    }

    public ByteBuf getBytes(int index, byte[] dst) {
        System.arraycopy(this.m.bytes, this.at(index, dst.length), dst, 0, dst.length);
        return this;
    }

    public ByteBuf setBoolean(int index, boolean value) {
        return this.setByte(index, value ? 1 : 0);
    }

    public ByteBuf setByte(int index, int value) {
        this.set(index, 1, value);
        return this;
    }

    public ByteBuf setShort(int index, int value) {
        this.set(index, 2, value);
        return this;
    }

    public ByteBuf setInt(int index, int value) {
        this.set(index, 4, value);
        return this;
    }

    public ByteBuf setLong(int index, long value) {
        this.set(index, 8, value);
        return this;
    }

    // ---- 读 ----

    /** 往后读 n 个字节，返回从哪开始。 */
    private int take(int n) {
        if (n < 0 || n > this.readableBytes()) {
            throw new IndexOutOfBoundsException("readerIndex(" + this.m.reader + ") + length(" + n + ") exceeds writerIndex(" + this.m.writer + ")");
        }
        int at = this.m.reader;
        this.m.reader += n;
        return at;
    }

    public boolean readBoolean() {
        return this.readByte() != 0;
    }

    public byte readByte() {
        return this.getByte(this.take(1));
    }

    public short readUnsignedByte() {
        return this.getUnsignedByte(this.take(1));
    }

    public short readShort() {
        return this.getShort(this.take(2));
    }

    public int readUnsignedShort() {
        return this.getUnsignedShort(this.take(2));
    }

    public int readMedium() {
        return (int) this.get(this.take(3), 3) << 8 >> 8;
    }

    public int readUnsignedMedium() {
        return (int) this.get(this.take(3), 3);
    }

    public int readInt() {
        return this.getInt(this.take(4));
    }

    public long readUnsignedInt() {
        return this.getUnsignedInt(this.take(4));
    }

    public long readLong() {
        return this.getLong(this.take(8));
    }

    public char readChar() {
        return (char) this.readShort();
    }

    public float readFloat() {
        return Float.intBitsToFloat(this.readInt());
    }

    public double readDouble() {
        return Double.longBitsToDouble(this.readLong());
    }

    public ByteBuf readBytes(int length) {
        byte[] out = new byte[Math.min(Math.max(length, 0), this.readableBytes())];
        this.getBytes(this.take(length), out);
        return Unpooled.wrappedBuffer(out);
    }

    /** 和这一个共用内容，各有各的位置。 */
    public ByteBuf readSlice(int length) {
        return this.slice(this.take(length), length);
    }

    public ByteBuf readBytes(byte[] dst) {
        return this.readBytes(dst, 0, dst.length);
    }

    public ByteBuf readBytes(byte[] dst, int dstIndex, int length) {
        int from = this.take(length);
        System.arraycopy(this.m.bytes, this.at(from, length), dst, dstIndex, length);
        return this;
    }

    public ByteBuf readBytes(ByteBuf dst) {
        return this.readBytes(dst, dst.capacity() - dst.writerIndex());
    }

    public ByteBuf readBytes(ByteBuf dst, int length) {
        byte[] part = new byte[length];
        this.readBytes(part);
        dst.writeBytes(part);
        return this;
    }

    public ByteBuf skipBytes(int length) {
        this.take(length);
        return this;
    }

    // ---- 写 ----

    private void put(int n, long v) {
        this.ensureWritable(n);
        this.set(this.m.writer, n, v);
        this.m.writer += n;
    }

    public ByteBuf writeBoolean(boolean value) {
        this.put(1, value ? 1 : 0);
        return this;
    }

    public ByteBuf writeByte(int value) {
        this.put(1, value);
        return this;
    }

    public ByteBuf writeShort(int value) {
        this.put(2, value);
        return this;
    }

    public ByteBuf writeMedium(int value) {
        this.put(3, value);
        return this;
    }

    public ByteBuf writeInt(int value) {
        this.put(4, value);
        return this;
    }

    public ByteBuf writeLong(long value) {
        this.put(8, value);
        return this;
    }

    public ByteBuf writeChar(int value) {
        this.put(2, value);
        return this;
    }

    public ByteBuf writeFloat(float value) {
        this.put(4, Float.floatToRawIntBits(value));
        return this;
    }

    public ByteBuf writeDouble(double value) {
        this.put(8, Double.doubleToRawLongBits(value));
        return this;
    }

    public ByteBuf writeBytes(byte[] src) {
        return this.writeBytes(src, 0, src.length);
    }

    public ByteBuf writeBytes(byte[] src, int srcIndex, int length) {
        this.ensureWritable(length);
        System.arraycopy(src, srcIndex, this.m.bytes, this.at(this.m.writer, length), length);
        this.m.writer += length;
        return this;
    }

    /** 把 src 剩下的全搬过来。 */
    public ByteBuf writeBytes(ByteBuf src) {
        return this.writeBytes(src, src.readableBytes());
    }

    public ByteBuf writeBytes(ByteBuf src, int length) {
        byte[] part = new byte[length];
        src.readBytes(part);
        return this.writeBytes(part);
    }

    public ByteBuf writeZero(int length) {
        return this.writeBytes(new byte[length]);
    }

    // ---- 整段 ----

    public ByteBuf copy() {
        byte[] out = new byte[this.readableBytes()];
        this.getBytes(this.m.reader, out);
        return Unpooled.wrappedBuffer(out);
    }

    public ByteBuf slice() {
        return this.slice(this.m.reader, this.readableBytes());
    }

    public ByteBuf slice(int index, int length) {
        Mem part = new Mem(this.m.bytes, this.at(index, length), length, true);
        part.writer = length;
        return new Unpooled.Heap(part);
    }

    public boolean hasArray() {
        return true;
    }

    public byte[] array() {
        return this.m.bytes;
    }

    public int arrayOffset() {
        return this.m.from;
    }

    public String toString(Charset charset) {
        return this.toString(this.m.reader, this.readableBytes(), charset);
    }

    public String toString(int index, int length, Charset charset) {
        return new String(this.m.bytes, this.at(index, length), length, charset);
    }

    @Override
    public String toString() {
        return this.getClass().getSimpleName() + "(ridx: " + this.m.reader + ", widx: " + this.m.writer + ", cap: " + this.m.capacity + ")";
    }

    private byte[] rest() {
        int at = this.m.from + this.m.reader;
        return Arrays.copyOfRange(this.m.bytes, at, at + this.readableBytes());
    }

    /** 比剩下没读的内容。 */
    @Override
    public boolean equals(Object o) {
        return this == o || o instanceof ByteBuf that && Arrays.equals(this.rest(), that.rest());
    }

    @Override
    public int hashCode() {
        return Arrays.hashCode(this.rest());
    }

    @Override
    public int compareTo(ByteBuf that) {
        return Arrays.compareUnsigned(this.rest(), that.rest());
    }

    // ---- 引用计数：不用 ----

    public int refCnt() {
        return 1;
    }

    public ByteBuf retain() {
        return this;
    }

    public ByteBuf retain(int increment) {
        return this;
    }

    public boolean release() {
        return false;
    }

    public boolean release(int decrement) {
        return false;
    }
}
