package net.minecraft.util.valueproviders;

import com.mojang.serialization.MapCodec;
import net.minecraft.util.RandomSource;

/** 原版 26.3 的同名接口：给出一个整数的办法（固定值、范围里随机）。26.3 里取上下限的方法叫 minInclusive、maxInclusive。 */
public interface IntProvider {
    int sample(RandomSource random);

    int minInclusive();

    int maxInclusive();

    MapCodec<? extends IntProvider> codec();
}
