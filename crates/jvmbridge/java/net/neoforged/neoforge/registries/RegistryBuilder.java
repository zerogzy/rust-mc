package net.neoforged.neoforge.registries;

import net.minecraft.core.Registry;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;

/**
 * NeoForge 的同名类：模组自己建一个注册表。桥还不支持模组自建注册表：设置项只是记下来，create() 抛 UnsupportedOperationException。
 * withIntrusiveHolders、callback、onAdd、onBake、onClear、maxId、disableRegistrationCheck 没做。
 */
public class RegistryBuilder<T> {
    private final ResourceKey<? extends Registry<T>> registryKey;
    private Identifier defaultKey;
    private boolean sync;

    public RegistryBuilder(ResourceKey<? extends Registry<T>> registryKey) {
        this.registryKey = registryKey;
    }

    public RegistryBuilder<T> defaultKey(Identifier key) {
        this.defaultKey = key;
        return this;
    }

    public RegistryBuilder<T> defaultKey(ResourceKey<T> key) {
        this.defaultKey = key.identifier();
        return this;
    }

    public RegistryBuilder<T> sync(boolean sync) {
        this.sync = sync;
        return this;
    }

    public Registry<T> create() {
        throw new UnsupportedOperationException("兼容桥还不支持模组自建注册表：" + this.registryKey.identifier());
    }
}
