package net.minecraft.world.level.biome;

import com.mojang.serialization.MapCodec;
import com.mojang.serialization.codecs.RecordCodecBuilder;
import java.util.ArrayList;
import java.util.List;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.util.random.Weighted;
import net.minecraft.util.random.WeightedList;
import net.minecraft.util.valueproviders.ConstantInt;
import net.minecraft.util.valueproviders.IntProvider;
import net.minecraft.util.valueproviders.UniformInt;
import net.minecraft.world.entity.EntityType;
import net.minecraft.world.entity.MobCategory;
import net.rmc.Extra;

/**
 * 原版的同名类：一个群系里自然生成哪些生物。群系在引擎那边，桥里它只是 Builder 记下来的一张表
 * （NeoForge 的群系修改器往 Builder 里加，rmc.bridge.BiomeModifiers 取出来交给引擎）。
 *
 * <p>没做的：不按生物分类（MobCategory）分开存，全放在一张表里——桥里的 EntityType 现在不记分类；
 * 生成花费（addMobSpawnCost）、生成概率、noSpawns、dontOverride、addAllSpawns 没做。
 */
public class MobSpawnSettings {
    private final List<Weighted<SpawnerData>> spawns;

    private MobSpawnSettings(List<Weighted<SpawnerData>> spawns) {
        this.spawns = List.copyOf(spawns);
    }

    /** 全部生成项，按加进去的先后，不分生物分类。原版没有这个方法（原版是 getMobs(分类)）。 */
    @Extra
    public List<Weighted<SpawnerData>> rmcSpawns() {
        return this.spawns;
    }

    public static class Builder {
        private final List<Weighted<SpawnerData>> spawns = new ArrayList<>();

        public MobSpawnSettings.Builder addSpawn(EntityType<?> type, int weight, int minCount, int maxCount) {
            IntProvider count;
            if (minCount == maxCount) {
                count = new ConstantInt(minCount);
            } else {
                count = new UniformInt(minCount, maxCount);
            }

            this.spawns.add(new Weighted<>(new SpawnerData(type, count), weight));
            return this;
        }

        public MobSpawnSettings.Builder addSpawn(EntityType<?> type, int weight, IntProvider count) {
            this.spawns.add(new Weighted<>(new SpawnerData(type, count), weight));
            return this;
        }

        /** 原版按 category 分开存；桥里不分，category 不看。 */
        @Deprecated
        public MobSpawnSettings.Builder addSpawn(EntityType<?> type, MobCategory category, int weight, IntProvider count) {
            this.spawns.add(new Weighted<>(new SpawnerData(type, count), weight));
            return this;
        }

        public MobSpawnSettings build() {
            return new MobSpawnSettings(this.spawns);
        }

        /** 到现在为止加进来的生成项，按先后。原版没有这个方法。 */
        @Extra
        public List<Weighted<SpawnerData>> rmcSpawns() {
            return List.copyOf(this.spawns);
        }
    }

    /**
     * 一个生成项：哪种生物、一群几只。json 的字段是 type（实体类型全名）、count（IntProvider），和原版 26.3 一样。
     * 没做的：原版的构造函数把分类是 MISC 的类型换成猪，桥里的 EntityType 不记分类，不换。
     */
    public record SpawnerData(EntityType<?> type, IntProvider count) {
        public static final MapCodec<MobSpawnSettings.SpawnerData> CODEC = RecordCodecBuilder.mapCodec(
                i -> i.group(
                                BuiltInRegistries.ENTITY_TYPE.byNameCodec().fieldOf("type").forGetter(MobSpawnSettings.SpawnerData::type),
                                net.minecraft.util.valueproviders.IntProviders.CODEC.fieldOf("count").forGetter(MobSpawnSettings.SpawnerData::count))
                        .apply(i, MobSpawnSettings.SpawnerData::new));

        @Override
        public String toString() {
            return this.type.builtInRegistryHolder().key().identifier() + "*(" + this.count.minInclusive() + "-" + this.count.maxInclusive() + ")";
        }
    }
}
