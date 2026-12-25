package net.minecraft.data.worldgen;

import net.minecraft.core.Holder;
import net.minecraft.resources.ResourceKey;

/** 原版的同名接口：数据生成时往数据包注册表里登记东西，游戏里不跑，桥里没有实现它的类。lookup 没做。 */
public interface BootstrapContext<T> {
    Holder.Reference<T> register(ResourceKey<T> key, T value);
}
