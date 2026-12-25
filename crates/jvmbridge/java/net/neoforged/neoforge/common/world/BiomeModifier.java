package net.neoforged.neoforge.common.world;

import com.mojang.serialization.MapCodec;
import net.minecraft.core.Holder;
import net.minecraft.core.RegistryAccess;
import net.minecraft.world.level.biome.Biome;

/**
 * NeoForge 的同名接口：数据包里 neoforge/biome_modifier 下每个文件是一个修改器，对每个群系各调一次 modify。
 * 桥里由 rmc.bridge.BiomeModifiers 解码、调用。DIRECT_CODEC、REFERENCE_CODEC、LIST_CODEC 没做。
 */
public interface BiomeModifier {
    void modify(RegistryAccess registries, Holder<Biome> biome, Phase phase, ModifiableBiomeInfo.BiomeInfo.Builder builder);

    MapCodec<? extends BiomeModifier> codec();

    enum Phase {
        BEFORE_EVERYTHING,
        ADD,
        REMOVE,
        MODIFY,
        AFTER_EVERYTHING
    }
}
