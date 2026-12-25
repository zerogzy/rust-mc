package com.mojang.datafixers.util;

import net.rmc.Extra;

/** DFU 的同名接口：4 个参数的函数。curry 没做。 */
@Extra
@FunctionalInterface
public interface Function4<T1, T2, T3, T4, R> {
    R apply(T1 t1, T2 t2, T3 t3, T4 t4);
}
