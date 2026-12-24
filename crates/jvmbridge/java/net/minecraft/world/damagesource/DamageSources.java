package net.minecraft.world.damagesource;

import net.minecraft.core.Holder;
import net.minecraft.core.registries.Registries;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import net.rmc.Extra;

public class DamageSources {
    private final DamageSource cactus = source("cactus");
    private final DamageSource generic = source("generic");

    @Extra
    public DamageSources() {}

    private static DamageSource source(String name) {
        return new DamageSource(new Holder.Reference<>(
                ResourceKey.create(Registries.DAMAGE_TYPE, Identifier.withDefaultNamespace(name)), new DamageType(name)));
    }

    public DamageSource cactus() {
        return this.cactus;
    }

    public DamageSource generic() {
        return this.generic;
    }
}
