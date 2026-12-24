package net.rmc;

import java.util.function.Function;
import net.minecraft.core.Registry;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;

/** 值就是一个名字的注册表：按名字现做，不列举。 */
public final class NamedRegistry<T> implements Registry<T> {
    private final ResourceKey<Registry<T>> key;
    private final Function<Identifier, T> make;
    private final Function<T, Identifier> name;

    public NamedRegistry(ResourceKey<Registry<T>> key, Function<Identifier, T> make, Function<T, Identifier> name) {
        this.key = key;
        this.make = make;
        this.name = name;
    }

    @Override
    public ResourceKey<? extends Registry<T>> key() {
        return this.key;
    }

    @Override
    public Identifier getKey(T thing) {
        return this.name.apply(thing);
    }

    @Override
    public T getValue(Identifier key) {
        return key == null ? null : this.make.apply(key);
    }

    @Override
    public T getValue(ResourceKey<T> key) {
        return key == null ? null : this.getValue(key.identifier());
    }

    @Override
    public boolean containsKey(Identifier key) {
        return this.getValue(key) != null;
    }

    @Override
    public boolean containsKey(ResourceKey<T> key) {
        return this.getValue(key) != null;
    }
}
