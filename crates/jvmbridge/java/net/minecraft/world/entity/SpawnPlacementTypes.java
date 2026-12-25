package net.minecraft.world.entity;

import net.minecraft.core.BlockPos;
import net.minecraft.world.level.LevelReader;
import net.rmc.Extra;

/** 原版 26.3 的四种，只当名字用：注册时换成引擎的同名项（compat-bridge-4 design.md D7）。 */
public interface SpawnPlacementTypes {
    SpawnPlacementType NO_RESTRICTIONS = new Named("NoRestrictions");
    SpawnPlacementType IN_WATER = new Named("InWater");
    SpawnPlacementType IN_LAVA = new Named("InLava");
    SpawnPlacementType ON_GROUND = new Named("OnGround");

    /** 带着引擎那边的名字；模组自己写的 SpawnPlacementType 没有名字，登记时写警告。 */
    @Extra
    record Named(String name) implements SpawnPlacementType {
        @Override
        public boolean isSpawnPositionOk(LevelReader level, BlockPos blockPos, EntityType<?> type) {
            return true;
        }
    }
}
