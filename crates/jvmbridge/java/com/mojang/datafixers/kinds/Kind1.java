package com.mojang.datafixers.kinds;

import com.mojang.datafixers.Products;
import net.rmc.Extra;

/** DFU 的同名接口：模组写 {@code instance.group(a, b, c)} 调的就是这里的方法。只做到 6 个一组（DFU 到 16）。 */
@Extra
public interface Kind1<F extends K1, Mu extends Kind1.Mu> extends App<Mu, F> {
    @Extra
    interface Mu extends K1 {
    }

    default <T1> Products.P1<F, T1> group(App<F, T1> t1) {
        return new Products.P1<>(t1);
    }

    default <T1, T2> Products.P2<F, T1, T2> group(App<F, T1> t1, App<F, T2> t2) {
        return new Products.P2<>(t1, t2);
    }

    default <T1, T2, T3> Products.P3<F, T1, T2, T3> group(App<F, T1> t1, App<F, T2> t2, App<F, T3> t3) {
        return new Products.P3<>(t1, t2, t3);
    }

    default <T1, T2, T3, T4> Products.P4<F, T1, T2, T3, T4> group(App<F, T1> t1, App<F, T2> t2, App<F, T3> t3, App<F, T4> t4) {
        return new Products.P4<>(t1, t2, t3, t4);
    }

    default <T1, T2, T3, T4, T5> Products.P5<F, T1, T2, T3, T4, T5> group(
            App<F, T1> t1, App<F, T2> t2, App<F, T3> t3, App<F, T4> t4, App<F, T5> t5) {
        return new Products.P5<>(t1, t2, t3, t4, t5);
    }

    default <T1, T2, T3, T4, T5, T6> Products.P6<F, T1, T2, T3, T4, T5, T6> group(
            App<F, T1> t1, App<F, T2> t2, App<F, T3> t3, App<F, T4> t4, App<F, T5> t5, App<F, T6> t6) {
        return new Products.P6<>(t1, t2, t3, t4, t5, t6);
    }
}
