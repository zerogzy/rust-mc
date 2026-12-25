package com.mojang.serialization;

import com.mojang.datafixers.util.Either;
import com.mojang.serialization.codecs.PrimitiveCodec;
import com.mojang.serialization.codecs.UnboundedMapCodec;
import java.util.ArrayList;
import java.util.Collections;
import java.util.List;
import java.util.Map;
import java.util.Optional;
import java.util.function.Function;
import java.util.function.Supplier;
import net.rmc.Extra;

/**
 * DFU 的同名接口（不在原版 jar 里，是它带的库），只管读：从 net.rmc.Json 解析出的树
 * （对象是 Map、数组是 List、整数是 Long、小数是 Double、还有 String、Boolean、null）解码成值。
 *
 * <p>方法名和签名照 DFU 10.0.21，模组的类文件才链接得上；内部不是 DFU 的结构：没有 DynamicOps、没有编码
 * （encode、encodeStart 抛 UnsupportedOperationException）、没有 Lifecycle 和部分结果。
 * 桥解码走 rmcDecode；模组自己实现 Codec 接口（重写 decode、encode）的，桥解不了，rmcDecode 返回错误。
 *
 * <p>DFU 有、这里没有的：pair、mapPair、mapEither、compoundList、simpleMap、dispatchedMap、optionalField、
 * partialDispatch、mapResult、promotePartial、deprecated、withLifecycle、BYTE_BUFFER、INT_STREAM、LONG_STREAM、PASSTHROUGH、EMPTY、
 * 收 Lifecycle 的那几个 optionalFieldOf。
 */
@Extra
public interface Codec<A> extends Encoder<A>, Decoder<A> {
    // 照 JsonOps：布尔也认数（非 0 是真），数也认布尔（1 和 0），字符串只认字符串
    PrimitiveCodec<Boolean> BOOL = Codecs.primitive("Bool", json -> {
        if (json instanceof Boolean b) {
            return DataResult.success(b);
        }
        if (json instanceof Number n) {
            return DataResult.success(n.byteValue() != 0);
        }
        return DataResult.error(() -> "Not a boolean: " + Codecs.show(json));
    });
    PrimitiveCodec<Byte> BYTE = Codecs.numeric("Byte", Number::byteValue);
    PrimitiveCodec<Short> SHORT = Codecs.numeric("Short", Number::shortValue);
    PrimitiveCodec<Integer> INT = Codecs.numeric("Int", Number::intValue);
    PrimitiveCodec<Long> LONG = Codecs.numeric("Long", Number::longValue);
    PrimitiveCodec<Float> FLOAT = Codecs.numeric("Float", Number::floatValue);
    PrimitiveCodec<Double> DOUBLE = Codecs.numeric("Double", Number::doubleValue);
    PrimitiveCodec<String> STRING = Codecs.primitive("String",
            json -> json instanceof String s ? DataResult.success(s) : DataResult.error(() -> "Not a string: " + Codecs.show(json)));

    /** 桥自己的：从 net.rmc.Json 的树解码。DFU 没有这个方法。 */
    default DataResult<A> rmcDecode(Object json) {
        return DataResult.error(() -> "这个 Codec 不是兼容桥造的（模组自己实现了 Codec 接口），桥解不了：" + this);
    }

    default Codec<A> stable() {
        return this;
    }

    // ---- 两种里的一种 ----

    /** 先试第一个，不行再试第二个。 */
    static <F, S> Codec<Either<F, S>> either(Codec<F> first, Codec<S> second) {
        return Codecs.of("EitherCodec[" + first + ", " + second + "]", json -> {
            DataResult<F> a = first.rmcDecode(json);
            if (a.isSuccess()) {
                return a.map(Either::left);
            }
            DataResult<S> b = second.rmcDecode(json);
            if (b.isSuccess()) {
                return b.map(Either::right);
            }
            return DataResult.error(() -> "Failed to parse either. First: " + message(a) + "; Second: " + message(b));
        });
    }

    /** 恰好一个读得出来才算数。 */
    static <F, S> Codec<Either<F, S>> xor(Codec<F> first, Codec<S> second) {
        return Codecs.of("XorCodec[" + first + ", " + second + "]", json -> {
            DataResult<F> a = first.rmcDecode(json);
            DataResult<S> b = second.rmcDecode(json);
            if (a.isSuccess() && b.isSuccess()) {
                return DataResult.error(() -> "Both alternatives read successfully, can not pick the correct one; first: "
                        + a.getOrThrow() + " second: " + b.getOrThrow());
            }
            if (a.isSuccess()) {
                return a.map(Either::left);
            }
            if (b.isSuccess()) {
                return b.map(Either::right);
            }
            return DataResult.error(() -> "Failed to parse either. First: " + message(a) + "; Second: " + message(b));
        });
    }

    private static String message(DataResult<?> result) {
        return result.error().map(DataResult.Error::message).orElse("");
    }

    /** 先试 primary，不行再试 alternative，两个读出来的是同一种东西。 */
    static <T> Codec<T> withAlternative(Codec<T> primary, Codec<? extends T> alternative) {
        return withAlternative(primary, alternative, v -> v);
    }

    default Codec<A> withAlternative(Codec<? extends A> alternative) {
        return withAlternative(this, alternative);
    }

    static <T, U> Codec<T> withAlternative(Codec<T> primary, Codec<U> alternative, Function<U, T> converter) {
        return Codecs.of("AlternativeCodec[" + primary + ", " + alternative + "]", json -> {
            DataResult<T> a = primary.rmcDecode(json);
            if (a.isSuccess()) {
                return a;
            }
            DataResult<U> b = alternative.rmcDecode(json);
            if (b.isSuccess()) {
                return b.map(converter);
            }
            return DataResult.error(() -> "Failed to parse either. First: " + message(a) + "; Second: " + message(b));
        });
    }

    default <U> Codec<A> withAlternative(Codec<U> alternative, Function<U, A> converter) {
        return withAlternative(this, alternative, converter);
    }

    // ---- 列表、映射 ----

    static <E> Codec<List<E>> list(Codec<E> elementCodec) {
        return list(elementCodec, 0, Integer.MAX_VALUE);
    }

    static <E> Codec<List<E>> list(Codec<E> elementCodec, int minSize, int maxSize) {
        return Codecs.of("ListCodec[" + elementCodec + "]", json -> {
            if (!(json instanceof List<?> all)) {
                return DataResult.error(() -> "Not a list: " + Codecs.show(json));
            }
            List<E> out = new ArrayList<>(all.size());
            for (Object o : all) {
                DataResult<E> one = elementCodec.rmcDecode(o);
                if (one.isError()) {
                    return one.map(e -> List.of());
                }
                out.add(one.getOrThrow());
            }
            if (out.size() < minSize) {
                return DataResult.error(() -> "List is too short: " + out.size() + ", expected range [" + minSize + "-" + maxSize + "]");
            }
            if (out.size() > maxSize) {
                return DataResult.error(() -> "List is too long: " + out.size() + ", expected range [" + minSize + "-" + maxSize + "]");
            }
            return DataResult.success(Collections.unmodifiableList(out));
        });
    }

    default Codec<List<A>> listOf() {
        return list(this);
    }

    default Codec<List<A>> listOf(int minSize, int maxSize) {
        return list(this, minSize, maxSize);
    }

    default Codec<List<A>> sizeLimitedListOf(int maxSize) {
        return this.listOf(0, maxSize);
    }

    /** json 对象当映射读：键是字符串，交给 keyCodec 解。 */
    static <K, V> UnboundedMapCodec<K, V> unboundedMap(Codec<K> keyCodec, Codec<V> elementCodec) {
        return new UnboundedMapCodec<>(keyCodec, elementCodec);
    }

    // ---- 换一种类型 ----

    default <S> Codec<S> xmap(Function<? super A, ? extends S> to, Function<? super S, ? extends A> from) {
        return Codecs.of(this + "[xmapped]", json -> this.rmcDecode(json).map(to));
    }

    default <S> Codec<S> comapFlatMap(Function<? super A, ? extends DataResult<? extends S>> to, Function<? super S, ? extends A> from) {
        return Codecs.of(this + "[comapFlatMapped]", json -> this.rmcDecode(json).flatMap(a -> Codecs.up(to.apply(a))));
    }

    default <S> Codec<S> flatComapMap(Function<? super A, ? extends S> to, Function<? super S, ? extends DataResult<? extends A>> from) {
        return Codecs.of(this + "[flatComapMapped]", json -> this.rmcDecode(json).map(to));
    }

    default <S> Codec<S> flatXmap(
            Function<? super A, ? extends DataResult<? extends S>> to, Function<? super S, ? extends DataResult<? extends A>> from) {
        return Codecs.of(this + "[flatXmapped]", json -> this.rmcDecode(json).flatMap(a -> Codecs.up(to.apply(a))));
    }

    default Codec<A> validate(Function<A, DataResult<A>> checker) {
        return this.flatXmap(checker, checker);
    }

    /** 解不出来就用 value。 */
    default Codec<A> orElse(A value) {
        return this.orElseGet(() -> value);
    }

    default Codec<A> orElseGet(Supplier<? extends A> value) {
        return Codecs.of(this + "[orElse]", json -> {
            DataResult<A> result = this.rmcDecode(json);
            return result.isSuccess() ? result : DataResult.success(value.get());
        });
    }

    // ---- 对象里的一个字段 ----

    /** 对象里叫 name 的字段，没有（或是 null）算错，消息里带字段名。 */
    default MapCodec<A> fieldOf(String name) {
        return MapCodec.rmcOf("Field[" + name + ": " + this + "]", map -> {
            Object value = map.get(name);
            if (value == null) {
                return DataResult.error(() -> "No key " + name + " in " + Codecs.show(map));
            }
            return this.rmcDecode(value);
        });
    }

    /** 字段可以没有；有但解不出来算错。 */
    default MapCodec<Optional<A>> optionalFieldOf(String name) {
        return this.optional(name, false);
    }

    default MapCodec<A> optionalFieldOf(String name, A defaultValue) {
        return this.optionalFieldOf(name).xmap(o -> o.orElse(defaultValue), Optional::of);
    }

    /** 字段可以没有；有但解不出来也当没有。 */
    default MapCodec<Optional<A>> lenientOptionalFieldOf(String name) {
        return this.optional(name, true);
    }

    default MapCodec<A> lenientOptionalFieldOf(String name, A defaultValue) {
        return this.lenientOptionalFieldOf(name).xmap(o -> o.orElse(defaultValue), Optional::of);
    }

    private MapCodec<Optional<A>> optional(String name, boolean lenient) {
        return MapCodec.rmcOf("OptionalFieldCodec[" + name + ": " + this + "]", map -> {
            Object value = map.get(name);
            if (value == null) {
                return DataResult.success(Optional.empty());
            }
            DataResult<A> result = this.rmcDecode(value);
            if (result.isError() && lenient) {
                return DataResult.success(Optional.empty());
            }
            return result.map(Optional::of);
        });
    }

    // ---- 按 type 字段分派 ----

    default <E> Codec<E> dispatch(Function<? super E, ? extends A> type, Function<? super A, ? extends MapCodec<? extends E>> codec) {
        return this.dispatch("type", type, codec);
    }

    default <E> Codec<E> dispatch(
            String typeKey, Function<? super E, ? extends A> type, Function<? super A, ? extends MapCodec<? extends E>> codec) {
        return this.dispatchMap(typeKey, type, codec).codec();
    }

    default <E> Codec<E> dispatchStable(Function<? super E, ? extends A> type, Function<? super A, ? extends MapCodec<? extends E>> codec) {
        return this.dispatch(type, codec);
    }

    default <E> MapCodec<E> dispatchMap(Function<? super E, ? extends A> type, Function<? super A, ? extends MapCodec<? extends E>> codec) {
        return this.dispatchMap("type", type, codec);
    }

    /** 先用自己读 typeKey 字段得到种类，再用那个种类的 MapCodec 读同一个对象里别的字段。 */
    default <E> MapCodec<E> dispatchMap(
            String typeKey, Function<? super E, ? extends A> type, Function<? super A, ? extends MapCodec<? extends E>> codec) {
        return MapCodec.rmcOf("KeyDispatchCodec[" + typeKey + ": " + this + "]", map -> {
            Object name = map.get(typeKey);
            if (name == null) {
                return DataResult.error(() -> "Input does not contain a key [" + typeKey + "]: " + Codecs.show(map));
            }
            return this.rmcDecode(name).flatMap(kind -> Codecs.up(codec.apply(kind).rmcDecode(map)));
        });
    }

    // ---- 现成的几种 ----

    /** 名字和值互查；查不到算错。 */
    static <E> Codec<E> stringResolver(Function<E, String> toString, Function<String, E> fromString) {
        return STRING.flatXmap(
                name -> Optional.ofNullable(fromString.apply(name)).map(DataResult::success)
                        .orElseGet(() -> DataResult.error(() -> "Unknown element name:" + name)),
                e -> Optional.ofNullable(toString.apply(e)).map(DataResult::success)
                        .orElseGet(() -> DataResult.error(() -> "Element with unknown name: " + e)));
    }

    /** 用到时才造里面的 Codec（两个 Codec 互相引用时用）。 */
    static <A> Codec<A> lazyInitialized(Supplier<Codec<A>> delegate) {
        Supplier<Codec<A>> once = com.google.common.base.Suppliers.memoize(delegate::get);
        return Codecs.of("LazyInitialized", json -> once.get().rmcDecode(json));
    }

    /** 自己引用自己的 Codec。 */
    static <A> Codec<A> recursive(String name, Function<Codec<A>, Codec<A>> wrapped) {
        return new Codec<>() {
            private final Supplier<Codec<A>> inner = com.google.common.base.Suppliers.memoize(() -> wrapped.apply(this));

            @Override
            public DataResult<A> rmcDecode(Object json) {
                return this.inner.get().rmcDecode(json);
            }

            @Override
            public String toString() {
                return "RecursiveCodec[" + name + "]";
            }
        };
    }

    static <N extends Number & Comparable<N>> Function<N, DataResult<N>> checkRange(N minInclusive, N maxInclusive) {
        return value -> {
            if (value.compareTo(minInclusive) >= 0 && value.compareTo(maxInclusive) <= 0) {
                return DataResult.success(value);
            }
            return DataResult.error(() -> "Value " + value + " outside of range [" + minInclusive + ":" + maxInclusive + "]");
        };
    }

    static Codec<Integer> intRange(int minInclusive, int maxInclusive) {
        return INT.validate(checkRange(minInclusive, maxInclusive));
    }

    static Codec<Float> floatRange(float minInclusive, float maxInclusive) {
        return FLOAT.validate(checkRange(minInclusive, maxInclusive));
    }

    static Codec<Double> doubleRange(double minInclusive, double maxInclusive) {
        return DOUBLE.validate(checkRange(minInclusive, maxInclusive));
    }

    static Codec<String> string(int minSize, int maxSize) {
        return STRING.validate(value -> {
            int length = value.length();
            if (length < minSize) {
                return DataResult.error(() -> "String \"" + value + "\" is too short: " + length + ", expected range [" + minSize + "-" + maxSize + "]");
            }
            if (length > maxSize) {
                return DataResult.error(() -> "String \"" + value + "\" is too long: " + length + ", expected range [" + minSize + "-" + maxSize + "]");
            }
            return DataResult.success(value);
        });
    }

    static Codec<String> sizeLimitedString(int maxSize) {
        return string(0, maxSize);
    }

    /** 桥自己的：json 对象当 Map 读出来，给 MapCodec.codec() 用。 */
    @SuppressWarnings("unchecked")
    static DataResult<Map<String, Object>> rmcObject(Object json) {
        return json instanceof Map<?, ?> m ? DataResult.success((Map<String, Object>) m) : DataResult.error(() -> "Not a map: " + Codecs.show(json));
    }
}
