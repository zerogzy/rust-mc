package net.rmc;

import java.util.function.Function;
import net.minecraft.core.DefaultedRegistry;
import net.minecraft.core.Registry;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;

/**
 * 按名字现查的注册表（方块、物品、实体类型、注册表的注册表）：内容在引擎那边，这里不存、不列举。
 * 有默认名字的照原版的 DefaultedRegistry：查不到给默认的那个。
 */
public final class LookupRegistry<T> implements DefaultedRegistry<T> {
    private final ResourceKey<? extends Registry<T>> key;
    /** 按名字找，没有是 null。 */
    private final Function<Identifier, T> find;
    private final Function<T, Identifier> name;
    /** 没有默认值的注册表是 null。 */
    private final Identifier defaultKey;

    public LookupRegistry(ResourceKey<? extends Registry<T>> key, Function<Identifier, T> find, Function<T, Identifier> name, Identifier defaultKey) {
        this.key = key;
        this.find = find;
        this.name = name;
        this.defaultKey = defaultKey;
    }

    @Override
    public ResourceKey<? extends Registry<T>> key() {
        return this.key;
    }

    @Override
    public Identifier getKey(T thing) {
        Identifier id = thing == null ? null : this.name.apply(thing);
        return id != null ? id : this.defaultKey;
    }

    @Override
    public T getValue(Identifier key) {
        T value = key == null ? null : this.find.apply(key);
        return value != null || this.defaultKey == null ? value : this.find.apply(this.defaultKey);
    }

    @Override
    public T getValue(ResourceKey<T> key) {
        return this.getValue(key == null ? null : key.identifier());
    }

    @Override
    public Identifier getDefaultKey() {
        return this.defaultKey;
    }

    @Override
    public boolean containsKey(Identifier key) {
        return key != null && this.find.apply(key) != null;
    }

    @Override
    public boolean containsKey(ResourceKey<T> key) {
        return key != null && this.containsKey(key.identifier());
    }

    @Override
    public String toString() {
        return "Registry[" + this.key + "]";
    }
}
