package net.minecraft.core;

import java.util.Optional;
import net.minecraft.resources.ResourceKey;

/**
 * 原版的同名接口：按注册表的名字找注册表。registries、freeze、EMPTY 没做。
 * 桥里能找到的只有 BuiltInRegistries.REGISTRY 认得的那几个（方块、物品、实体类型、声音），没有数据包注册表（群系等）。
 */
public interface RegistryAccess extends HolderLookup.Provider {
    @Override
    <E> Optional<Registry<E>> lookup(ResourceKey<? extends Registry<? extends E>> registryKey);

    default <E> Registry<E> lookupOrThrow(ResourceKey<? extends Registry<? extends E>> name) {
        return this.<E>lookup(name).orElseThrow(() -> new IllegalStateException("Missing registry: " + name));
    }

    @SuppressWarnings("unchecked")
    static RegistryAccess.Frozen fromRegistryOfRegistries(Registry<? extends Registry<?>> registries) {
        return new RegistryAccess.Frozen() {
            @Override
            public <E> Optional<Registry<E>> lookup(ResourceKey<? extends Registry<? extends E>> registryKey) {
                return Optional.ofNullable((Registry<E>) registries.getValue(registryKey.identifier()));
            }
        };
    }

    interface Frozen extends RegistryAccess {
    }
}
