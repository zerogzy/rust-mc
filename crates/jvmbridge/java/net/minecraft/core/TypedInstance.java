package net.minecraft.core;

import net.minecraft.resources.ResourceKey;
import net.minecraft.tags.TagKey;

public interface TypedInstance<T> {
    Holder<T> typeHolder();

    default boolean is(TagKey<T> tag) {
        return this.typeHolder().is(tag);
    }

    default boolean is(T rawType) {
        return this.typeHolder().value() == rawType;
    }

    default boolean is(Holder<T> type) {
        return this.typeHolder().is(type);
    }

    default boolean is(ResourceKey<T> type) {
        return this.typeHolder().is(type);
    }
}
