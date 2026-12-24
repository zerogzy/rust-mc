package net.minecraft.world.level;

import net.minecraft.core.BlockPos;

public interface LevelReader extends SignalGetter {
    boolean isClientSide();

    default boolean isEmptyBlock(BlockPos pos) {
        return this.getBlockState(pos).isAir();
    }
}
