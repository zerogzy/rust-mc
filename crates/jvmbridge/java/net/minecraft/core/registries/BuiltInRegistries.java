package net.minecraft.core.registries;

import net.minecraft.core.DefaultedRegistry;
import net.minecraft.core.Registry;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import net.minecraft.sounds.SoundEvent;
import net.minecraft.world.entity.EntityType;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.Items;
import net.minecraft.world.level.block.Block;
import net.rmc.LookupRegistry;
import net.rmc.NamedRegistry;
import rmc.bridge.Ids;
import rmc.bridge.Native;

/**
 * 原版的同名类，只有模组用到的几个注册表。内容都在引擎那边，这里按名字现查（net.rmc.LookupRegistry），不列举；
 * 模组多半只拿它们的 key() 去建 DeferredRegister。
 */
public class BuiltInRegistries {
    public static final Registry<SoundEvent> SOUND_EVENT =
            new NamedRegistry<>(Registries.SOUND_EVENT, SoundEvent::createVariableRangeEvent, SoundEvent::location);
    /** 查不到的是空气，照原版。 */
    public static final DefaultedRegistry<Block> BLOCK = new LookupRegistry<>(
            Registries.BLOCK,
            id -> Native.blockByName(id.toString()) < 0 ? null : Ids.block(id.toString()),
            block -> block.builtInRegistryHolder().key().identifier(),
            Identifier.withDefaultNamespace("air"));
    /**
     * 实体类型按名字现做（EntityType.rmcOf），所以什么名字都"有"：containsKey 总是真，也到不了原版的默认值（猪）。
     */
    public static final DefaultedRegistry<EntityType<?>> ENTITY_TYPE = new LookupRegistry<>(
            Registries.ENTITY_TYPE,
            id -> EntityType.rmcOf(id.toString()),
            type -> type.builtInRegistryHolder().key().identifier(),
            Identifier.withDefaultNamespace("pig"));
    /** 查不到的是空气，照原版。 */
    public static final DefaultedRegistry<Item> ITEM = new LookupRegistry<>(
            Registries.ITEM,
            id -> id.toString().equals("minecraft:air") ? Items.AIR : Native.itemByName(id.toString()) < 0 ? null : Ids.item(id.toString()),
            item -> item.builtInRegistryHolder().key().identifier(),
            Identifier.withDefaultNamespace("air"));
    /** 注册表的注册表：只认上面这几个，别的查不到（getValueOrThrow 照原版抛 IllegalStateException）。 */
    public static final Registry<? extends Registry<?>> REGISTRY = new LookupRegistry<Registry<?>>(
            ResourceKey.createRegistryKey(Registries.ROOT_REGISTRY_NAME),
            id -> switch (id.toString()) {
                case "minecraft:sound_event" -> SOUND_EVENT;
                case "minecraft:block" -> BLOCK;
                case "minecraft:entity_type" -> ENTITY_TYPE;
                case "minecraft:item" -> ITEM;
                default -> null;
            },
            registry -> registry.key().identifier(),
            null);
}
