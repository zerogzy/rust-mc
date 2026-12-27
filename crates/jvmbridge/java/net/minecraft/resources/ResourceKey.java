package net.minecraft.resources;

import io.netty.buffer.ByteBuf;
import java.util.concurrent.ConcurrentHashMap;
import net.minecraft.core.Registry;
import net.minecraft.core.registries.Registries;
import net.minecraft.network.codec.StreamCodec;

/** 同一个注册表、同一个名字总是同一个对象，可以用 == 比。 */
public class ResourceKey<T> {
    private record Pair(Identifier registry, Identifier identifier) {}

    private static final ConcurrentHashMap<Pair, ResourceKey<?>> ALL = new ConcurrentHashMap<>();

    private final Identifier registryName;
    private final Identifier identifier;

    private ResourceKey(Identifier registryName, Identifier identifier) {
        this.registryName = registryName;
        this.identifier = identifier;
    }

    @SuppressWarnings("unchecked")
    private static <T> ResourceKey<T> create(Identifier registryName, Identifier identifier) {
        return (ResourceKey<T>) ALL.computeIfAbsent(
                new Pair(registryName, identifier), pair -> new ResourceKey<>(pair.registry, pair.identifier));
    }

    public static <T> StreamCodec<ByteBuf, ResourceKey<T>> streamCodec(ResourceKey<? extends Registry<T>> registryName) {
        return Identifier.STREAM_CODEC.map(name -> create(registryName, name), ResourceKey::identifier);
    }

    public static <T> ResourceKey<T> create(ResourceKey<? extends Registry<T>> registryName, Identifier location) {
        return create(registryName.identifier, location);
    }

    public static <T> ResourceKey<Registry<T>> createRegistryKey(Identifier identifier) {
        return create(Registries.ROOT_REGISTRY_NAME, identifier);
    }

    public boolean isFor(ResourceKey<? extends Registry<?>> registry) {
        return this.registryName.equals(registry.identifier());
    }

    public Identifier identifier() {
        return this.identifier;
    }

    public Identifier registry() {
        return this.registryName;
    }

    public ResourceKey<Registry<T>> registryKey() {
        return createRegistryKey(this.registryName);
    }

    @Override
    public String toString() {
        return "ResourceKey[" + this.registryName + " / " + this.identifier + "]";
    }
}
