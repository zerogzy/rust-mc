package com.mojang.serialization.codecs;

import com.mojang.datafixers.kinds.App;
import com.mojang.datafixers.kinds.Applicative;
import com.mojang.datafixers.kinds.K1;
import com.mojang.serialization.Codec;
import com.mojang.serialization.DataResult;
import com.mojang.serialization.MapCodec;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.function.Function;
import net.rmc.Extra;

/**
 * DFU 的同名类：模组照
 * {@code RecordCodecBuilder.mapCodec(i -> i.group(A.fieldOf("a").forGetter(...), ...).apply(i, 构造函数))} 的写法拼出一个记录的 Codec。
 *
 * <p>桥里一个 RecordCodecBuilder 就是"从 json 对象读出一个 F"的函数；group 再 apply 就是把几个依次读出来、交给构造函数。
 * 读的时候每个字段都试一遍，错误全部列出来（用 "; " 连着）。getter 只在编码时用，桥不编码，不留。
 * DFU 有、这里没有的：dependent。
 */
@Extra
public final class RecordCodecBuilder<O, F> implements App<RecordCodecBuilder.Mu<O>, F> {
    @Extra
    public static final class Mu<O> implements K1 {
        private Mu() {}
    }

    private final Function<Map<String, Object>, DataResult<F>> decoder;

    private RecordCodecBuilder(Function<Map<String, Object>, DataResult<F>> decoder) {
        this.decoder = decoder;
    }

    public static <O, F> RecordCodecBuilder<O, F> unbox(App<Mu<O>, F> box) {
        return (RecordCodecBuilder<O, F>) box;
    }

    public static <O> Instance<O> instance() {
        return new Instance<>();
    }

    public static <O, F> RecordCodecBuilder<O, F> of(Function<O, F> getter, String name, Codec<F> fieldCodec) {
        return of(getter, fieldCodec.fieldOf(name));
    }

    public static <O, F> RecordCodecBuilder<O, F> of(Function<O, F> getter, MapCodec<F> codec) {
        return new RecordCodecBuilder<>(codec::rmcDecode);
    }

    /** 不读任何字段，总是这个值。 */
    public static <O, F> RecordCodecBuilder<O, F> point(F instance) {
        return new RecordCodecBuilder<>(map -> DataResult.success(instance));
    }

    public static <O, F> RecordCodecBuilder<O, F> stable(F instance) {
        return point(instance);
    }

    public static <O> Codec<O> create(Function<Instance<O>, ? extends App<Mu<O>, O>> builder) {
        return build(builder.apply(instance())).codec();
    }

    public static <O> MapCodec<O> mapCodec(Function<Instance<O>, ? extends App<Mu<O>, O>> builder) {
        return build(builder.apply(instance()));
    }

    public static <O> MapCodec<O> build(App<Mu<O>, O> builderBox) {
        RecordCodecBuilder<O, O> builder = unbox(builderBox);
        return MapCodec.rmcOf("RecordCodec", builder.decoder);
    }

    @Extra
    public static final class Instance<O> implements Applicative<RecordCodecBuilder.Mu<O>, Instance.Mu<O>> {
        @Extra
        public static final class Mu<O> implements Applicative.Mu {
            private Mu() {}
        }

        public Instance() {}

        public <A> App<RecordCodecBuilder.Mu<O>, A> stable(A a) {
            return RecordCodecBuilder.point(a);
        }

        @Override
        public <A> App<RecordCodecBuilder.Mu<O>, A> point(A a) {
            return RecordCodecBuilder.point(a);
        }

        @Override
        public <R> App<RecordCodecBuilder.Mu<O>, R> rmcApply(List<App<RecordCodecBuilder.Mu<O>, ?>> parts, Function<Object[], R> combine) {
            List<RecordCodecBuilder<O, ?>> fields = new ArrayList<>(parts.size());
            for (App<RecordCodecBuilder.Mu<O>, ?> part : parts) {
                fields.add((RecordCodecBuilder<O, ?>) part);
            }
            return new RecordCodecBuilder<>(map -> {
                Object[] values = new Object[fields.size()];
                List<String> errors = new ArrayList<>();
                for (int i = 0; i < values.length; i++) {
                    DataResult<?> one = fields.get(i).decoder.apply(map);
                    if (one.isSuccess()) {
                        values[i] = one.getOrThrow();
                    } else {
                        errors.add(one.error().orElseThrow().message());
                    }
                }
                if (!errors.isEmpty()) {
                    return DataResult.error(() -> String.join("; ", errors));
                }
                return DataResult.success(combine.apply(values));
            });
        }
    }
}
