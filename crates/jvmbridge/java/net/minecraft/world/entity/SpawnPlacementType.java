package net.minecraft.world.entity;

import net.minecraft.core.BlockPos;
import net.minecraft.world.level.LevelReader;

/** 照原版 26.3 的同名接口。位置行不行由引擎判断，这里只当名字用（见 {@link SpawnPlacementTypes}）。 */
public interface SpawnPlacementType {
    boolean isSpawnPositionOk(LevelReader level, BlockPos blockPos, EntityType<?> type);

    default BlockPos adjustSpawnPosition(LevelReader level, BlockPos candidate) {
        return candidate;
    }
}
