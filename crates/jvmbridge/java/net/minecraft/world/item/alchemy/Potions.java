package net.minecraft.world.item.alchemy;

import net.minecraft.core.Holder;
import net.minecraft.core.registries.Registries;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;

public class Potions {
    public static final Holder<Potion> WATER =
            new Holder.Reference<>(ResourceKey.create(Registries.POTION, Identifier.withDefaultNamespace("water")), new Potion("water"));
}
