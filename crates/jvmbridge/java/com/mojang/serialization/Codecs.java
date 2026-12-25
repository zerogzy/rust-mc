package com.mojang.serialization;

import com.mojang.serialization.codecs.PrimitiveCodec;
import java.util.function.Function;
import net.rmc.Json;

/** Codec、MapCodec 共用的小工具。不公开：DFU 里没有这个类。 */
final class Codecs {
    private Codecs() {}

    /** 写进错误消息里的那段 json。 */
    static String show(Object json) {
        if (json == null) {
            return "null";
        }
        try {
            return Json.write(json);
        } catch (RuntimeException e) {
            return String.valueOf(json);
        }
    }

    static <A> Codec<A> of(String name, Function<Object, DataResult<A>> decode) {
        return new Codec<>() {
            @Override
            public DataResult<A> rmcDecode(Object json) {
                return decode.apply(json);
            }

            @Override
            public String toString() {
                return name;
            }
        };
    }

    static <A> PrimitiveCodec<A> primitive(String name, Function<Object, DataResult<A>> decode) {
        return new PrimitiveCodec<>() {
            @Override
            public DataResult<A> rmcDecode(Object json) {
                return decode.apply(json);
            }

            @Override
            public String toString() {
                return name;
            }
        };
    }

    /** 照 JsonOps.getNumberValue：数是数，布尔当 1 和 0。 */
    static DataResult<Number> number(Object json) {
        if (json instanceof Number n) {
            return DataResult.success(n);
        }
        if (json instanceof Boolean b) {
            return DataResult.success(b ? 1 : 0);
        }
        return DataResult.error(() -> "Not a number: " + show(json));
    }

    static <A> PrimitiveCodec<A> numeric(String name, Function<Number, A> pick) {
        return primitive(name, json -> number(json).map(pick));
    }

    /** DataResult<? extends S> 当 DataResult<S> 用。 */
    static <S> DataResult<S> up(DataResult<? extends S> result) {
        return result.map(s -> s);
    }
}
