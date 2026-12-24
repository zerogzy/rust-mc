package net.minecraft.core.registries;

import net.minecraft.core.Registry;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import net.minecraft.sounds.SoundEvent;
import net.minecraft.world.damagesource.DamageType;
import net.minecraft.world.entity.EntityType;
import net.minecraft.world.item.CreativeModeTab;
import net.minecraft.world.item.Item;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.gameevent.GameEvent;
import net.minecraft.world.level.material.Fluid;

public class Registries {
    public static final Identifier ROOT_REGISTRY_NAME = Identifier.withDefaultNamespace("root");
    public static final ResourceKey<Registry<Block>> BLOCK = create("block");
    public static final ResourceKey<Registry<Item>> ITEM = create("item");
    public static final ResourceKey<Registry<Fluid>> FLUID = create("fluid");
    public static final ResourceKey<Registry<SoundEvent>> SOUND_EVENT = create("sound_event");
    public static final ResourceKey<Registry<CreativeModeTab>> CREATIVE_MODE_TAB = create("creative_mode_tab");
    public static final ResourceKey<Registry<GameEvent>> GAME_EVENT = create("game_event");
    public static final ResourceKey<Registry<DamageType>> DAMAGE_TYPE = create("damage_type");
    public static final ResourceKey<Registry<EntityType<?>>> ENTITY_TYPE = create("entity_type");
    public static final ResourceKey<Registry<net.minecraft.world.effect.MobEffect>> MOB_EFFECT = create("mob_effect");

    private static <T> ResourceKey<Registry<T>> create(String name) {
        return ResourceKey.createRegistryKey(Identifier.withDefaultNamespace(name));
    }
}
