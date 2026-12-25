package com.mojang.datafixers.kinds;

import net.rmc.Extra;

/** DFU 的同名接口：只是个标记，RecordCodecBuilder、Either、DataResult 都实现它。 */
@Extra
public interface App<F extends K1, A> {
}
