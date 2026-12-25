package com.mojang.serialization;

import net.rmc.Extra;

/** DFU 的同名接口。桥的 Codec 不做编码：两个方法都抛 UnsupportedOperationException（只有数据生成会调，游戏里不跑）。 */
@Extra
public interface Encoder<A> {
    default <T> DataResult<T> encode(A input, DynamicOps<T> ops, T prefix) {
        throw new UnsupportedOperationException("兼容桥的 Codec 只管解码，不能编码");
    }

    default <T> DataResult<T> encodeStart(DynamicOps<T> ops, A input) {
        throw new UnsupportedOperationException("兼容桥的 Codec 只管解码，不能编码");
    }
}
