package com.mojang.datafixers.kinds;

import net.rmc.Extra;

/** DFU 的同名接口：只为了继承关系和 DFU 一样，map 没做。 */
@Extra
public interface Functor<F extends K1, Mu extends Functor.Mu> extends Kind1<F, Mu> {
    @Extra
    interface Mu extends Kind1.Mu {
    }
}
