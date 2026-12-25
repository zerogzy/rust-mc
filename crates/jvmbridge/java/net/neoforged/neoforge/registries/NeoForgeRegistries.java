package net.neoforged.neoforge.registries;

import com.mojang.serialization.MapCodec;
import net.minecraft.core.Registry;
import net.minecraft.network.syncher.EntityDataSerializer;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import net.neoforged.neoforge.common.world.BiomeModifier;

/**
 * NeoForge 的同名类，只有模组用到的几个注册表的名字（Keys）。注册表对象本身（ENTITY_DATA_SERIALIZERS 这些静态字段）没做：
 * 往 BIOME_MODIFIER_SERIALIZERS 登记的由 rmc.bridge.BiomeModifiers 收，别的 NeoForge 注册表桥里没有对应的功能。
 */
public class NeoForgeRegistries {
    public static final class Keys {
        public static final ResourceKey<Registry<EntityDataSerializer<?>>> ENTITY_DATA_SERIALIZERS = key("entity_data_serializers");
        public static final ResourceKey<Registry<MapCodec<? extends BiomeModifier>>> BIOME_MODIFIER_SERIALIZERS = key("biome_modifier_serializers");
        public static final ResourceKey<Registry<BiomeModifier>> BIOME_MODIFIERS = key("biome_modifier");

        private static <T> ResourceKey<Registry<T>> key(String name) {
            return ResourceKey.createRegistryKey(Identifier.fromNamespaceAndPath("neoforge", name));
        }
    }
}
