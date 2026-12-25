package net.minecraft.core;

import java.util.Optional;
import net.minecraft.tags.TagKey;

/**
 * 原版的同名接口：一组注册表里的东西（一个标签，或者列出来的几个）。
 * 只有模组用到的 contains 和 unwrapKey；原版的 stream、size、get、unwrap、getRandomElement 没做。
 * 桥里的实现是 net.rmc.BiomeNames（群系）。
 */
public interface HolderSet<T> extends Iterable<Holder<T>> {
    boolean contains(Holder<T> value);

    /** 是一个标签时给出它。 */
    Optional<TagKey<T>> unwrapKey();
}
