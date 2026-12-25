package com.mojang.datafixers.kinds;

import java.util.List;
import java.util.function.Function;
import net.rmc.Extra;

/**
 * DFU 的同名接口。DFU 里是一整套 lift、ap；桥里只有 RecordCodecBuilder.Instance 一个实现，
 * Products 的 apply 统一走 rmcApply。
 */
@Extra
public interface Applicative<F extends K1, Mu extends Applicative.Mu> extends Functor<F, Mu> {
    @Extra
    interface Mu extends Functor.Mu {
    }

    <A> App<F, A> point(A a);

    /** 桥自己的：把几个部分各自的结果按顺序收成数组，交给 combine 合成一个。DFU 没有这个方法。 */
    <R> App<F, R> rmcApply(List<App<F, ?>> parts, Function<Object[], R> combine);
}
