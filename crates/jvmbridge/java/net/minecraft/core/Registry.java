package net.minecraft.core;

import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;

public interface Registry<T> {
    ResourceKey<? extends Registry<T>> key();

    /** 没有登记过的返回 null。 */
    Identifier getKey(T thing);

    T getValue(Identifier key);

    T getValue(ResourceKey<T> key);

    boolean containsKey(Identifier key);

    boolean containsKey(ResourceKey<T> key);
}
