package net.minecraft.world.phys.shapes;

import net.minecraft.core.BlockPos;
import net.minecraft.world.item.Item;

/** 形状和谁在碰没有关系：引擎在注册时就把每个状态的形状算好了，所以只有"空"这一种。 */
public interface CollisionContext {
    static CollisionContext empty() {
        return EmptyContext.INSTANCE;
    }

    boolean isDescending();

    boolean isAbove(VoxelShape shape, BlockPos pos, boolean defaultValue);

    boolean isHoldingItem(Item item);

    default boolean isPlacement() {
        return false;
    }
}

final class EmptyContext implements CollisionContext {
    static final EmptyContext INSTANCE = new EmptyContext();

    private EmptyContext() {}

    @Override
    public boolean isDescending() {
        return false;
    }

    @Override
    public boolean isAbove(VoxelShape shape, BlockPos pos, boolean defaultValue) {
        return defaultValue;
    }

    @Override
    public boolean isHoldingItem(Item item) {
        return false;
    }
}
