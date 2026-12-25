package net.minecraft.core;

import java.util.Optional;
import java.util.stream.Stream;
import net.minecraft.resources.ResourceKey;

/**
 * 原版的同名接口，只有模组的数据生成代码（游戏里不跑）用到的几个方法。
 * 原版还继承 HolderGetter，有 listTags、filterFeatures 等，桥里没有。
 */
public interface HolderLookup<T> {
    Stream<Holder.Reference<T>> listElements();

    interface Provider {
        <T> Optional<? extends HolderLookup.RegistryLookup<T>> lookup(ResourceKey<? extends Registry<? extends T>> key);
    }

    interface RegistryLookup<T> extends HolderLookup<T> {
        ResourceKey<? extends Registry<? extends T>> key();
    }
}
