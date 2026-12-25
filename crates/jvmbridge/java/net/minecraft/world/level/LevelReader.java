package net.minecraft.world.level;

import net.minecraft.core.BlockPos;

public interface LevelReader extends SignalGetter, BlockAndLightGetter {
    boolean isClientSide();

    default boolean isEmptyBlock(BlockPos pos) {
        return this.getBlockState(pos).isAir();
    }

    /** 亮度曲线减 0.5，照原版 26.3（主世界，环境光 0）；夜里天空光变暗这里不算。 */
    default float getPathfindingCostFromLightLevels(BlockPos pos) {
        float v = this.getRawBrightness(pos, 0) / 15.0F;
        return v / (4.0F - 3.0F * v) - 0.5F;
    }
}
