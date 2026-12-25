package net.neoforged.neoforge.common.world;

import net.minecraft.world.level.biome.MobSpawnSettings;

/**
 * NeoForge 的同名类：群系修改器改生物生成用的 Builder。桥里只有继承来的 addSpawn（把项记下来）；
 * getSpawnerTypes、getSpawner、getEntityTypes、getCost、disablePlayerSpawn、removeSpawns、removeSpawnCost 没做。
 */
public class MobSpawnSettingsBuilder extends MobSpawnSettings.Builder {
    /** 桥里群系原有的生成项不在 Java 这边，orig 不看，从空的开始：这个 Builder 里只有修改器加进来的项。 */
    public MobSpawnSettingsBuilder(MobSpawnSettings orig) {
    }
}
