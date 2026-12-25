package net.minecraft.util.random;

import com.mojang.serialization.Codec;
import com.mojang.serialization.DataResult;
import com.mojang.serialization.MapCodec;
import com.mojang.serialization.codecs.RecordCodecBuilder;
import java.util.function.Function;

/** 原版的同名记录：一个值带一个权重。streamCodec 没做。 */
public record Weighted<T>(T value, int weight) {
    public Weighted {
        if (weight < 0) {
            throw new IllegalArgumentException("Weight should be >= 0");
        }
    }

    /** 值放在 "data" 字段里，旁边是 "weight"。 */
    public static <E> Codec<Weighted<E>> codec(Codec<E> elementCodec) {
        return codec(elementCodec.fieldOf("data"));
    }

    /** 值的字段和 "weight" 平铺在同一个对象里。weight 照原版的 ExtraCodecs.NON_NEGATIVE_INT：不许是负数。 */
    public static <E> Codec<Weighted<E>> codec(MapCodec<E> elementCodec) {
        Codec<Integer> nonNegative = Codec.INT.validate(
                n -> n >= 0 ? DataResult.success(n) : DataResult.error(() -> "Value must be non-negative: " + n));
        return RecordCodecBuilder.create(
                i -> i.group(elementCodec.forGetter(Weighted::value), nonNegative.fieldOf("weight").forGetter(Weighted::weight))
                        .apply(i, Weighted::new));
    }

    public <U> Weighted<U> map(Function<T, U> function) {
        return new Weighted<>(function.apply(this.value()), this.weight);
    }
}
