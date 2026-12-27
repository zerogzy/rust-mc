package net.minecraft.network.codec;

import com.mojang.datafixers.util.Function10;
import com.mojang.datafixers.util.Function11;
import com.mojang.datafixers.util.Function12;
import com.mojang.datafixers.util.Function13;
import com.mojang.datafixers.util.Function14;
import com.mojang.datafixers.util.Function3;
import com.mojang.datafixers.util.Function4;
import com.mojang.datafixers.util.Function5;
import com.mojang.datafixers.util.Function6;
import com.mojang.datafixers.util.Function7;
import com.mojang.datafixers.util.Function8;
import com.mojang.datafixers.util.Function9;
import io.netty.buffer.ByteBuf;
import java.util.function.BiFunction;
import java.util.function.Function;
import java.util.function.UnaryOperator;

/** 一种内容怎么写进、读出缓冲。composite 有几项就写几项，先后就是字节的先后（Java 从左到右算参数）。 */
public interface StreamCodec<B, V> extends StreamDecoder<B, V>, StreamEncoder<B, V> {
    static <B, V> StreamCodec<B, V> of(StreamEncoder<B, V> encoder, StreamDecoder<B, V> decoder) {
        return new StreamCodec<B, V>() {
            @Override
            public V decode(B input) {
                return decoder.decode(input);
            }

            @Override
            public void encode(B output, V value) {
                encoder.encode(output, value);
            }
        };
    }

    static <B, V> StreamCodec<B, V> ofMember(StreamMemberEncoder<B, V> encoder, StreamDecoder<B, V> decoder) {
        return of((output, value) -> encoder.encode(value, output), decoder);
    }

    static <B, V> StreamCodec<B, V> unit(V instance) {
        return of((output, value) -> {
            if (!value.equals(instance)) {
                throw new IllegalStateException("Can't encode '" + value + "', expected '" + instance + "'");
            }
        }, input -> instance);
    }

    default <O> StreamCodec<B, O> apply(StreamCodec.CodecOperation<B, V, O> operation) {
        return operation.apply(this);
    }

    default <O> StreamCodec<B, O> map(Function<? super V, ? extends O> to, Function<? super O, ? extends V> from) {
        return of((output, value) -> this.encode(output, from.apply(value)), input -> to.apply(this.decode(input)));
    }

    default <O extends ByteBuf> StreamCodec<O, V> mapStream(Function<O, ? extends B> operation) {
        return of((output, value) -> this.encode(operation.apply(output), value), input -> this.decode(operation.apply(input)));
    }

    @SuppressWarnings("unchecked")
    default <U> StreamCodec<B, U> dispatch(
            Function<? super U, ? extends V> type, Function<? super V, ? extends StreamCodec<? super B, ? extends U>> codec) {
        return of((output, value) -> {
            V key = type.apply(value);
            StreamCodec<B, U> valueCodec = (StreamCodec<B, U>) codec.apply(key);
            this.encode(output, key);
            valueCodec.encode(output, value);
        }, input -> codec.apply(this.decode(input)).decode(input));
    }

    static <B, C, T1> StreamCodec<B, C> composite(
            StreamCodec<? super B, T1> codec1, Function<C, T1> getter1,
            Function<T1, C> constructor) {
        return of((output, value) -> {
            codec1.encode(output, getter1.apply(value));
        }, input -> constructor.apply(codec1.decode(input)));
    }

    static <B, C, T1, T2> StreamCodec<B, C> composite(
            StreamCodec<? super B, T1> codec1, Function<C, T1> getter1,
            StreamCodec<? super B, T2> codec2, Function<C, T2> getter2,
            BiFunction<T1, T2, C> constructor) {
        return of((output, value) -> {
            codec1.encode(output, getter1.apply(value));
            codec2.encode(output, getter2.apply(value));
        }, input -> constructor.apply(codec1.decode(input), codec2.decode(input)));
    }

    static <B, C, T1, T2, T3> StreamCodec<B, C> composite(
            StreamCodec<? super B, T1> codec1, Function<C, T1> getter1,
            StreamCodec<? super B, T2> codec2, Function<C, T2> getter2,
            StreamCodec<? super B, T3> codec3, Function<C, T3> getter3,
            Function3<T1, T2, T3, C> constructor) {
        return of((output, value) -> {
            codec1.encode(output, getter1.apply(value));
            codec2.encode(output, getter2.apply(value));
            codec3.encode(output, getter3.apply(value));
        }, input -> constructor.apply(codec1.decode(input), codec2.decode(input), codec3.decode(input)));
    }

    static <B, C, T1, T2, T3, T4> StreamCodec<B, C> composite(
            StreamCodec<? super B, T1> codec1, Function<C, T1> getter1,
            StreamCodec<? super B, T2> codec2, Function<C, T2> getter2,
            StreamCodec<? super B, T3> codec3, Function<C, T3> getter3,
            StreamCodec<? super B, T4> codec4, Function<C, T4> getter4,
            Function4<T1, T2, T3, T4, C> constructor) {
        return of((output, value) -> {
            codec1.encode(output, getter1.apply(value));
            codec2.encode(output, getter2.apply(value));
            codec3.encode(output, getter3.apply(value));
            codec4.encode(output, getter4.apply(value));
        }, input -> constructor.apply(codec1.decode(input), codec2.decode(input), codec3.decode(input), codec4.decode(input)));
    }

    static <B, C, T1, T2, T3, T4, T5> StreamCodec<B, C> composite(
            StreamCodec<? super B, T1> codec1, Function<C, T1> getter1,
            StreamCodec<? super B, T2> codec2, Function<C, T2> getter2,
            StreamCodec<? super B, T3> codec3, Function<C, T3> getter3,
            StreamCodec<? super B, T4> codec4, Function<C, T4> getter4,
            StreamCodec<? super B, T5> codec5, Function<C, T5> getter5,
            Function5<T1, T2, T3, T4, T5, C> constructor) {
        return of((output, value) -> {
            codec1.encode(output, getter1.apply(value));
            codec2.encode(output, getter2.apply(value));
            codec3.encode(output, getter3.apply(value));
            codec4.encode(output, getter4.apply(value));
            codec5.encode(output, getter5.apply(value));
        }, input -> constructor.apply(codec1.decode(input), codec2.decode(input), codec3.decode(input), codec4.decode(input), codec5.decode(input)));
    }

    static <B, C, T1, T2, T3, T4, T5, T6> StreamCodec<B, C> composite(
            StreamCodec<? super B, T1> codec1, Function<C, T1> getter1,
            StreamCodec<? super B, T2> codec2, Function<C, T2> getter2,
            StreamCodec<? super B, T3> codec3, Function<C, T3> getter3,
            StreamCodec<? super B, T4> codec4, Function<C, T4> getter4,
            StreamCodec<? super B, T5> codec5, Function<C, T5> getter5,
            StreamCodec<? super B, T6> codec6, Function<C, T6> getter6,
            Function6<T1, T2, T3, T4, T5, T6, C> constructor) {
        return of((output, value) -> {
            codec1.encode(output, getter1.apply(value));
            codec2.encode(output, getter2.apply(value));
            codec3.encode(output, getter3.apply(value));
            codec4.encode(output, getter4.apply(value));
            codec5.encode(output, getter5.apply(value));
            codec6.encode(output, getter6.apply(value));
        }, input -> constructor.apply(codec1.decode(input), codec2.decode(input), codec3.decode(input), codec4.decode(input), codec5.decode(input), codec6.decode(input)));
    }

    static <B, C, T1, T2, T3, T4, T5, T6, T7> StreamCodec<B, C> composite(
            StreamCodec<? super B, T1> codec1, Function<C, T1> getter1,
            StreamCodec<? super B, T2> codec2, Function<C, T2> getter2,
            StreamCodec<? super B, T3> codec3, Function<C, T3> getter3,
            StreamCodec<? super B, T4> codec4, Function<C, T4> getter4,
            StreamCodec<? super B, T5> codec5, Function<C, T5> getter5,
            StreamCodec<? super B, T6> codec6, Function<C, T6> getter6,
            StreamCodec<? super B, T7> codec7, Function<C, T7> getter7,
            Function7<T1, T2, T3, T4, T5, T6, T7, C> constructor) {
        return of((output, value) -> {
            codec1.encode(output, getter1.apply(value));
            codec2.encode(output, getter2.apply(value));
            codec3.encode(output, getter3.apply(value));
            codec4.encode(output, getter4.apply(value));
            codec5.encode(output, getter5.apply(value));
            codec6.encode(output, getter6.apply(value));
            codec7.encode(output, getter7.apply(value));
        }, input -> constructor.apply(codec1.decode(input), codec2.decode(input), codec3.decode(input), codec4.decode(input), codec5.decode(input), codec6.decode(input), codec7.decode(input)));
    }

    static <B, C, T1, T2, T3, T4, T5, T6, T7, T8> StreamCodec<B, C> composite(
            StreamCodec<? super B, T1> codec1, Function<C, T1> getter1,
            StreamCodec<? super B, T2> codec2, Function<C, T2> getter2,
            StreamCodec<? super B, T3> codec3, Function<C, T3> getter3,
            StreamCodec<? super B, T4> codec4, Function<C, T4> getter4,
            StreamCodec<? super B, T5> codec5, Function<C, T5> getter5,
            StreamCodec<? super B, T6> codec6, Function<C, T6> getter6,
            StreamCodec<? super B, T7> codec7, Function<C, T7> getter7,
            StreamCodec<? super B, T8> codec8, Function<C, T8> getter8,
            Function8<T1, T2, T3, T4, T5, T6, T7, T8, C> constructor) {
        return of((output, value) -> {
            codec1.encode(output, getter1.apply(value));
            codec2.encode(output, getter2.apply(value));
            codec3.encode(output, getter3.apply(value));
            codec4.encode(output, getter4.apply(value));
            codec5.encode(output, getter5.apply(value));
            codec6.encode(output, getter6.apply(value));
            codec7.encode(output, getter7.apply(value));
            codec8.encode(output, getter8.apply(value));
        }, input -> constructor.apply(codec1.decode(input), codec2.decode(input), codec3.decode(input), codec4.decode(input), codec5.decode(input), codec6.decode(input), codec7.decode(input), codec8.decode(input)));
    }

    static <B, C, T1, T2, T3, T4, T5, T6, T7, T8, T9> StreamCodec<B, C> composite(
            StreamCodec<? super B, T1> codec1, Function<C, T1> getter1,
            StreamCodec<? super B, T2> codec2, Function<C, T2> getter2,
            StreamCodec<? super B, T3> codec3, Function<C, T3> getter3,
            StreamCodec<? super B, T4> codec4, Function<C, T4> getter4,
            StreamCodec<? super B, T5> codec5, Function<C, T5> getter5,
            StreamCodec<? super B, T6> codec6, Function<C, T6> getter6,
            StreamCodec<? super B, T7> codec7, Function<C, T7> getter7,
            StreamCodec<? super B, T8> codec8, Function<C, T8> getter8,
            StreamCodec<? super B, T9> codec9, Function<C, T9> getter9,
            Function9<T1, T2, T3, T4, T5, T6, T7, T8, T9, C> constructor) {
        return of((output, value) -> {
            codec1.encode(output, getter1.apply(value));
            codec2.encode(output, getter2.apply(value));
            codec3.encode(output, getter3.apply(value));
            codec4.encode(output, getter4.apply(value));
            codec5.encode(output, getter5.apply(value));
            codec6.encode(output, getter6.apply(value));
            codec7.encode(output, getter7.apply(value));
            codec8.encode(output, getter8.apply(value));
            codec9.encode(output, getter9.apply(value));
        }, input -> constructor.apply(codec1.decode(input), codec2.decode(input), codec3.decode(input), codec4.decode(input), codec5.decode(input), codec6.decode(input), codec7.decode(input), codec8.decode(input), codec9.decode(input)));
    }

    static <B, C, T1, T2, T3, T4, T5, T6, T7, T8, T9, T10> StreamCodec<B, C> composite(
            StreamCodec<? super B, T1> codec1, Function<C, T1> getter1,
            StreamCodec<? super B, T2> codec2, Function<C, T2> getter2,
            StreamCodec<? super B, T3> codec3, Function<C, T3> getter3,
            StreamCodec<? super B, T4> codec4, Function<C, T4> getter4,
            StreamCodec<? super B, T5> codec5, Function<C, T5> getter5,
            StreamCodec<? super B, T6> codec6, Function<C, T6> getter6,
            StreamCodec<? super B, T7> codec7, Function<C, T7> getter7,
            StreamCodec<? super B, T8> codec8, Function<C, T8> getter8,
            StreamCodec<? super B, T9> codec9, Function<C, T9> getter9,
            StreamCodec<? super B, T10> codec10, Function<C, T10> getter10,
            Function10<T1, T2, T3, T4, T5, T6, T7, T8, T9, T10, C> constructor) {
        return of((output, value) -> {
            codec1.encode(output, getter1.apply(value));
            codec2.encode(output, getter2.apply(value));
            codec3.encode(output, getter3.apply(value));
            codec4.encode(output, getter4.apply(value));
            codec5.encode(output, getter5.apply(value));
            codec6.encode(output, getter6.apply(value));
            codec7.encode(output, getter7.apply(value));
            codec8.encode(output, getter8.apply(value));
            codec9.encode(output, getter9.apply(value));
            codec10.encode(output, getter10.apply(value));
        }, input -> constructor.apply(codec1.decode(input), codec2.decode(input), codec3.decode(input), codec4.decode(input), codec5.decode(input), codec6.decode(input), codec7.decode(input), codec8.decode(input), codec9.decode(input), codec10.decode(input)));
    }

    static <B, C, T1, T2, T3, T4, T5, T6, T7, T8, T9, T10, T11> StreamCodec<B, C> composite(
            StreamCodec<? super B, T1> codec1, Function<C, T1> getter1,
            StreamCodec<? super B, T2> codec2, Function<C, T2> getter2,
            StreamCodec<? super B, T3> codec3, Function<C, T3> getter3,
            StreamCodec<? super B, T4> codec4, Function<C, T4> getter4,
            StreamCodec<? super B, T5> codec5, Function<C, T5> getter5,
            StreamCodec<? super B, T6> codec6, Function<C, T6> getter6,
            StreamCodec<? super B, T7> codec7, Function<C, T7> getter7,
            StreamCodec<? super B, T8> codec8, Function<C, T8> getter8,
            StreamCodec<? super B, T9> codec9, Function<C, T9> getter9,
            StreamCodec<? super B, T10> codec10, Function<C, T10> getter10,
            StreamCodec<? super B, T11> codec11, Function<C, T11> getter11,
            Function11<T1, T2, T3, T4, T5, T6, T7, T8, T9, T10, T11, C> constructor) {
        return of((output, value) -> {
            codec1.encode(output, getter1.apply(value));
            codec2.encode(output, getter2.apply(value));
            codec3.encode(output, getter3.apply(value));
            codec4.encode(output, getter4.apply(value));
            codec5.encode(output, getter5.apply(value));
            codec6.encode(output, getter6.apply(value));
            codec7.encode(output, getter7.apply(value));
            codec8.encode(output, getter8.apply(value));
            codec9.encode(output, getter9.apply(value));
            codec10.encode(output, getter10.apply(value));
            codec11.encode(output, getter11.apply(value));
        }, input -> constructor.apply(codec1.decode(input), codec2.decode(input), codec3.decode(input), codec4.decode(input), codec5.decode(input), codec6.decode(input), codec7.decode(input), codec8.decode(input), codec9.decode(input), codec10.decode(input), codec11.decode(input)));
    }

    static <B, C, T1, T2, T3, T4, T5, T6, T7, T8, T9, T10, T11, T12> StreamCodec<B, C> composite(
            StreamCodec<? super B, T1> codec1, Function<C, T1> getter1,
            StreamCodec<? super B, T2> codec2, Function<C, T2> getter2,
            StreamCodec<? super B, T3> codec3, Function<C, T3> getter3,
            StreamCodec<? super B, T4> codec4, Function<C, T4> getter4,
            StreamCodec<? super B, T5> codec5, Function<C, T5> getter5,
            StreamCodec<? super B, T6> codec6, Function<C, T6> getter6,
            StreamCodec<? super B, T7> codec7, Function<C, T7> getter7,
            StreamCodec<? super B, T8> codec8, Function<C, T8> getter8,
            StreamCodec<? super B, T9> codec9, Function<C, T9> getter9,
            StreamCodec<? super B, T10> codec10, Function<C, T10> getter10,
            StreamCodec<? super B, T11> codec11, Function<C, T11> getter11,
            StreamCodec<? super B, T12> codec12, Function<C, T12> getter12,
            Function12<T1, T2, T3, T4, T5, T6, T7, T8, T9, T10, T11, T12, C> constructor) {
        return of((output, value) -> {
            codec1.encode(output, getter1.apply(value));
            codec2.encode(output, getter2.apply(value));
            codec3.encode(output, getter3.apply(value));
            codec4.encode(output, getter4.apply(value));
            codec5.encode(output, getter5.apply(value));
            codec6.encode(output, getter6.apply(value));
            codec7.encode(output, getter7.apply(value));
            codec8.encode(output, getter8.apply(value));
            codec9.encode(output, getter9.apply(value));
            codec10.encode(output, getter10.apply(value));
            codec11.encode(output, getter11.apply(value));
            codec12.encode(output, getter12.apply(value));
        }, input -> constructor.apply(codec1.decode(input), codec2.decode(input), codec3.decode(input), codec4.decode(input), codec5.decode(input), codec6.decode(input), codec7.decode(input), codec8.decode(input), codec9.decode(input), codec10.decode(input), codec11.decode(input), codec12.decode(input)));
    }

    static <B, C, T1, T2, T3, T4, T5, T6, T7, T8, T9, T10, T11, T12, T13> StreamCodec<B, C> composite(
            StreamCodec<? super B, T1> codec1, Function<C, T1> getter1,
            StreamCodec<? super B, T2> codec2, Function<C, T2> getter2,
            StreamCodec<? super B, T3> codec3, Function<C, T3> getter3,
            StreamCodec<? super B, T4> codec4, Function<C, T4> getter4,
            StreamCodec<? super B, T5> codec5, Function<C, T5> getter5,
            StreamCodec<? super B, T6> codec6, Function<C, T6> getter6,
            StreamCodec<? super B, T7> codec7, Function<C, T7> getter7,
            StreamCodec<? super B, T8> codec8, Function<C, T8> getter8,
            StreamCodec<? super B, T9> codec9, Function<C, T9> getter9,
            StreamCodec<? super B, T10> codec10, Function<C, T10> getter10,
            StreamCodec<? super B, T11> codec11, Function<C, T11> getter11,
            StreamCodec<? super B, T12> codec12, Function<C, T12> getter12,
            StreamCodec<? super B, T13> codec13, Function<C, T13> getter13,
            Function13<T1, T2, T3, T4, T5, T6, T7, T8, T9, T10, T11, T12, T13, C> constructor) {
        return of((output, value) -> {
            codec1.encode(output, getter1.apply(value));
            codec2.encode(output, getter2.apply(value));
            codec3.encode(output, getter3.apply(value));
            codec4.encode(output, getter4.apply(value));
            codec5.encode(output, getter5.apply(value));
            codec6.encode(output, getter6.apply(value));
            codec7.encode(output, getter7.apply(value));
            codec8.encode(output, getter8.apply(value));
            codec9.encode(output, getter9.apply(value));
            codec10.encode(output, getter10.apply(value));
            codec11.encode(output, getter11.apply(value));
            codec12.encode(output, getter12.apply(value));
            codec13.encode(output, getter13.apply(value));
        }, input -> constructor.apply(codec1.decode(input), codec2.decode(input), codec3.decode(input), codec4.decode(input), codec5.decode(input), codec6.decode(input), codec7.decode(input), codec8.decode(input), codec9.decode(input), codec10.decode(input), codec11.decode(input), codec12.decode(input), codec13.decode(input)));
    }

    static <B, C, T1, T2, T3, T4, T5, T6, T7, T8, T9, T10, T11, T12, T13, T14> StreamCodec<B, C> composite(
            StreamCodec<? super B, T1> codec1, Function<C, T1> getter1,
            StreamCodec<? super B, T2> codec2, Function<C, T2> getter2,
            StreamCodec<? super B, T3> codec3, Function<C, T3> getter3,
            StreamCodec<? super B, T4> codec4, Function<C, T4> getter4,
            StreamCodec<? super B, T5> codec5, Function<C, T5> getter5,
            StreamCodec<? super B, T6> codec6, Function<C, T6> getter6,
            StreamCodec<? super B, T7> codec7, Function<C, T7> getter7,
            StreamCodec<? super B, T8> codec8, Function<C, T8> getter8,
            StreamCodec<? super B, T9> codec9, Function<C, T9> getter9,
            StreamCodec<? super B, T10> codec10, Function<C, T10> getter10,
            StreamCodec<? super B, T11> codec11, Function<C, T11> getter11,
            StreamCodec<? super B, T12> codec12, Function<C, T12> getter12,
            StreamCodec<? super B, T13> codec13, Function<C, T13> getter13,
            StreamCodec<? super B, T14> codec14, Function<C, T14> getter14,
            Function14<T1, T2, T3, T4, T5, T6, T7, T8, T9, T10, T11, T12, T13, T14, C> constructor) {
        return of((output, value) -> {
            codec1.encode(output, getter1.apply(value));
            codec2.encode(output, getter2.apply(value));
            codec3.encode(output, getter3.apply(value));
            codec4.encode(output, getter4.apply(value));
            codec5.encode(output, getter5.apply(value));
            codec6.encode(output, getter6.apply(value));
            codec7.encode(output, getter7.apply(value));
            codec8.encode(output, getter8.apply(value));
            codec9.encode(output, getter9.apply(value));
            codec10.encode(output, getter10.apply(value));
            codec11.encode(output, getter11.apply(value));
            codec12.encode(output, getter12.apply(value));
            codec13.encode(output, getter13.apply(value));
            codec14.encode(output, getter14.apply(value));
        }, input -> constructor.apply(codec1.decode(input), codec2.decode(input), codec3.decode(input), codec4.decode(input), codec5.decode(input), codec6.decode(input), codec7.decode(input), codec8.decode(input), codec9.decode(input), codec10.decode(input), codec11.decode(input), codec12.decode(input), codec13.decode(input), codec14.decode(input)));
    }

    /** 内容里又有同一种内容的。 */
    static <B, T> StreamCodec<B, T> recursive(UnaryOperator<StreamCodec<B, T>> factory) {
        return new StreamCodec<B, T>() {
            private StreamCodec<B, T> inner;

            private StreamCodec<B, T> inner() {
                if (this.inner == null) {
                    this.inner = factory.apply(this);
                }
                return this.inner;
            }

            @Override
            public T decode(B input) {
                return this.inner().decode(input);
            }

            @Override
            public void encode(B output, T value) {
                this.inner().encode(output, value);
            }
        };
    }

    @SuppressWarnings("unchecked")
    default <S extends B> StreamCodec<S, V> cast() {
        return (StreamCodec<S, V>) this;
    }

    @FunctionalInterface
    interface CodecOperation<B, S, T> {
        StreamCodec<B, T> apply(StreamCodec<B, S> original);
    }
}
