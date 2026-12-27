package net.minecraft.network.codec;

import com.mojang.datafixers.util.Either;
import io.netty.buffer.ByteBuf;
import io.netty.handler.codec.DecoderException;
import io.netty.handler.codec.EncoderException;
import java.time.Instant;
import java.util.ArrayList;
import java.util.BitSet;
import java.util.Collection;
import java.util.List;
import java.util.Map;
import java.util.Optional;
import java.util.OptionalInt;
import java.util.function.BiFunction;
import java.util.function.IntFunction;
import java.util.function.ToIntFunction;
import net.minecraft.core.Holder;
import net.minecraft.core.Registry;
import net.minecraft.network.FriendlyByteBuf;
import net.minecraft.network.RegistryFriendlyByteBuf;
import net.minecraft.network.Utf8String;
import net.minecraft.network.VarInt;
import net.minecraft.network.VarLong;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;

/** 没做：NBT、Codec、JSON、向量、四元数、玩家档案、公钥、holder、holderSet。注册表里的东西按名字写，不按编号（桥里的注册表没有编号）。 */
public interface ByteBufCodecs {
    int MAX_INITIAL_COLLECTION_SIZE = 65536;

    StreamCodec<ByteBuf, Boolean> BOOL = StreamCodec.of(ByteBuf::writeBoolean, ByteBuf::readBoolean);
    StreamCodec<ByteBuf, Byte> BYTE = StreamCodec.of((output, value) -> output.writeByte(value), ByteBuf::readByte);
    StreamCodec<ByteBuf, Float> ROTATION_BYTE =
            BYTE.map(rot -> rot * 360 / 256.0F, angle -> (byte) (int) Math.floor(angle * 256.0F / 360.0F));
    StreamCodec<ByteBuf, Short> SHORT = StreamCodec.of((output, value) -> output.writeShort(value), ByteBuf::readShort);
    StreamCodec<ByteBuf, Integer> UNSIGNED_SHORT = StreamCodec.of(ByteBuf::writeShort, ByteBuf::readUnsignedShort);
    StreamCodec<ByteBuf, Integer> INT = StreamCodec.of(ByteBuf::writeInt, ByteBuf::readInt);
    StreamCodec<ByteBuf, Integer> VAR_INT = StreamCodec.of(VarInt::write, VarInt::read);
    StreamCodec<ByteBuf, OptionalInt> OPTIONAL_VAR_INT =
            VAR_INT.map(i -> i == 0 ? OptionalInt.empty() : OptionalInt.of(i - 1), o -> o.isPresent() ? o.getAsInt() + 1 : 0);
    StreamCodec<ByteBuf, Long> LONG = StreamCodec.of(ByteBuf::writeLong, ByteBuf::readLong);
    StreamCodec<ByteBuf, Long> VAR_LONG = StreamCodec.of(VarLong::write, VarLong::read);
    StreamCodec<ByteBuf, Float> FLOAT = StreamCodec.of(ByteBuf::writeFloat, ByteBuf::readFloat);
    StreamCodec<ByteBuf, Double> DOUBLE = StreamCodec.of(ByteBuf::writeDouble, ByteBuf::readDouble);
    StreamCodec<ByteBuf, byte[]> BYTE_ARRAY = StreamCodec.of(FriendlyByteBuf::writeByteArray, input -> FriendlyByteBuf.readByteArray(input));
    StreamCodec<ByteBuf, long[]> LONG_ARRAY = StreamCodec.of(FriendlyByteBuf::writeLongArray, input -> FriendlyByteBuf.readLongArray(input));
    StreamCodec<ByteBuf, BitSet> BIT_SET = LONG_ARRAY.map(BitSet::valueOf, BitSet::toLongArray);
    StreamCodec<ByteBuf, String> STRING_UTF8 = stringUtf8(32767);
    StreamCodec<ByteBuf, Integer> CONTAINER_ID = VAR_INT;
    StreamCodec<ByteBuf, String> PLAYER_NAME = stringUtf8(16);
    StreamCodec<ByteBuf, Integer> RGB_COLOR = StreamCodec.of(
            (output, value) -> output.writeMedium(value), input -> 0xFF000000 | input.readUnsignedMedium());
    StreamCodec<ByteBuf, Instant> INSTANT = LONG.map(Instant::ofEpochMilli, Instant::toEpochMilli);

    static StreamCodec<ByteBuf, byte[]> byteArray(int maxSize) {
        return StreamCodec.of((output, value) -> {
            if (value.length > maxSize) {
                throw new EncoderException("ByteArray with size " + value.length + " is bigger than allowed " + maxSize);
            }
            FriendlyByteBuf.writeByteArray(output, value);
        }, input -> FriendlyByteBuf.readByteArray(input, maxSize));
    }

    static StreamCodec<ByteBuf, String> stringUtf8(int maxStringLength) {
        return StreamCodec.of((output, value) -> Utf8String.write(output, value, maxStringLength), input -> Utf8String.read(input, maxStringLength));
    }

    static StreamCodec<ByteBuf, BitSet> fixedBitSet(int size) {
        return StreamCodec.of((output, value) -> FriendlyByteBuf.writeFixedBitSet(output, value, size), input -> FriendlyByteBuf.readFixedBitSet(input, size));
    }

    static <B extends ByteBuf, V> StreamCodec<B, Optional<V>> optional(StreamCodec<? super B, V> original) {
        return StreamCodec.of((output, value) -> {
            output.writeBoolean(value.isPresent());
            value.ifPresent(v -> original.encode(output, v));
        }, input -> input.readBoolean() ? Optional.of(original.decode(input)) : Optional.empty());
    }

    static int readCount(ByteBuf input, int maxSize) {
        int count = VarInt.read(input);
        if (count > maxSize) {
            throw new DecoderException(count + " elements exceeded max size of: " + maxSize);
        }
        return count;
    }

    static void writeCount(ByteBuf output, int count, int maxSize) {
        if (count > maxSize) {
            throw new EncoderException(count + " elements exceeded max size of: " + maxSize);
        }
        VarInt.write(output, count);
    }

    static <B extends ByteBuf, V, C extends Collection<V>> StreamCodec<B, C> collection(IntFunction<C> constructor, StreamCodec<? super B, V> elementCodec) {
        return collection(constructor, elementCodec, Integer.MAX_VALUE);
    }

    static <B extends ByteBuf, V, C extends Collection<V>> StreamCodec<B, C> collection(
            IntFunction<C> constructor, StreamCodec<? super B, V> elementCodec, int maxSize) {
        return StreamCodec.of((output, value) -> {
            writeCount(output, value.size(), maxSize);
            value.forEach(element -> elementCodec.encode(output, element));
        }, input -> {
            int count = readCount(input, maxSize);
            C result = constructor.apply(Math.min(count, MAX_INITIAL_COLLECTION_SIZE));
            for (int i = 0; i < count; i++) {
                result.add(elementCodec.decode(input));
            }
            return result;
        });
    }

    static <B extends ByteBuf, V, C extends Collection<V>> StreamCodec.CodecOperation<B, V, C> collection(IntFunction<C> constructor) {
        return original -> collection(constructor, original);
    }

    static <B extends ByteBuf, V, C extends Collection<V>> StreamCodec.CodecOperation<B, V, C> collection(IntFunction<C> constructor, int maxSize) {
        return original -> collection(constructor, original, maxSize);
    }

    static <B extends ByteBuf, V> StreamCodec.CodecOperation<B, V, List<V>> list() {
        return original -> collection(ArrayList::new, original);
    }

    static <B extends ByteBuf, V> StreamCodec.CodecOperation<B, V, List<V>> list(int maxSize) {
        return original -> collection(ArrayList::new, original, maxSize);
    }

    static <B extends ByteBuf, V, C extends Collection<V>> StreamCodec<B, C> fixedSizeCollection(
            IntFunction<C> constructor, StreamCodec<? super B, V> elementCodec, int size) {
        return StreamCodec.of((output, value) -> {
            if (value.size() != size) {
                throw new EncoderException("Invalid list size, expected " + size + ", but got " + value.size());
            }
            value.forEach(element -> elementCodec.encode(output, element));
        }, input -> {
            C result = constructor.apply(size);
            for (int i = 0; i < size; i++) {
                result.add(elementCodec.decode(input));
            }
            return result;
        });
    }

    static <B extends ByteBuf, V, C extends Collection<V>> StreamCodec.CodecOperation<B, V, C> fixedSizeCollection(IntFunction<C> constructor, int size) {
        return original -> fixedSizeCollection(constructor, original, size);
    }

    static <B extends ByteBuf, V> StreamCodec.CodecOperation<B, V, List<V>> fixedSizeList(int size) {
        return original -> fixedSizeCollection(ArrayList::new, original, size);
    }

    static <B extends ByteBuf, K, V, M extends Map<K, V>> StreamCodec<B, M> map(
            IntFunction<? extends M> constructor, StreamCodec<? super B, K> keyCodec, StreamCodec<? super B, V> valueCodec) {
        return map(constructor, keyCodec, valueCodec, Integer.MAX_VALUE);
    }

    static <B extends ByteBuf, K, V, M extends Map<K, V>> StreamCodec<B, M> map(
            IntFunction<? extends M> constructor, StreamCodec<? super B, K> keyCodec, StreamCodec<? super B, V> valueCodec, int maxSize) {
        return StreamCodec.of((output, map) -> {
            writeCount(output, map.size(), maxSize);
            map.forEach((k, v) -> {
                keyCodec.encode(output, k);
                valueCodec.encode(output, v);
            });
        }, input -> {
            int count = readCount(input, maxSize);
            M result = constructor.apply(Math.min(count, MAX_INITIAL_COLLECTION_SIZE));
            for (int i = 0; i < count; i++) {
                K key = keyCodec.decode(input);
                result.put(key, valueCodec.decode(input));
            }
            return result;
        });
    }

    static <B extends ByteBuf, L, R> StreamCodec<B, Either<L, R>> either(StreamCodec<? super B, L> leftCodec, StreamCodec<? super B, R> rightCodec) {
        return StreamCodec.of((output, value) -> value.ifLeft(left -> {
            output.writeBoolean(true);
            leftCodec.encode(output, left);
        }).ifRight(right -> {
            output.writeBoolean(false);
            rightCodec.encode(output, right);
        }), input -> input.readBoolean() ? Either.left(leftCodec.decode(input)) : Either.right(rightCodec.decode(input)));
    }

    /** 前面写上这一段有几个字节。 */
    static <B extends ByteBuf, V> StreamCodec.CodecOperation<B, V, V> lengthPrefixed(int maxSize, BiFunction<B, ByteBuf, B> decorator) {
        return original -> StreamCodec.of((output, value) -> {
            B scratch = decorator.apply(output, output.alloc().buffer());
            original.encode(scratch, value);
            int size = scratch.readableBytes();
            if (size > maxSize) {
                throw new EncoderException("Buffer size " + size + " is  larger than allowed limit of " + maxSize);
            }
            VarInt.write(output, size);
            output.writeBytes(scratch);
        }, input -> {
            int size = VarInt.read(input);
            if (size > maxSize) {
                throw new DecoderException("Buffer size " + size + " is larger than allowed limit of " + maxSize);
            }
            return original.decode(decorator.apply(input, input.readSlice(size)));
        });
    }

    static <V> StreamCodec.CodecOperation<ByteBuf, V, V> lengthPrefixed(int maxSize) {
        return lengthPrefixed(maxSize, (parent, child) -> child);
    }

    static <V> StreamCodec.CodecOperation<RegistryFriendlyByteBuf, V, V> registryFriendlyLengthPrefixed(int maxSize) {
        return lengthPrefixed(maxSize, (parent, child) -> new RegistryFriendlyByteBuf(child, parent.registryAccess()));
    }

    static <T> StreamCodec<ByteBuf, T> idMapper(IntFunction<T> byId, ToIntFunction<T> toId) {
        return StreamCodec.of((output, value) -> VarInt.write(output, toId.applyAsInt(value)), input -> byId.apply(VarInt.read(input)));
    }

    static <T> StreamCodec<RegistryFriendlyByteBuf, T> registry(ResourceKey<? extends Registry<T>> registryKey) {
        return StreamCodec.of((output, value) -> {
            Identifier id = output.registryAccess().<T>lookupOrThrow(registryKey).getKey(value);
            if (id == null) {
                throw new EncoderException("Can't find id for '" + value + "' in map " + registryKey);
            }
            Identifier.STREAM_CODEC.encode(output, id);
        }, input -> {
            Registry<T> registry = input.registryAccess().lookupOrThrow(registryKey);
            Identifier id = Identifier.STREAM_CODEC.decode(input);
            if (!registry.containsKey(id)) {
                throw new DecoderException("No value with id " + id + " in " + registryKey);
            }
            return registry.getValue(id);
        });
    }
}
