package net.minecraft.core.dispenser;

import net.minecraft.core.BlockPos;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.world.level.block.state.BlockState;
import net.rmc.Extra;

/**
 * 原版的同名记录：发射器发射时的位置和状态。原版还有第四个成分 blockEntity（DispenserBlockEntity），桥里没有这个类，
 * 所以构造函数和原版不一样（带 @Extra）。引擎的发射器还不会调模组的发射行为，没有地方造它。
 */
public record BlockSource(ServerLevel level, BlockPos pos, BlockState state) {
    @Extra
    public BlockSource {
    }
}
