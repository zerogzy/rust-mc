package rmctest.mobs;

import com.mojang.serialization.MapCodec;
import com.mojang.serialization.codecs.RecordCodecBuilder;
import net.minecraft.core.Holder;
import net.minecraft.core.HolderSet;
import net.minecraft.core.RegistryAccess;
import net.minecraft.util.random.Weighted;
import net.minecraft.world.level.biome.Biome;
import net.minecraft.world.level.biome.MobSpawnSettings;
import net.neoforged.neoforge.common.world.BiomeModifier;
import net.neoforged.neoforge.common.world.ModifiableBiomeInfo;

/** 群系修改器：`biomes` 里的群系加一项 `spawn`。 */
public record AddSpawn(HolderSet<Biome> biomes, Weighted<MobSpawnSettings.SpawnerData> spawn) implements BiomeModifier {
    static final MapCodec<AddSpawn> CODEC = RecordCodecBuilder.mapCodec(i -> i.group(
        Biome.LIST_CODEC.fieldOf("biomes").forGetter(AddSpawn::biomes),
        Weighted.codec(MobSpawnSettings.SpawnerData.CODEC).fieldOf("spawn").forGetter(AddSpawn::spawn)
    ).apply(i, AddSpawn::new));

    @Override
    public void modify(RegistryAccess registries, Holder<Biome> biome, Phase phase, ModifiableBiomeInfo.BiomeInfo.Builder builder) {
        if (phase == Phase.ADD && this.biomes.contains(biome)) {
            builder.getMobSpawnSettings().addSpawn(this.spawn.value().type(), this.spawn.weight(), this.spawn.value().count());
        }
    }

    @Override
    public MapCodec<? extends BiomeModifier> codec() {
        return CODEC;
    }
}
