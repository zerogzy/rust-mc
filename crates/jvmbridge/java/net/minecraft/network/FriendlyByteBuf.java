package net.minecraft.network;

import com.mojang.datafixers.util.Either;
import io.netty.buffer.ByteBuf;
import io.netty.handler.codec.DecoderException;
import io.netty.handler.codec.EncoderException;
import java.util.Arrays;
import java.util.BitSet;
import java.util.EnumSet;
import java.util.Optional;
import java.util.UUID;
import java.util.function.Consumer;
import java.util.function.IntFunction;
import java.util.function.ToIntFunction;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Registry;
import net.minecraft.network.codec.StreamDecoder;
import net.minecraft.network.codec.StreamEncoder;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import net.minecraft.world.level.ChunkPos;

/** 没做：NBT、Codec、JSON、GlobalPos、向量、四元数、时刻、公钥。 */
public class FriendlyByteBuf extends ByteBuf {
    public static final short MAX_STRING_LENGTH = 32767;
    public static final int MAX_COMPONENT_STRING_LENGTH = 262144;

    public FriendlyByteBuf(ByteBuf source) {
        super(source);
    }

    // ---- 一组 ----

    public void readWithCount(Consumer<FriendlyByteBuf> reader) {
        int count = this.readVarInt();
        for (int i = 0; i < count; i++) {
            reader.accept(this);
        }
    }

    public <E extends Enum<E>> void writeEnumSet(EnumSet<E> set, Class<E> clazz) {
        E[] values = clazz.getEnumConstants();
        BitSet mask = new BitSet(values.length);
        for (int i = 0; i < values.length; i++) {
            mask.set(i, set.contains(values[i]));
        }
        this.writeFixedBitSet(mask, values.length);
    }

    public <E extends Enum<E>> EnumSet<E> readEnumSet(Class<E> clazz) {
        E[] values = clazz.getEnumConstants();
        BitSet mask = this.readFixedBitSet(values.length);
        EnumSet<E> result = EnumSet.noneOf(clazz);
        for (int i = 0; i < values.length; i++) {
            if (mask.get(i)) {
                result.add(values[i]);
            }
        }
        return result;
    }

    public <T> void writeOptional(Optional<T> value, StreamEncoder<? super FriendlyByteBuf, T> valueWriter) {
        writeNullable(this, value.orElse(null), valueWriter);
    }

    public <T> Optional<T> readOptional(StreamDecoder<? super FriendlyByteBuf, T> valueReader) {
        return this.readBoolean() ? Optional.of(valueReader.decode(this)) : Optional.empty();
    }

    public <L, R> void writeEither(Either<L, R> value, StreamEncoder<? super FriendlyByteBuf, L> leftWriter, StreamEncoder<? super FriendlyByteBuf, R> rightWriter) {
        value.ifLeft(left -> {
            this.writeBoolean(true);
            leftWriter.encode(this, left);
        }).ifRight(right -> {
            this.writeBoolean(false);
            rightWriter.encode(this, right);
        });
    }

    public <L, R> Either<L, R> readEither(StreamDecoder<? super FriendlyByteBuf, L> leftReader, StreamDecoder<? super FriendlyByteBuf, R> rightReader) {
        return this.readBoolean() ? Either.left(leftReader.decode(this)) : Either.right(rightReader.decode(this));
    }

    public <T> T readNullable(StreamDecoder<? super FriendlyByteBuf, T> valueDecoder) {
        return readNullable(this, valueDecoder);
    }

    public static <T, B extends ByteBuf> T readNullable(B input, StreamDecoder<? super B, T> valueDecoder) {
        return input.readBoolean() ? valueDecoder.decode(input) : null;
    }

    public <T> void writeNullable(T value, StreamEncoder<? super FriendlyByteBuf, T> valueEncoder) {
        writeNullable(this, value, valueEncoder);
    }

    public static <T, B extends ByteBuf> void writeNullable(B output, T value, StreamEncoder<? super B, T> valueEncoder) {
        output.writeBoolean(value != null);
        if (value != null) {
            valueEncoder.encode(output, value);
        }
    }

    // ---- 数组 ----

    public byte[] readByteArray() {
        return readByteArray(this);
    }

    public static byte[] readByteArray(ByteBuf input) {
        return readByteArray(input, input.readableBytes());
    }

    public FriendlyByteBuf writeByteArray(byte[] bytes) {
        writeByteArray(this, bytes);
        return this;
    }

    public static void writeByteArray(ByteBuf output, byte[] bytes) {
        VarInt.write(output, bytes.length);
        output.writeBytes(bytes);
    }

    public byte[] readByteArray(int maxSize) {
        return readByteArray(this, maxSize);
    }

    public static byte[] readByteArray(ByteBuf input, int maxSize) {
        byte[] bytes = new byte[size("ByteArray", input, maxSize)];
        input.readBytes(bytes);
        return bytes;
    }

    private static int size(String what, ByteBuf input, int maxSize) {
        int size = VarInt.read(input);
        if (size > maxSize) {
            throw new DecoderException(what + " with size " + size + " is bigger than allowed " + maxSize);
        }
        return size;
    }

    public FriendlyByteBuf writeVarIntArray(int[] ints) {
        this.writeVarInt(ints.length);
        for (int i : ints) {
            this.writeVarInt(i);
        }
        return this;
    }

    public int[] readVarIntArray() {
        return this.readVarIntArray(this.readableBytes());
    }

    public int[] readVarIntArray(int maxSize) {
        int[] ints = new int[size("VarIntArray", this, maxSize)];
        Arrays.setAll(ints, i -> this.readVarInt());
        return ints;
    }

    public FriendlyByteBuf writeLongArray(long[] longs) {
        writeLongArray(this, longs);
        return this;
    }

    public static void writeLongArray(ByteBuf output, long[] longs) {
        VarInt.write(output, longs.length);
        for (long l : longs) {
            output.writeLong(l);
        }
    }

    public long[] readLongArray() {
        return readLongArray(this);
    }

    public static long[] readLongArray(ByteBuf input) {
        // 先读个数再算上限，和原版一样
        int size = VarInt.read(input);
        int maxSize = input.readableBytes() / 8;
        if (size > maxSize) {
            throw new DecoderException("LongArray with size " + size + " is bigger than allowed " + maxSize);
        }
        long[] longs = new long[size];
        Arrays.setAll(longs, i -> input.readLong());
        return longs;
    }

    public BitSet readBitSet() {
        return BitSet.valueOf(this.readLongArray());
    }

    public void writeBitSet(BitSet bitSet) {
        this.writeLongArray(bitSet.toLongArray());
    }

    public BitSet readFixedBitSet(int size) {
        return readFixedBitSet(this, size);
    }

    public void writeFixedBitSet(BitSet bitSet, int size) {
        writeFixedBitSet(this, bitSet, size);
    }

    public static BitSet readFixedBitSet(ByteBuf input, int size) {
        byte[] bytes = new byte[Math.ceilDiv(size, 8)];
        input.readBytes(bytes);
        return BitSet.valueOf(bytes);
    }

    public static void writeFixedBitSet(ByteBuf output, BitSet bitSet, int size) {
        if (bitSet.length() > size) {
            throw new EncoderException("BitSet is larger than expected size (" + bitSet.length() + ">" + size + ")");
        }
        output.writeBytes(Arrays.copyOf(bitSet.toByteArray(), Math.ceilDiv(size, 8)));
    }

    // ---- 单个的 ----

    public ChunkPos readChunkPos() {
        return readChunkPos(this);
    }

    public static ChunkPos readChunkPos(ByteBuf input) {
        return ChunkPos.unpack(input.readLong());
    }

    public FriendlyByteBuf writeChunkPos(ChunkPos pos) {
        writeChunkPos(this, pos);
        return this;
    }

    public static void writeChunkPos(ByteBuf output, ChunkPos chunkPos) {
        output.writeLong(chunkPos.pack());
    }

    public int readContainerId() {
        return this.readVarInt();
    }

    public static int readContainerId(ByteBuf input) {
        return VarInt.read(input);
    }

    public void writeContainerId(int id) {
        this.writeVarInt(id);
    }

    public static void writeContainerId(ByteBuf output, int id) {
        VarInt.write(output, id);
    }

    public BlockPos readBlockPos() {
        return readBlockPos(this);
    }

    public static BlockPos readBlockPos(ByteBuf input) {
        return BlockPos.of(input.readLong());
    }

    public FriendlyByteBuf writeBlockPos(BlockPos pos) {
        writeBlockPos(this, pos);
        return this;
    }

    public static void writeBlockPos(ByteBuf output, BlockPos pos) {
        output.writeLong(pos.asLong());
    }

    public <T extends Enum<T>> T readEnum(Class<T> clazz) {
        return clazz.getEnumConstants()[this.readVarInt()];
    }

    public FriendlyByteBuf writeEnum(Enum<?> value) {
        return this.writeVarInt(value.ordinal());
    }

    public <T> T readById(IntFunction<T> converter) {
        return converter.apply(this.readVarInt());
    }

    public <T> FriendlyByteBuf writeById(ToIntFunction<T> converter, T value) {
        return this.writeVarInt(converter.applyAsInt(value));
    }

    public int readVarInt() {
        return VarInt.read(this);
    }

    public long readVarLong() {
        return VarLong.read(this);
    }

    public FriendlyByteBuf writeVarInt(int value) {
        VarInt.write(this, value);
        return this;
    }

    public FriendlyByteBuf writeVarLong(long value) {
        VarLong.write(this, value);
        return this;
    }

    public FriendlyByteBuf writeUUID(UUID uuid) {
        writeUUID(this, uuid);
        return this;
    }

    public static void writeUUID(ByteBuf output, UUID uuid) {
        output.writeLong(uuid.getMostSignificantBits());
        output.writeLong(uuid.getLeastSignificantBits());
    }

    public UUID readUUID() {
        return readUUID(this);
    }

    public static UUID readUUID(ByteBuf input) {
        return new UUID(input.readLong(), input.readLong());
    }

    public String readUtf() {
        return this.readUtf(MAX_STRING_LENGTH);
    }

    public String readUtf(int maxLength) {
        return Utf8String.read(this, maxLength);
    }

    public FriendlyByteBuf writeUtf(String value) {
        return this.writeUtf(value, MAX_STRING_LENGTH);
    }

    public FriendlyByteBuf writeUtf(String value, int maxLength) {
        Utf8String.write(this, value, maxLength);
        return this;
    }

    public Identifier readIdentifier() {
        return Identifier.parse(this.readUtf(MAX_STRING_LENGTH));
    }

    public FriendlyByteBuf writeIdentifier(Identifier identifier) {
        this.writeUtf(identifier.toString());
        return this;
    }

    public <T> ResourceKey<T> readResourceKey(ResourceKey<? extends Registry<T>> registry) {
        return ResourceKey.create(registry, this.readIdentifier());
    }

    public void writeResourceKey(ResourceKey<?> key) {
        this.writeIdentifier(key.identifier());
    }

    // ---- 返回自己的：模组编译时记下的返回类型是这个类 ----

    @Override
    public FriendlyByteBuf readerIndex(int readerIndex) {
        super.readerIndex(readerIndex);
        return this;
    }

    @Override
    public FriendlyByteBuf writerIndex(int writerIndex) {
        super.writerIndex(writerIndex);
        return this;
    }

    @Override
    public FriendlyByteBuf clear() {
        super.clear();
        return this;
    }

    @Override
    public FriendlyByteBuf markReaderIndex() {
        super.markReaderIndex();
        return this;
    }

    @Override
    public FriendlyByteBuf resetReaderIndex() {
        super.resetReaderIndex();
        return this;
    }

    @Override
    public FriendlyByteBuf ensureWritable(int size) {
        super.ensureWritable(size);
        return this;
    }

    @Override
    public FriendlyByteBuf readBytes(byte[] dst) {
        super.readBytes(dst);
        return this;
    }

    @Override
    public FriendlyByteBuf skipBytes(int length) {
        super.skipBytes(length);
        return this;
    }

    @Override
    public FriendlyByteBuf writeBoolean(boolean value) {
        super.writeBoolean(value);
        return this;
    }

    @Override
    public FriendlyByteBuf writeByte(int value) {
        super.writeByte(value);
        return this;
    }

    @Override
    public FriendlyByteBuf writeShort(int value) {
        super.writeShort(value);
        return this;
    }

    @Override
    public FriendlyByteBuf writeMedium(int value) {
        super.writeMedium(value);
        return this;
    }

    @Override
    public FriendlyByteBuf writeInt(int value) {
        super.writeInt(value);
        return this;
    }

    @Override
    public FriendlyByteBuf writeLong(long value) {
        super.writeLong(value);
        return this;
    }

    @Override
    public FriendlyByteBuf writeChar(int value) {
        super.writeChar(value);
        return this;
    }

    @Override
    public FriendlyByteBuf writeFloat(float value) {
        super.writeFloat(value);
        return this;
    }

    @Override
    public FriendlyByteBuf writeDouble(double value) {
        super.writeDouble(value);
        return this;
    }

    @Override
    public FriendlyByteBuf writeBytes(byte[] src) {
        super.writeBytes(src);
        return this;
    }

    @Override
    public FriendlyByteBuf writeBytes(byte[] src, int srcIndex, int length) {
        super.writeBytes(src, srcIndex, length);
        return this;
    }

    @Override
    public FriendlyByteBuf writeBytes(ByteBuf src) {
        super.writeBytes(src);
        return this;
    }

    @Override
    public FriendlyByteBuf writeBytes(ByteBuf src, int length) {
        super.writeBytes(src, length);
        return this;
    }

    @Override
    public FriendlyByteBuf writeZero(int length) {
        super.writeZero(length);
        return this;
    }

    @Override
    public FriendlyByteBuf retain() {
        return this;
    }

    @Override
    public FriendlyByteBuf retain(int increment) {
        return this;
    }
}
