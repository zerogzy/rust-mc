package com.mojang.datafixers;

import com.mojang.datafixers.kinds.App;
import com.mojang.datafixers.kinds.Applicative;
import com.mojang.datafixers.kinds.K1;
import com.mojang.datafixers.util.Function3;
import com.mojang.datafixers.util.Function4;
import com.mojang.datafixers.util.Function5;
import com.mojang.datafixers.util.Function6;
import java.util.List;
import java.util.function.BiFunction;
import java.util.function.Function;
import net.rmc.Extra;

/**
 * DFU 的同名接口：{@code instance.group(...)} 的结果，再 {@code .apply(instance, 构造函数)} 合成一个。
 * 只做到 P6（DFU 到 P16）；and(...)、收 App 包着的函数的那个 apply 没做。
 */
@Extra
public interface Products {
    @Extra
    record P1<F extends K1, T1>(App<F, T1> t1) {
        @SuppressWarnings("unchecked")
        public <R> App<F, R> apply(Applicative<F, ?> instance, Function<T1, R> function) {
            return instance.rmcApply(List.of(this.t1), v -> function.apply((T1) v[0]));
        }
    }

    @Extra
    record P2<F extends K1, T1, T2>(App<F, T1> t1, App<F, T2> t2) {
        @SuppressWarnings("unchecked")
        public <R> App<F, R> apply(Applicative<F, ?> instance, BiFunction<T1, T2, R> function) {
            return instance.rmcApply(List.of(this.t1, this.t2), v -> function.apply((T1) v[0], (T2) v[1]));
        }
    }

    @Extra
    record P3<F extends K1, T1, T2, T3>(App<F, T1> t1, App<F, T2> t2, App<F, T3> t3) {
        @SuppressWarnings("unchecked")
        public <R> App<F, R> apply(Applicative<F, ?> instance, Function3<T1, T2, T3, R> function) {
            return instance.rmcApply(List.of(this.t1, this.t2, this.t3), v -> function.apply((T1) v[0], (T2) v[1], (T3) v[2]));
        }
    }

    @Extra
    record P4<F extends K1, T1, T2, T3, T4>(App<F, T1> t1, App<F, T2> t2, App<F, T3> t3, App<F, T4> t4) {
        @SuppressWarnings("unchecked")
        public <R> App<F, R> apply(Applicative<F, ?> instance, Function4<T1, T2, T3, T4, R> function) {
            return instance.rmcApply(List.of(this.t1, this.t2, this.t3, this.t4),
                    v -> function.apply((T1) v[0], (T2) v[1], (T3) v[2], (T4) v[3]));
        }
    }

    @Extra
    record P5<F extends K1, T1, T2, T3, T4, T5>(App<F, T1> t1, App<F, T2> t2, App<F, T3> t3, App<F, T4> t4, App<F, T5> t5) {
        @SuppressWarnings("unchecked")
        public <R> App<F, R> apply(Applicative<F, ?> instance, Function5<T1, T2, T3, T4, T5, R> function) {
            return instance.rmcApply(List.of(this.t1, this.t2, this.t3, this.t4, this.t5),
                    v -> function.apply((T1) v[0], (T2) v[1], (T3) v[2], (T4) v[3], (T5) v[4]));
        }
    }

    @Extra
    record P6<F extends K1, T1, T2, T3, T4, T5, T6>(
            App<F, T1> t1, App<F, T2> t2, App<F, T3> t3, App<F, T4> t4, App<F, T5> t5, App<F, T6> t6) {
        @SuppressWarnings("unchecked")
        public <R> App<F, R> apply(Applicative<F, ?> instance, Function6<T1, T2, T3, T4, T5, T6, R> function) {
            return instance.rmcApply(List.of(this.t1, this.t2, this.t3, this.t4, this.t5, this.t6),
                    v -> function.apply((T1) v[0], (T2) v[1], (T3) v[2], (T4) v[3], (T5) v[4], (T6) v[5]));
        }
    }
}
