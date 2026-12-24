package net.minecraft.world.entity;

import net.minecraft.core.Holder;
import net.minecraft.core.registries.Registries;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import net.rmc.Extra;

/** 只当名字用。 */
public class EntityType<T extends Entity> {
    private final Holder.Reference<EntityType<?>> holder;

    @Extra
    public EntityType(String name) {
        this.holder = new Holder.Reference<>(ResourceKey.create(Registries.ENTITY_TYPE, Identifier.withDefaultNamespace(name)), this);
    }

    public Holder.Reference<EntityType<?>> builtInRegistryHolder() {
        return this.holder;
    }

    public String getDescriptionId() {
        Identifier id = this.holder.key().identifier();
        return "entity." + id.getNamespace() + "." + id.getPath();
    }

    @Override
    public String toString() {
        return this.getDescriptionId();
    }
}
