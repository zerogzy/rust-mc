package net.minecraft.world;

import net.minecraft.core.BlockPos;
import net.minecraft.core.NonNullList;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.state.BlockState;

public class Containers {
    public static void dropContents(Level level, BlockPos pos, Container container) {
        for (int i = 0; i < container.getContainerSize(); i++) {
            dropItemStack(level, pos.getX(), pos.getY(), pos.getZ(), container.getItem(i));
        }
    }

    public static void dropContents(Level level, Entity entity, Container container) {
        for (int i = 0; i < container.getContainerSize(); i++) {
            dropItemStack(level, entity.getX(), entity.getY(), entity.getZ(), container.getItem(i));
        }
    }

    public static void dropContents(Level level, BlockPos pos, NonNullList<ItemStack> list) {
        list.forEach(itemStack -> dropItemStack(level, pos.getX(), pos.getY(), pos.getZ(), itemStack));
    }

    /** 散开的位置和速度由引擎给。原版把这一叠拆空，里面的格子因此也空了，照做。 */
    public static void dropItemStack(Level level, double x, double y, double z, ItemStack itemStack) {
        if (!itemStack.isEmpty()) {
            Block.popResource(level, BlockPos.containing(x, y, z), itemStack.copyAndClear());
        }
    }

    public static void updateNeighboursAfterDestroy(BlockState state, Level level, BlockPos pos) {
        level.updateNeighbourForOutputSignal(pos, state.getBlock());
    }
}
