package net.minecraft.world.level;

import net.minecraft.core.BlockPos;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.material.Fluid;
import rmc.bridge.Native;

public interface ScheduledTickAccess {
    default void scheduleTick(BlockPos pos, Block type, int tickDelay) {
        Native.scheduleTick(pos.getX(), pos.getY(), pos.getZ(), tickDelay);
    }

    /** 含水方块的流体刻由引擎在邻居变化时自己排，这里不用做事。 */
    default void scheduleTick(BlockPos pos, Fluid type, int tickDelay) {}
}
