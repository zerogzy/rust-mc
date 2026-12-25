package com.mojang.serialization;

import com.mojang.serialization.codecs.RecordCodecBuilder;
import java.util.Map;
import java.util.function.Function;
import java.util.function.Supplier;
import net.rmc.Extra;

/**
 * DFU 的同名类：从一个 json 对象的若干字段读出一个值（不独占整个对象，几个 MapCodec 可以读同一个对象）。
 * 和 Codec 一样只管读，方法名和签名照 DFU 10.0.21。
 *
 * <p>桥解码走 rmcDecode；模组自己继承 MapCodec（重写 decode、encode、keys）的，桥解不了，rmcDecode 返回错误。
 * DFU 有、这里没有的：of、recursive、dependent、dispatch 系列、mapResult、setPartial、deprecated、
 * 收 Consumer、UnaryOperator 的 orElse。
 */
@Extra
public abstract class MapCodec<A> {
    public MapCodec() {}

    /** 桥自己的：从 json 对象（net.rmc.Json 的 Map）解码。DFU 没有这个方法。 */
    public DataResult<A> rmcDecode(Map<String, Object> map) {
        return DataResult.error(() -> "这个 MapCodec 不是兼容桥造的（模组自己继承了 MapCodec），桥解不了：" + this);
    }

    /** 桥自己的：用一个函数造 MapCodec。 */
    public static <A> MapCodec<A> rmcOf(String name, Function<Map<String, Object>, DataResult<A>> decode) {
        return new MapCodec<>() {
            @Override
            public DataResult<A> rmcDecode(Map<String, Object> map) {
                return decode.apply(map);
            }

            @Override
            public String toString() {
                return name;
            }
        };
    }

    /** 记录的一个字段：getter 只在编码时用，桥不编码，不会调它。 */
    public final <O> RecordCodecBuilder<O, A> forGetter(Function<O, A> getter) {
        return RecordCodecBuilder.of(getter, this);
    }

    /** 把读到的对象整个放在外层对象的 name 字段里。 */
    public MapCodec<A> fieldOf(String name) {
        return this.codec().fieldOf(name);
    }

    /** 独占一个 json 对象的 Codec。 */
    public Codec<A> codec() {
        return Codecs.of(this.toString(), json -> Codec.rmcObject(json).flatMap(this::rmcDecode));
    }

    public MapCodec<A> stable() {
        return this;
    }

    public <S> MapCodec<S> xmap(Function<? super A, ? extends S> to, Function<? super S, ? extends A> from) {
        return rmcOf(this + "[xmapped]", map -> this.rmcDecode(map).map(to));
    }

    public <S> MapCodec<S> flatXmap(
            Function<? super A, ? extends DataResult<? extends S>> to, Function<? super S, ? extends DataResult<? extends A>> from) {
        return rmcOf(this + "[flatXmapped]", map -> this.rmcDecode(map).flatMap(a -> Codecs.up(to.apply(a))));
    }

    public MapCodec<A> validate(Function<A, DataResult<A>> checker) {
        return this.flatXmap(checker, checker);
    }

    /** 解不出来就用 value。 */
    public MapCodec<A> orElse(A value) {
        return this.orElseGet(() -> value);
    }

    public MapCodec<A> orElseGet(Supplier<? extends A> value) {
        return rmcOf(this + "[orElse]", map -> {
            DataResult<A> result = this.rmcDecode(map);
            return result.isSuccess() ? result : DataResult.success(value.get());
        });
    }

    /** 把只认 json 对象的 Codec 当 MapCodec 用。 */
    public static <A> MapCodec<A> assumeMapUnsafe(Codec<A> codec) {
        return rmcOf(codec.toString(), codec::rmcDecode);
    }

    /** 什么字段也不读，总是这个值。 */
    public static <A> MapCodec<A> unit(A defaultValue) {
        return unit(() -> defaultValue);
    }

    public static <A> MapCodec<A> unit(Supplier<A> defaultValue) {
        return rmcOf("UnitCodec", map -> DataResult.success(defaultValue.get()));
    }

    public static <A> Codec<A> unitCodec(A defaultValue) {
        return unitCodec(() -> defaultValue);
    }

    public static <A> Codec<A> unitCodec(Supplier<A> defaultValue) {
        return unit(defaultValue).codec();
    }
}
