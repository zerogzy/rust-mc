package net.minecraft.world.level;

import net.minecraft.core.BlockPos;
import rmc.bridge.Native;

public interface SignalGetter extends BlockGetter {
    default boolean hasNeighborSignal(BlockPos blockPos) {
        return Native.hasNeighborSignal(blockPos.getX(), blockPos.getY(), blockPos.getZ());
    }
}
