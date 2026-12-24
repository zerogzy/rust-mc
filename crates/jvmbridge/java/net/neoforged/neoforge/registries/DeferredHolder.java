package net.neoforged.neoforge.registries;

import java.util.Optional;
import java.util.function.Supplier;
import net.minecraft.core.Holder;
import net.minecraft.core.Registry;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.core.registries.Registries;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import net.rmc.Extra;
import rmc.bridge.Ids;
import rmc.bridge.Native;

/** 先占好名字，对象由 DeferredRegister.collect 建好之后填进来。 */
public class DeferredHolder<R, T extends R> extends Holder.Reference<R> implements Supplier<T> {
    private T bound;

    protected DeferredHolder(ResourceKey<R> key) {
        super(key, null);
    }

    public static <R, T extends R> DeferredHolder<R, T> create(ResourceKey<? extends Registry<R>> registryKey, Identifier valueName) {
        return create(ResourceKey.create(registryKey, valueName));
    }

    public static <R, T extends R> DeferredHolder<R, T> create(Identifier registryName, Identifier valueName) {
        return create(ResourceKey.createRegistryKey(registryName), valueName);
    }

    public static <R, T extends R> DeferredHolder<R, T> create(ResourceKey<R> key) {
        return new DeferredHolder<>(key);
    }

    @Extra
    public final void rmcBind(T value) {
        this.bound = value;
    }

    /** 不经过 DeferredRegister 直接按名字建的，指的是已经有的东西。 */
    @SuppressWarnings("unchecked")
    private T find() {
        if (this.bound == null) {
            String name = this.getId().toString();
            Object found = null;
            if (this.key().isFor(Registries.BLOCK)) {
                found = Native.blockByName(name) < 0 ? null : Ids.block(name);
            } else if (this.key().isFor(Registries.ITEM)) {
                found = Native.itemByName(name) < 0 ? null : Ids.item(name);
            } else if (this.key().isFor(Registries.SOUND_EVENT)) {
                found = BuiltInRegistries.SOUND_EVENT.getValue(this.getId());
            }
            this.bound = (T) found;
        }
        return this.bound;
    }

    @Override
    public T value() {
        T value = this.find();
        if (value == null) {
            throw new NullPointerException("Trying to access unbound value: " + this.key());
        }
        return value;
    }

    @Override
    public T get() {
        return this.value();
    }

    public Optional<T> asOptional() {
        return Optional.ofNullable(this.find());
    }

    public Identifier getId() {
        return this.key().identifier();
    }

    @Override
    public boolean isBound() {
        return this.find() != null;
    }

    @Override
    public String toString() {
        return "DeferredHolder{" + this.key() + "}";
    }
}
