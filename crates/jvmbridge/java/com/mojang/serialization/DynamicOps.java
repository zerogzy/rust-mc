package com.mojang.serialization;

import net.rmc.Extra;

/**
 * DFU 的同名接口，只当类型用：桥的 Codec 只管从 net.rmc.Json 的树解码，不经过 DynamicOps，
 * 所以这里一个方法也没有（DFU 里是 createString、getMap 那一大套）。
 */
@Extra
public interface DynamicOps<T> {
}
