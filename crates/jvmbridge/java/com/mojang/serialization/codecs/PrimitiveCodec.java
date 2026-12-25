package com.mojang.serialization.codecs;

import com.mojang.serialization.Codec;
import net.rmc.Extra;

/** DFU 的同名接口：Codec.INT、Codec.STRING 这些常量的类型（模组的类文件里按这个类型取字段）。read、write 没做。 */
@Extra
public interface PrimitiveCodec<A> extends Codec<A> {
}
