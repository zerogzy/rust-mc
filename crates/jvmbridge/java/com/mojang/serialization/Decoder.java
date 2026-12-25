package com.mojang.serialization;

import net.rmc.Extra;

/**
 * DFU 的同名接口。桥的解码不经过 DynamicOps（见 Codec.rmcDecode），所以 parse 抛 UnsupportedOperationException；
 * DFU 的 decode（返回 Pair）、map、flatMap 这些没做。
 */
@Extra
public interface Decoder<A> {
    default <T> DataResult<A> parse(DynamicOps<T> ops, T input) {
        throw new UnsupportedOperationException("兼容桥的 Codec 不经过 DynamicOps 解码，用 rmcDecode（net.rmc.Json 的树）");
    }
}
