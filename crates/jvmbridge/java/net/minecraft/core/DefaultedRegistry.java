package net.minecraft.core;

import net.minecraft.resources.Identifier;

/** 原版的同名接口：查不到时给默认值的注册表（方块是空气）。byId 没做（桥里没有数字编号这一层）。 */
public interface DefaultedRegistry<T> extends Registry<T> {
    @Override
    Identifier getKey(T thing);

    @Override
    T getValue(Identifier key);

    Identifier getDefaultKey();
}
